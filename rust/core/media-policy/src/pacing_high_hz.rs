//! Burst pacing for streams above 120 fps (#144, #175), unknown-route soft-start burst
//! shaping, and host-vs-receive irregular-interval gap attribution.
//!
//! Two windows were originally sized for 60 and 120 fps: a conventional-video send batch holds
//! up to 1 ms of wire time ([`network_pacing::batch_payload_limit`]), and the delay-based
//! congestion control groups packets sent within [`BURST_US`] (5 ms) of each other. At 240 Hz a
//! frame lasts 4.2 ms, so one inter-arrival group spans two frames and, at 480 Hz and more, one
//! batch carries most of a frame. Above 120 fps both windows follow the frame period: a batch
//! holds at most a quarter of it, a group at most half. At 120 fps and below every wired batch
//! and every group is exactly as before, byte for byte.
//!
//! For unknown-route clients (when `clientWireless` is absent, such as stock Moonlight, Shield TV,
//! or Steam Deck), [`UnknownRouteSoftStart`] applies a brief 1.5 s conservative burst envelope
//! (`~4x` stream bitrate, floored at wire demand + 25% headroom) that transitions to
//! [`SoftStartState::UnthrottledLan`] (zero added latency) on clean FEC/RTT arrival or latches
//! adaptive pacing immediately on loss or queueing spikes.

use std::time::{Duration, Instant};

use crate::congestion::BURST_US;
use crate::network_pacing;
use crate::send_gaps::Summary as SendGapSummary;

/// The period of a 120 fps stream as the stream computes it ([`crate::framegen::Rate`]). A
/// shorter period is a stream above 120 fps.
pub const HIGH_HZ_PERIOD: Duration = Duration::from_nanos(1_000_000_000_000 / 120_000);

/// The wire time one conventional-video batch holds at 120 fps and below.
pub const BATCH_WINDOW: Duration = Duration::from_millis(1);

/// Tighter GSO/segmented batch payload ceiling on confirmed wireless or unknown-route paths.
pub const WIRELESS_GSO_CAP_BYTES: usize = 16 * 1024;

/// How long [`UnknownRouteSoftStart`] holds its conservative burst ceiling before opening
/// completely to unthrottled LAN speeds on clean FEC/RTT feedback.
pub const SOFT_START_WINDOW: Duration = Duration::from_millis(1_500);

/// Stream bitrate multiplier for [`UnknownRouteSoftStart`]'s initial burst ceiling.
pub const SOFT_START_MULTIPLIER: u64 = 4;

/// Minimum clean frames required before [`UnknownRouteSoftStart`] opens to unthrottled LAN.
pub const SOFT_START_MIN_CLEAN_FRAMES: u64 = 30;

/// RTT rise above observed baseline that signals queueing during soft-start.
pub const SOFT_START_QUEUE_MARGIN: Duration = Duration::from_millis(8);

/// Whether a stream with this frame period runs above 120 fps. A zero period (unknown) is not.
pub fn above_120_fps(period: Duration) -> bool {
    !period.is_zero() && period < HIGH_HZ_PERIOD
}

/// The wire time of one batch: [`BATCH_WINDOW`], and above 120 fps no more than a quarter of the
/// frame period, so a frame leaves in at least four paced batches.
pub fn batch_window(period: Duration) -> Duration {
    if above_120_fps(period) {
        BATCH_WINDOW.min(period / 4)
    } else {
        BATCH_WINDOW
    }
}

/// [`network_pacing::batch_payload_limit`] with the batch window of a stream at `period`.
/// Always one datagram at least; never more than the 1 ms limit.
pub fn batch_payload_limit(
    bps: u64,
    datagram: usize,
    ipv6: bool,
    maximum: usize,
    period: Duration,
) -> usize {
    let window = batch_window(period);
    if window == BATCH_WINDOW {
        // The unchanged path: the same function, so not a byte differs.
        return network_pacing::batch_payload_limit(bps, datagram, ipv6, maximum);
    }
    let wire_packet = datagram.saturating_add(network_pacing::overhead(ipv6)) as u64;
    let window_ns = window.as_nanos().min(u128::from(u64::MAX)) as u64;
    let bytes = (u128::from(bps) * u128::from(window_ns) / 8_000_000_000) as u64;
    let packets = (bytes / wire_packet.max(1)).max(1);
    packets
        .saturating_mul(datagram as u64)
        .min(maximum as u64)
        .max(datagram as u64) as usize
}

