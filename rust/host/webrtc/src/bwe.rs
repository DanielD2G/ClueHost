//! WebRTC TWCC bandwidth estimation (BWE) controller and slow-guest IDR shield.
//!
//! Translates `str0m` `transport-cc` feedback (`PeerStats` TWCC egress loss/RTT,
//! `MediaEgressStats` NACK/RR loss, and `Event::EgressBitrateEstimate`) plus pacer backlog drops
//! into smooth, bounded owner-stream bitrate targets, avoiding fixed-bitrate 50 ms pacer backlog
//! drop -> IDR freeze loops while keeping `str0m`'s `NullPacer` zero-latency send path. Also
//! provides bounded-queue sizing and exponential IDR backoff shielding for `/guest` viewers so a
//! lagging guest never disrupts the owner's encoder with 2 s keyframe storms.

use crate::guests::keyframe_backoff::KeyframeBackoff;
use std::time::{Duration, Instant};
use str0m::bwe::BweKind;

/// Hard minimum video bitrate target (kbps) the WebRTC BWE controller will ever ask for.
pub const MIN_BITRATE_KBPS: u32 = 1_000;
/// Default floor relative to requested stream bitrate (`max_kbps / 5`, floored at [`MIN_BITRATE_KBPS`]).
pub const FLOOR_DIVISOR: u32 = 5;
/// Target share of the TWCC estimate held for video so audio, RTX, and burst jitter keep room.
pub const HEADROOM_PERCENT: u64 = 90;
/// Cadence for `str0m` TWCC/RTCP statistics snapshots feeding adaptive bitrate control.
pub const STATS_INTERVAL: Duration = Duration::from_millis(250);
/// Minimum spacing between mild congestion signals so `PeerStats` and `MediaEgressStats` from the
/// same stats pass never double-count a single mild loss interval.
pub const MILD_SIGNAL_MIN_SPACING: Duration = Duration::from_millis(125);
/// Minimum interval between consecutive congestion step-downs.
pub const STEP_DOWN_COOLDOWN: Duration = Duration::from_millis(500);
/// Clean hold time above current target before ramping video bitrate back up.
pub const STEP_UP_HOLD: Duration = Duration::from_secs(2);
/// Maximum relative increase per recovery step (%).
pub const STEP_UP_PERCENT: u64 = 12;
/// Ignore target changes smaller than this percentage to avoid encoder rate churn.
pub const CHANGE_HYSTERESIS_PERCENT: u32 = 5;
/// TWCC / RTCP loss fraction that triggers a mild congestion signal.
pub const MILD_LOSS_FRACTION: f32 = 0.02;
/// TWCC / RTCP loss fraction that triggers an immediate severe step-down.
pub const SEVERE_LOSS_FRACTION: f32 = 0.05;
/// Loss ceiling below which the link is considered clean for recovery ramp-up.
pub const CLEAN_LOSS_FRACTION: f32 = 0.01;
/// Extra RTT above baseline required (alongside 1.5x ratio) to treat TWCC RTT as queue inflation.
pub const RTT_INFLATION_DELTA: Duration = Duration::from_millis(25);
/// Absolute RTT floor below which LAN jitter is never treated as queuing delay.
pub const RTT_INFLATION_FLOOR: Duration = Duration::from_millis(30);
/// Bounded video queue depth for `/guest` follower transports so slow guests drop early rather
/// than hoarding stale frames.
pub const GUEST_VIDEO_QUEUE: usize = 2;

/// Owner-stream TWCC adaptive bitrate controller for WebRTC sessions.
#[derive(Clone, Debug)]
pub struct WebRtcBwe {
    min_kbps: u32,
    max_kbps: u32,
    target_kbps: u32,
    last_estimate_kbps: Option<u32>,
    can_probe: bool,
    last_step_down: Option<Instant>,
    recovery_since: Option<Instant>,
    mild_signals_window_start: Option<Instant>,
    mild_signals: u32,
    last_mild_signal: Option<Instant>,
    saw_twcc_stats: bool,
    min_rtt: Option<Duration>,
    last_nacks: u64,
}

impl WebRtcBwe {
    /// Create a controller bounded by the session's requested `max_kbps`, starting at full rate.
    pub fn new(max_kbps: u32) -> Self {
        let max_kbps = max_kbps.max(MIN_BITRATE_KBPS);
        let min_kbps = floor_for(max_kbps);
        Self {
            min_kbps,
            max_kbps,
            target_kbps: max_kbps,
            last_estimate_kbps: None,
            can_probe: false,
            last_step_down: None,
            recovery_since: None,
            mild_signals_window_start: None,
            mild_signals: 0,
            last_mild_signal: None,
            saw_twcc_stats: false,
            min_rtt: None,
            last_nacks: 0,
        }
    }