/// [`network_pacing::startup_batch_payload_limit`] with the batch window of a stream at
/// `period`: the first wire frames keep their start-up cap.
pub fn startup_batch_payload_limit(
    frame: u32,
    bps: u64,
    datagram: usize,
    ipv6: bool,
    maximum: usize,
    period: Duration,
) -> usize {
    let cap = network_pacing::startup_batch_cap(frame, maximum);
    batch_payload_limit(bps, datagram, ipv6, cap, period)
}

/// The congestion control's inter-arrival group window, µs: [`BURST_US`], and above 120 fps no
/// more than half the frame period, so consecutive frames never share a group.
pub fn group_burst_us(period: Duration) -> u64 {
    if above_120_fps(period) {
        let half = (period.as_micros() / 2).min(u128::from(BURST_US)) as u64;
        half.max(1)
    } else {
        BURST_US
    }
}

/// [`batch_payload_limit`] with tighter GSO chunk caps on wireless or unknown-route paths.
/// Healthy confirmed wired LAN paths keep `maximum` unchanged.
pub fn path_batch_payload_limit(
    bps: u64,
    datagram: usize,
    ipv6: bool,
    maximum: usize,
    period: Duration,
    wireless_or_unknown: bool,
) -> usize {
    let cap = if wireless_or_unknown {
        maximum.min(WIRELESS_GSO_CAP_BYTES).max(datagram)
    } else {
        maximum
    };
    batch_payload_limit(bps, datagram, ipv6, cap, period)
}

/// Burst ceiling for an unknown-route client during soft-start: `SOFT_START_MULTIPLIER` times
/// stream bitrate (floored at 1.25x wire demand, clamped below `route_ceiling`).
pub fn soft_start_ceiling_bps(route_ceiling: u64, stream_kbps: u32, needed_bps: u64) -> u64 {
    let target = u64::from(stream_kbps)
        .saturating_mul(1000 * SOFT_START_MULTIPLIER)
        .max(needed_bps.saturating_add(needed_bps / 4))
        .max(1_000_000);
    route_ceiling.min(target).max(1)
}

/// Lifecycle state of [`UnknownRouteSoftStart`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftStartState {
    /// Applying the temporary `~4x` start-burst ceiling while probing clean FEC/RTT.
    Active,
    /// Settled cleanly: zero ceiling and zero added latency on healthy wired LAN streams.
    UnthrottledLan,
    /// Loss or RTT queueing occurred during soft-start: caller should latch adaptive pacing.
    AdaptivePacingLatched,
}

impl SoftStartState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::UnthrottledLan => "unthrottled_lan",
            Self::AdaptivePacingLatched => "adaptive_pacing_latched",
        }
    }
}

/// One observation fed into [`UnknownRouteSoftStart::observe`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SoftStartSample {
    /// Clean frames delivered since stream start (cumulative or delta summed by caller).
    pub frames: u64,
    /// Whether any FEC block loss or socket send loss happened in this interval.
    pub loss: bool,
    /// Latest control-channel RTT (`Duration::ZERO` when unavailable).
    pub rtt: Duration,
}

/// Brief 1.5 s unknown-route soft-start burst guard (`PacketPacing::Auto` when `clientWireless`
/// is absent). Protects unknown Wi-Fi / hotspot clients from 800 Mbps GSO startup bursts while
/// adding zero overhead once a wired LAN path proves clean.
#[derive(Clone, Debug)]
pub struct UnknownRouteSoftStart {
    state: SoftStartState,
    started: Option<Instant>,
    rtt_floor: Option<Duration>,
    clean_frames: u64,
}

impl Default for UnknownRouteSoftStart {
    fn default() -> Self {
        Self::new(true)
    }
}

impl UnknownRouteSoftStart {
    /// Create a soft-start guard. Pass `unknown_route = false` for routes already known to be
    /// confirmed wired LAN or already owned by wireless adaptive pacing.
    pub fn new(unknown_route: bool) -> Self {
        Self {
            state: if unknown_route {
                SoftStartState::Active
            } else {
                SoftStartState::UnthrottledLan
            },
            started: None,
            rtt_floor: None,
            clean_frames: 0,
        }
    }

    pub fn state(&self) -> SoftStartState {
        self.state
    }

    /// Current burst ceiling in bps while [`SoftStartState::Active`], or `None` once settled to
    /// [`SoftStartState::UnthrottledLan`] (zero overhead) or handed off to adaptive pacing.
    pub fn ceiling_bps(
        &self,
        route_ceiling: u64,
        stream_kbps: u32,
        needed_bps: u64,
    ) -> Option<u64> {
        match self.state {
            SoftStartState::Active => Some(soft_start_ceiling_bps(
                route_ceiling,
                stream_kbps,
                needed_bps,
            )),
            SoftStartState::UnthrottledLan | SoftStartState::AdaptivePacingLatched => None,
        }
    }

    /// Effective rate applying the soft-start envelope while active, returning `route_ceiling`
    /// verbatim once settled to wired LAN.
    pub fn apply_bps(&self, route_ceiling: u64, stream_kbps: u32, needed_bps: u64) -> u64 {
        self.ceiling_bps(route_ceiling, stream_kbps, needed_bps)
            .unwrap_or(route_ceiling)
    }

    /// Observe periodic FEC/RTT status; returns the new [`SoftStartState`] whenever a transition
    /// occurs.
    pub fn observe(&mut self, now: Instant, sample: SoftStartSample) -> Option<SoftStartState> {
        if self.state != SoftStartState::Active {
            return None;
        }
        let started = *self.started.get_or_insert(now);
        let queue_spike = if !sample.rtt.is_zero() {
            let floor = match self.rtt_floor {
                Some(prev) => {
                    let next = prev.min(sample.rtt);
                    self.rtt_floor = Some(next);
                    next
                }
                None => {
                    self.rtt_floor = Some(sample.rtt);
                    sample.rtt
                }
            };
            sample.rtt > floor.saturating_add((floor / 2).max(SOFT_START_QUEUE_MARGIN))
        } else {
            false
        };
        if sample.loss || queue_spike {
            self.state = SoftStartState::AdaptivePacingLatched;
            return Some(self.state);
        }
        self.clean_frames = self.clean_frames.saturating_add(sample.frames);
        if now.saturating_duration_since(started) >= SOFT_START_WINDOW
            && self.clean_frames >= SOFT_START_MIN_CLEAN_FRAMES
        {
            self.state = SoftStartState::UnthrottledLan;
            return Some(self.state);
        }
        None
    }
}

/// Receive-side irregular-interval counters supplied by client telemetry or arrival tracking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReceiveGapSummary {
    /// Frames received in the window.
    pub frames: u32,
    /// Intervals deviating noticeably from the expected frame period (bunched or late arrivals).
    pub irregular: u32,
    /// Receive gaps >= 25 ms (excluding pauses).
    pub gaps_25ms_plus: u32,
    /// Longest receive gap in the window, µs.
    pub max_gap_us: u32,
}

/// Primary side responsible for irregular frame spacing in a window (#144 diagnostics).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapAttribution {
    Clean,
    HostSend,
    NetworkOrReceive,
    Both,
}

impl GapAttribution {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::HostSend => "host_send",
            Self::NetworkOrReceive => "network_or_receive",
            Self::Both => "both",
        }
    }
}

/// Structured host-side vs receive-side irregular-interval report for #144 diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrregularGapReport {
    pub attribution: GapAttribution,
    pub host_frames: u32,
    pub host_irregular: u32,
    pub host_bunched: u32,
    pub host_late_or_skipped: u32,
    pub host_jitter_us: u32,
    pub host_max_gap_us: u32,
    pub receive_frames: u32,
    pub receive_irregular: u32,
    pub receive_gaps_25ms_plus: u32,
    pub receive_max_gap_us: u32,
}