    /// Update the requested ceiling (e.g. after a mode/bitrate change), clamping the live target.
    pub fn set_max_kbps(&mut self, max_kbps: u32) {
        let max_kbps = max_kbps.max(MIN_BITRATE_KBPS);
        self.max_kbps = max_kbps;
        self.min_kbps = floor_for(max_kbps);
        self.target_kbps = self.target_kbps.clamp(self.min_kbps, self.max_kbps);
    }

    pub fn min_kbps(&self) -> u32 {
        self.min_kbps
    }

    pub fn max_kbps(&self) -> u32 {
        self.max_kbps
    }

    pub fn target_kbps(&self) -> u32 {
        self.target_kbps
    }

    pub fn last_estimate_kbps(&self) -> Option<u32> {
        self.last_estimate_kbps
    }

    pub fn can_probe(&self) -> bool {
        self.can_probe
    }

    /// Process a `str0m` egress BWE event. Returns `Some(new_target_kbps)` whenever the smoothed
    /// video bitrate target should change.
    pub fn on_bwe(&mut self, now: Instant, kind: BweKind) -> Option<u32> {
        let (estimate_bps, can_probe) = match kind {
            BweKind::Twcc {
                estimate,
                can_probe,
            } => (estimate.as_f64(), can_probe),
            BweKind::Remb { estimate, .. } => (estimate.as_f64(), true),
            _ => return None,
        };
        if !estimate_bps.is_finite() || estimate_bps <= 0.0 {
            return None;
        }
        let estimate_kbps =
            ((estimate_bps / 1000.0).round() as u64).min(u64::from(u32::MAX)) as u32;
        self.last_estimate_kbps = Some(estimate_kbps);
        self.can_probe = can_probe;
        if !can_probe {
            self.recovery_since = None;
            return None;
        }
        let desired = ((u64::from(estimate_kbps) * HEADROOM_PERCENT) / 100)
            .clamp(u64::from(self.min_kbps), u64::from(self.max_kbps)) as u32;

        if desired < self.target_kbps {
            self.recovery_since = None;
            if !significant_change(self.target_kbps, desired) && desired > self.min_kbps {
                return None;
            }
            if self
                .last_step_down
                .is_some_and(|at| now.saturating_duration_since(at) < STEP_DOWN_COOLDOWN)
            {
                return None;
            }
            // Cut smoothly toward `desired`, never dropping more than 50% in one step.
            let next = desired
                .max(self.target_kbps / 2)
                .clamp(self.min_kbps, self.max_kbps);
            if next < self.target_kbps {
                self.target_kbps = next;
                self.last_step_down = Some(now);
                return Some(next);
            }
            return None;
        }

        if desired > self.target_kbps {
            if !significant_change(self.target_kbps, desired) && desired < self.max_kbps {
                return None;
            }
            let since = *self.recovery_since.get_or_insert(now);
            if now.saturating_duration_since(since) < STEP_UP_HOLD {
                return None;
            }
            let step = ((u64::from(self.target_kbps) * STEP_UP_PERCENT) / 100).max(250) as u32;
            let next = self
                .target_kbps
                .saturating_add(step)
                .min(desired)
                .clamp(self.min_kbps, self.max_kbps);
            if next > self.target_kbps {
                self.target_kbps = next;
                self.recovery_since = Some(now);
                return Some(next);
            }
        } else {
            self.recovery_since = None;
        }
        None
    }

    /// React to local transport congestion (pacer backlog drop or repeated PLI/NACK loss bursts)
    /// so fixed-bitrate 50 ms backlog drop -> IDR freeze loops dampen smoothly even before TWCC
    /// reports arrive.
    pub fn on_congestion_signal(&mut self, now: Instant, severe: bool) -> Option<u32> {
        self.recovery_since = None;
        if !severe {
            if self
                .last_mild_signal
                .is_some_and(|at| now.saturating_duration_since(at) < MILD_SIGNAL_MIN_SPACING)
            {
                return None;
            }
            self.last_mild_signal = Some(now);
            let expired = self
                .mild_signals_window_start
                .is_none_or(|at| now.saturating_duration_since(at) > Duration::from_secs(1));
            if expired {
                self.mild_signals_window_start = Some(now);
                self.mild_signals = 1;
                return None;
            }
            self.mild_signals = self.mild_signals.saturating_add(1);
            if self.mild_signals < 2 {
                return None;
            }
            self.mild_signals = 0;
            self.mild_signals_window_start = None;
        }
        if self
            .last_step_down
            .is_some_and(|at| now.saturating_duration_since(at) < STEP_DOWN_COOLDOWN)
        {
            return None;
        }
        let keep_percent = if severe { 75 } else { 85 };
        let next = ((u64::from(self.target_kbps) * keep_percent) / 100)
            .clamp(u64::from(self.min_kbps), u64::from(self.max_kbps)) as u32;
        if next < self.target_kbps {
            self.target_kbps = next;
            self.last_step_down = Some(now);
            return Some(next);
        }
        None
    }