impl IrregularGapReport {
    /// Classify a window from host [`SendGapSummary`] and receive-side [`ReceiveGapSummary`].
    /// At least 2% irregular intervals (or >= 2 irregular intervals in small windows) triggers
    /// attribution on that side so isolated single-frame scheduler blips do not raise noise.
    pub fn classify(host: SendGapSummary, receive: ReceiveGapSummary) -> Self {
        let host_late_or_skipped = host.late.saturating_add(host.skipped);
        let host_irregular = host.bunched.saturating_add(host_late_or_skipped);
        let host_bad = is_irregular(host_irregular, host.frames);
        let recv_bad =
            is_irregular(receive.irregular, receive.frames) || receive.gaps_25ms_plus >= 2;
        let attribution = match (host_bad, recv_bad) {
            (false, false) => GapAttribution::Clean,
            (true, false) => GapAttribution::HostSend,
            (false, true) => GapAttribution::NetworkOrReceive,
            (true, true) => GapAttribution::Both,
        };
        Self {
            attribution,
            host_frames: host.frames,
            host_irregular,
            host_bunched: host.bunched,
            host_late_or_skipped,
            host_jitter_us: host.jitter_us,
            host_max_gap_us: host.max_gap_us,
            receive_frames: receive.frames,
            receive_irregular: receive.irregular,
            receive_gaps_25ms_plus: receive.gaps_25ms_plus,
            receive_max_gap_us: receive.max_gap_us,
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "attribution": self.attribution.as_str(),
            "host_frames": self.host_frames,
            "host_irregular": self.host_irregular,
            "host_bunched": self.host_bunched,
            "host_late_or_skipped": self.host_late_or_skipped,
            "host_jitter_us": self.host_jitter_us,
            "host_max_gap_us": self.host_max_gap_us,
            "receive_frames": self.receive_frames,
            "receive_irregular": self.receive_irregular,
            "receive_gaps_25ms_plus": self.receive_gaps_25ms_plus,
            "receive_max_gap_us": self.receive_max_gap_us,
        })
    }
}