    fn maybe_recover(&mut self, now: Instant) -> Option<u32> {
        if self.target_kbps >= self.max_kbps {
            return None;
        }
        let since = *self.recovery_since.get_or_insert(now);
        if now.saturating_duration_since(since) < STEP_UP_HOLD {
            return None;
        }
        let step = ((u64::from(self.target_kbps) * STEP_UP_PERCENT) / 100).max(250) as u32;
        let next = self
            .target_kbps
            .saturating_add(step)
            .clamp(self.min_kbps, self.max_kbps);
        if next > self.target_kbps {
            self.target_kbps = next;
            self.recovery_since = Some(now);
            return Some(next);
        }
        None
    }

    /// Process periodic `str0m` TWCC `PeerStats` (`egress_loss_fraction`, `rtt`) without needing
    /// `str0m`'s internal leaky-bucket pacer.
    pub fn on_twcc_stats(
        &mut self,
        now: Instant,
        egress_loss_fraction: Option<f32>,
        rtt: Option<Duration>,
    ) -> Option<u32> {
        let loss = egress_loss_fraction.filter(|l| l.is_finite() && *l >= 0.0);
        if let Some(loss) = loss {
            self.saw_twcc_stats = true;
            if loss >= SEVERE_LOSS_FRACTION {
                return self.on_congestion_signal(now, true);
            }
            if loss >= MILD_LOSS_FRACTION {
                return self.on_congestion_signal(now, false);
            }
        }

        let mut rtt_inflated = false;
        if let Some(sample) = rtt {
            if let Some(base) = self.min_rtt {
                let inflated = sample >= RTT_INFLATION_FLOOR
                    && sample >= base + RTT_INFLATION_DELTA
                    && sample.as_micros().saturating_mul(2) >= base.as_micros().saturating_mul(3);
                if inflated {
                    rtt_inflated = true;
                } else if sample < base {
                    self.min_rtt = Some(sample);
                }
            } else {
                self.min_rtt = Some(sample);
            }
        }
        if rtt_inflated {
            return self.on_congestion_signal(now, false);
        }

        // Clean TWCC feedback: if below ceiling, hold for STEP_UP_HOLD then ramp smoothly back up.
        if loss.is_some_and(|l| l < CLEAN_LOSS_FRACTION) {
            return self.maybe_recover(now);
        }
        None
    }

    /// Process periodic video `MediaEgressStats` (`nacks` counter and RTCP RR `loss` fraction).
    /// Also drives clean recovery when the remote peer does not send TWCC reports.
    pub fn on_egress_stats(
        &mut self,
        now: Instant,
        nacks_total: u64,
        rr_loss: Option<f32>,
    ) -> Option<u32> {
        let delta_nacks = nacks_total.saturating_sub(self.last_nacks);
        self.last_nacks = nacks_total;
        let rr_loss = rr_loss.filter(|l| l.is_finite() && *l >= 0.0);
        if delta_nacks >= 8 || rr_loss.is_some_and(|l| l >= SEVERE_LOSS_FRACTION) {
            return self.on_congestion_signal(now, true);
        }
        if delta_nacks >= 3 || rr_loss.is_some_and(|l| l >= MILD_LOSS_FRACTION) {
            return self.on_congestion_signal(now, false);
        }
        if !self.saw_twcc_stats
            && delta_nacks == 0
            && rr_loss.is_none_or(|l| l < CLEAN_LOSS_FRACTION)
        {
            return self.maybe_recover(now);
        }
        None
    }
}

fn floor_for(max_kbps: u32) -> u32 {
    (max_kbps / FLOOR_DIVISOR)
        .max(MIN_BITRATE_KBPS)
        .min(max_kbps)
}

fn significant_change(current: u32, proposed: u32) -> bool {
    let diff = current.abs_diff(proposed);
    u64::from(diff).saturating_mul(100)
        >= u64::from(current).saturating_mul(u64::from(CHANGE_HYSTERESIS_PERCENT))
}