fn is_irregular(irregular: u32, frames: u32) -> bool {
    if frames == 0 || irregular < 2 {
        return false;
    }
    u64::from(irregular).saturating_mul(100) >= u64::from(frames).saturating_mul(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framegen::Rate;

    const DATAGRAMS: [usize; 4] = [576, 1024, 1408, 1452];
    const RATES: [u64; 9] = [
        0,
        1,
        1_000_000,
        20_000_000,
        150_000_000,
        800_000_000,
        2_500_000_000,
        10_000_000_000,
        u64::MAX,
    ];
    const MAXIMA: [usize; 5] = [1, 1024, 4096, 16 * 1024, 64 * 1024];
    const FRAMES: [u32; 6] = [0, 1, 7, 8, 9, 100_000];

    fn period(millihz: u32) -> Duration {
        Rate(millihz).period()
    }

    /// Every rate a stream may run at up to 120 fps, as the stream and as a float compute it.
    fn periods_up_to_120() -> Vec<Duration> {
        let mut periods: Vec<Duration> = [
            1_000, 24_000, 30_000, 50_000, 59_940, 60_000, 72_000, 90_000, 100_000, 119_880,
            120_000,
        ]
        .into_iter()
        .map(period)
        .collect();
        periods.push(Duration::from_secs_f64(1. / 120.));
        periods.push(Duration::ZERO);
        periods.push(Duration::from_secs(1));
        periods
    }

    #[test]
    fn at_120_fps_and_below_every_batch_is_as_before() {
        for period in periods_up_to_120() {
            assert!(!above_120_fps(period), "{period:?}");
            assert_eq!(batch_window(period), BATCH_WINDOW);
            for bps in RATES {
                for datagram in DATAGRAMS {
                    for ipv6 in [false, true] {
                        for maximum in MAXIMA {
                            assert_eq!(
                                batch_payload_limit(bps, datagram, ipv6, maximum, period),
                                network_pacing::batch_payload_limit(bps, datagram, ipv6, maximum),
                                "{period:?} {bps} {datagram} {ipv6} {maximum}"
                            );
                            for frame in FRAMES {
                                assert_eq!(
                                    startup_batch_payload_limit(
                                        frame, bps, datagram, ipv6, maximum, period
                                    ),
                                    network_pacing::startup_batch_payload_limit(
                                        frame, bps, datagram, ipv6, maximum
                                    ),
                                    "{period:?} {frame} {bps} {datagram} {ipv6} {maximum}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn at_120_fps_and_below_every_group_is_as_before() {
        for period in periods_up_to_120() {
            assert_eq!(group_burst_us(period), BURST_US, "{period:?}");
        }
    }

    #[test]
    fn above_120_fps_is_any_faster_rate() {
        for millihz in [
            120_001, 121_000, 144_000, 165_000, 240_000, 480_000, 1_000_000,
        ] {
            assert!(above_120_fps(period(millihz)), "{millihz}");
        }
    }

    #[test]
    fn a_batch_holds_a_quarter_frame_once_that_is_under_a_millisecond() {
        // 144 and 240 Hz: a quarter frame is still more than 1 ms, so the batch stays.
        assert_eq!(batch_window(period(144_000)), BATCH_WINDOW);
        assert_eq!(batch_window(period(240_000)), BATCH_WINDOW);
        assert_eq!(
            batch_window(period(480_000)),
            Duration::from_nanos(2_083_333 / 4)
        );
        assert_eq!(batch_window(period(1_000_000)), Duration::from_micros(250));
        // 200 Mbps of 1408-byte datagrams over IPv4 (1474 wire bytes): 16 per millisecond,
        // 8 per 520.8 µs at 480 Hz and 4 per 250 µs at 1000 Hz.
        let limit =
            |millihz| batch_payload_limit(200_000_000, 1408, false, 1 << 20, period(millihz));
        assert_eq!(limit(120_000), 16 * 1408);
        assert_eq!(limit(240_000), 16 * 1408);
        assert_eq!(limit(480_000), 8 * 1408);
        assert_eq!(limit(1_000_000), 4 * 1408);
    }

    #[test]
    fn a_faster_stream_never_sends_a_bigger_batch() {
        for millihz in [
            121_000, 144_000, 240_000, 360_000, 480_000, 500_000, 1_000_000,
        ] {
            for bps in RATES {
                for datagram in DATAGRAMS {
                    for maximum in MAXIMA {
                        let scaled =
                            batch_payload_limit(bps, datagram, true, maximum, period(millihz));
                        let fixed =
                            network_pacing::batch_payload_limit(bps, datagram, true, maximum);
                        assert!(
                            scaled <= fixed.max(datagram),
                            "{millihz} {bps} {datagram} {maximum}"
                        );
                        assert!(scaled >= datagram, "one datagram at least");
                    }
                }
            }
        }
    }

    #[test]
    fn the_first_frames_keep_their_start_up_cap_at_high_rates() {
        let at = |frame| {
            startup_batch_payload_limit(
                frame,
                10_000_000_000,
                1408,
                false,
                64 * 1024,
                period(480_000),
            )
        };
        assert!(at(1) <= network_pacing::STARTUP_BATCH_CAP_BYTES);
        assert_eq!(at(0), at(network_pacing::STARTUP_BATCH_FRAMES + 1));
    }

    #[test]
    fn consecutive_frames_never_share_a_group_above_120_fps() {
        assert_eq!(group_burst_us(period(144_000)), 3_472);
        assert_eq!(group_burst_us(period(240_000)), 2_083);
        assert_eq!(group_burst_us(period(480_000)), 1_041);
        assert_eq!(group_burst_us(period(1_000_000)), 500);
        for millihz in [
            120_001, 144_000, 165_000, 240_000, 360_000, 480_000, 1_000_000,
        ] {
            let p = period(millihz);
            let burst = group_burst_us(p);
            assert!(burst < p.as_micros() as u64, "{millihz}");
            assert!(burst <= BURST_US);
        }
    }

    #[test]
    fn wireless_or_unknown_paths_apply_tighter_gso_caps_while_wired_stays_unchanged() {
        let wired =
            path_batch_payload_limit(800_000_000, 1408, false, 64 * 1024, period(240_000), false);
        let wireless =
            path_batch_payload_limit(800_000_000, 1408, false, 64 * 1024, period(240_000), true);
        assert_eq!(
            wired,
            batch_payload_limit(800_000_000, 1408, false, 64 * 1024, period(240_000))
        );
        assert!(wireless <= WIRELESS_GSO_CAP_BYTES);
        assert!(wireless < wired);
        assert!(wireless >= 1408);
    }

    #[test]
    fn unknown_route_soft_start_opens_to_unthrottled_lan_after_clean_window() {
        let start = Instant::now();
        let mut guard = UnknownRouteSoftStart::new(true);
        assert_eq!(guard.state(), SoftStartState::Active);
        // 50 Mbps stream on 800 Mbps wired host: soft-start caps at 4x = 200 Mbps.
        assert_eq!(
            guard.apply_bps(800_000_000, 50_000, 60_000_000),
            200_000_000
        );
        // Clean frames before 1.5 s keep soft-start active.
        assert_eq!(
            guard.observe(
                start + Duration::from_millis(500),
                SoftStartSample {
                    frames: 30,
                    loss: false,
                    rtt: Duration::from_millis(2),
                },
            ),
            None
        );
        assert_eq!(guard.state(), SoftStartState::Active);
        // After 1.5 s of clean FEC & stable RTT, opens smoothly to 0-overhead unthrottled LAN.
        assert_eq!(
            guard.observe(
                start + SOFT_START_WINDOW + Duration::from_millis(500),
                SoftStartSample {
                    frames: 60,
                    loss: false,
                    rtt: Duration::from_millis(3),
                },
            ),
            Some(SoftStartState::UnthrottledLan)
        );
        assert_eq!(guard.ceiling_bps(800_000_000, 50_000, 60_000_000), None);
        assert_eq!(
            guard.apply_bps(800_000_000, 50_000, 60_000_000),
            800_000_000
        );
    }

    #[test]
    fn unknown_route_soft_start_latches_adaptive_pacing_on_loss_or_queue_spike() {
        let start = Instant::now();
        let mut on_loss = UnknownRouteSoftStart::new(true);
        assert_eq!(
            on_loss.observe(
                start,
                SoftStartSample {
                    frames: 10,
                    loss: true,
                    rtt: Duration::from_millis(4),
                },
            ),
            Some(SoftStartState::AdaptivePacingLatched)
        );
        assert_eq!(on_loss.state(), SoftStartState::AdaptivePacingLatched);

        let mut on_queue = UnknownRouteSoftStart::new(true);
        assert_eq!(
            on_queue.observe(
                start,
                SoftStartSample {
                    frames: 15,
                    loss: false,
                    rtt: Duration::from_millis(3),
                },
            ),
            None
        );
        // 3 ms baseline + 8 ms margin = 11 ms; 20 ms signals queueing immediately.
        assert_eq!(
            on_queue.observe(
                start + Duration::from_millis(400),
                SoftStartSample {
                    frames: 15,
                    loss: false,
                    rtt: Duration::from_millis(20),
                },
            ),
            Some(SoftStartState::AdaptivePacingLatched)
        );
    }

    #[test]
    fn gap_attribution_separates_host_send_and_receive_irregularities() {
        let clean_host = SendGapSummary {
            frames: 240,
            on_time: 239,
            period_us: 4_166,
            ..SendGapSummary::default()
        };
        let bad_host = SendGapSummary {
            frames: 240,
            bunched: 10,
            late: 6,
            on_time: 223,
            jitter_us: 1_800,
            max_gap_us: 9_000,
            period_us: 4_166,
            ..SendGapSummary::default()
        };
        let clean_recv = ReceiveGapSummary {
            frames: 240,
            irregular: 1,
            gaps_25ms_plus: 0,
            max_gap_us: 5_000,
        };
        let bad_recv = ReceiveGapSummary {
            frames: 240,
            irregular: 12,
            gaps_25ms_plus: 3,
            max_gap_us: 32_000,
        };
        assert_eq!(
            IrregularGapReport::classify(clean_host, clean_recv).attribution,
            GapAttribution::Clean
        );
        let host_only = IrregularGapReport::classify(bad_host, clean_recv);
        assert_eq!(host_only.attribution, GapAttribution::HostSend);
        assert_eq!(host_only.host_irregular, 16);
        assert_eq!(host_only.to_json()["attribution"], "host_send");
        assert_eq!(
            IrregularGapReport::classify(clean_host, bad_recv).attribution,
            GapAttribution::NetworkOrReceive
        );
        assert_eq!(
            IrregularGapReport::classify(bad_host, bad_recv).attribution,
            GapAttribution::Both
        );
    }
}