/// Per-seat guest IDR shield combining exponential keyframe backoff (`2 s -> 4 s -> 8 s`) with
/// bounded send-queue sizing so a lagging `/guest` viewer never disrupts the owner stream.
#[derive(Debug, Default)]
pub struct GuestIdrShield {
    backoff: KeyframeBackoff,
    suppressed: u64,
}

impl GuestIdrShield {
    pub fn request(&mut self, now: Instant, fresh: bool, ask: impl FnOnce() -> bool) -> bool {
        let granted = self.backoff.request(now, fresh, ask);
        if !granted && !fresh && !self.backoff.ready(now) {
            self.suppressed = self.suppressed.saturating_add(1);
        }
        granted
    }

    pub fn interval(&self) -> Duration {
        self.backoff.interval()
    }

    pub fn suppressed(&self) -> u64 {
        self.suppressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use str0m::bwe::Bitrate;

    fn twcc(kbps: u64, can_probe: bool) -> BweKind {
        BweKind::Twcc {
            estimate: Bitrate::kbps(kbps),
            can_probe,
        }
    }

    #[test]
    fn twcc_steps_down_smoothly_under_congestion_and_recovers_after_hold() {
        let start = Instant::now();
        let mut bwe = WebRtcBwe::new(20_000);
        assert_eq!(bwe.min_kbps(), 4_000);
        assert_eq!(bwe.max_kbps(), 20_000);
        assert_eq!(bwe.target_kbps(), 20_000);

        // Estimate drops to 12 Mbps -> 90% headroom target = 10.8 Mbps.
        let cut = bwe.on_bwe(start, twcc(12_000, true));
        assert_eq!(cut, Some(10_800));
        assert_eq!(bwe.target_kbps(), 10_800);

        // A further drop inside cooldown is held back to avoid oscillation.
        assert_eq!(
            bwe.on_bwe(start + Duration::from_millis(200), twcc(6_000, true)),
            None
        );

        // After cooldown, cuts smoothly (at most 50% per step -> max(5_400, 5_400)).
        let cut2 = bwe.on_bwe(start + STEP_DOWN_COOLDOWN, twcc(6_000, true));
        assert_eq!(cut2, Some(5_400));

        // Estimate recovers to 25 Mbps: holds for STEP_UP_HOLD, then ramps smoothly (+12%).
        let t1 = start + Duration::from_secs(2);
        assert_eq!(bwe.on_bwe(t1, twcc(25_000, true)), None);
        assert_eq!(
            bwe.on_bwe(t1 + Duration::from_secs(1), twcc(25_000, true)),
            None
        );
        let up1 = bwe.on_bwe(t1 + STEP_UP_HOLD, twcc(25_000, true)).unwrap();
        assert!(up1 > 5_400 && up1 < 20_000, "smooth ramp up: {up1}");
    }

    #[test]
    fn loss_of_probing_holds_target_and_bounds_never_collapse_below_floor() {
        let start = Instant::now();
        let mut bwe = WebRtcBwe::new(15_000);
        assert_eq!(bwe.on_bwe(start, twcc(5_000, false)), None);
        assert_eq!(bwe.target_kbps(), 15_000);

        // Repeated extreme congestion clamps cleanly at the floor (15_000 / 5 = 3_000).
        let mut now = start;
        for _ in 0..8 {
            bwe.on_bwe(now, twcc(500, true));
            now += STEP_DOWN_COOLDOWN;
        }
        assert_eq!(bwe.target_kbps(), 3_000);
    }

    #[test]
    fn pacer_backlog_and_repeated_nacks_dampen_bitrate_before_idr_storms() {
        let start = Instant::now();
        let mut bwe = WebRtcBwe::new(20_000);
        // Single mild signal does not cut.
        assert_eq!(bwe.on_congestion_signal(start, false), None);
        // Second mild signal within 1 s cuts by 15%.
        assert_eq!(
            bwe.on_congestion_signal(start + Duration::from_millis(200), false),
            Some(17_000)
        );
        // Severe pacer backlog drop after cooldown cuts by 25%.
        assert_eq!(
            bwe.on_congestion_signal(start + Duration::from_millis(800), true),
            Some(12_750)
        );
    }

    #[test]
    fn twcc_stats_adapt_on_loss_and_rtt_inflation_and_recover_cleanly() {
        let start = Instant::now();
        let mut bwe = WebRtcBwe::new(20_000);

        // Healthy LAN (0% loss, 2 ms RTT): no churn.
        assert_eq!(
            bwe.on_twcc_stats(start, Some(0.0), Some(Duration::from_millis(2))),
            None
        );
        // Minor LAN jitter (2 ms -> 8 ms, below floor): ignored.
        assert_eq!(
            bwe.on_twcc_stats(
                start + STATS_INTERVAL,
                Some(0.0),
                Some(Duration::from_millis(8))
            ),
            None
        );
        // Sustained queue-delay inflation (45 ms >= 30 ms floor and >= 2+25 ms): 2 hits step down.
        let t1 = start + Duration::from_millis(500);
        assert_eq!(
            bwe.on_twcc_stats(t1, Some(0.0), Some(Duration::from_millis(45))),
            None
        );
        let cut = bwe.on_twcc_stats(
            t1 + STATS_INTERVAL,
            Some(0.0),
            Some(Duration::from_millis(50)),
        );
        assert_eq!(cut, Some(17_000));

        // Severe TWCC packet loss (8%) cuts immediately after cooldown.
        let t2 = t1 + STATS_INTERVAL + STEP_DOWN_COOLDOWN;
        let cut2 = bwe.on_twcc_stats(t2, Some(0.08), Some(Duration::from_millis(12)));
        assert_eq!(cut2, Some(12_750));

        // Clean TWCC feedback recovers after STEP_UP_HOLD.
        let t3 = t2 + STATS_INTERVAL;
        assert_eq!(
            bwe.on_twcc_stats(t3, Some(0.0), Some(Duration::from_millis(3))),
            None
        );
        let up = bwe
            .on_twcc_stats(t3 + STEP_UP_HOLD, Some(0.0), Some(Duration::from_millis(3)))
            .unwrap();
        assert!(up > 12_750 && up <= 20_000, "unexpected recovery: {up}");
    }

    #[test]
    fn egress_stats_react_to_nack_storms_and_rr_loss() {
        let start = Instant::now();
        let mut bwe = WebRtcBwe::new(20_000);
        // Baseline 2 NACKs -> ignored.
        assert_eq!(bwe.on_egress_stats(start, 2, Some(0.0)), None);
        // Sudden burst of +10 NACKs -> severe cut (25%).
        assert_eq!(
            bwe.on_egress_stats(start + STATS_INTERVAL, 12, Some(0.0)),
            Some(15_000)
        );
        // Without TWCC feedback (`egress_loss_fraction = None`), clean MediaEgressStats still
        // recovers smoothly after STEP_UP_HOLD instead of getting stuck at 15 Mbps.
        let t_clean = start + STATS_INTERVAL * 2;
        assert_eq!(bwe.on_twcc_stats(t_clean, None, None), None);
        assert_eq!(bwe.on_egress_stats(t_clean, 12, Some(0.0)), None);
        let recovered = bwe
            .on_egress_stats(t_clean + STEP_UP_HOLD, 12, Some(0.0))
            .expect("non-TWCC peer must recover after clean hold");
        assert!(recovered > 15_000 && recovered <= 20_000, "{recovered}");
    }

    #[test]
    fn same_tick_peer_and_egress_mild_loss_do_not_double_count() {
        let start = Instant::now();
        let mut bwe = WebRtcBwe::new(20_000);
        // Both PeerStats and MediaEgressStats fire at the same timestamp with mild loss (3%):
        // must count as ONE mild interval, not an immediate cut.
        assert_eq!(
            bwe.on_twcc_stats(start, Some(0.03), Some(Duration::from_millis(4))),
            None
        );
        assert_eq!(bwe.on_egress_stats(start, 4, Some(0.03)), None);
        assert_eq!(bwe.target_kbps(), 20_000);

        // A second distinct stats interval (250 ms later) with mild loss triggers the cut.
        let cut = bwe.on_twcc_stats(
            start + STATS_INTERVAL,
            Some(0.03),
            Some(Duration::from_millis(4)),
        );
        assert_eq!(cut, Some(17_000));
    }

    #[test]
    fn guest_idr_shield_backs_off_exponentially_and_counts_suppressed_requests() {
        let start = Instant::now();
        let mut shield = GuestIdrShield::default();
        assert!(shield.request(start, true, || true));
        assert!(!shield.request(start + Duration::from_secs(1), false, || true));
        assert_eq!(shield.suppressed(), 1);
        assert!(shield.request(start + Duration::from_secs(2), false, || true));
        assert_eq!(shield.interval(), Duration::from_secs(4));
        assert!(!shield.request(start + Duration::from_secs(5), false, || true));
        assert_eq!(shield.suppressed(), 2);
        assert!(shield.request(start + Duration::from_secs(6), false, || true));
        assert_eq!(shield.interval(), Duration::from_secs(8));
        const { assert!(GUEST_VIDEO_QUEUE < crate::media::DEFAULT_VIDEO_QUEUE) };
    }
}
