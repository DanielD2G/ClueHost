//! Host Couch Party Audio coordinator (`PartyHub`), `0x554C` control dispatcher,
//! multi-client slot registry, and host PC couch-speaker mirror lifecycle.

use crate::{
    session_actions::Failure,
    state::{Session, Shared},
    stream::control::{ControlPeer, ControlSocket},
};
use butterpollo_media_policy::audio_dsp::party::{MAX_SLOTS, PartyControls, PartyVoiceBus};
use butterpollo_session::{session::Role, session_state::Refusal, state::Client};
use butterpollo_win_io::audio_party_route::{self, CouchMirror, CouchMirrorRing};
use rubylight_native_api::{
    error::ErrorCode,
    party_audio::{
        DuckingLevel, HostOutputMode, HostOutputState, OwnMix, PartyAudioState as ApiState,
        PartyAudioWrite, SlotMix, reason as api_reason,
    },
};
use rubylight_protocol::party_audio::{
    self, DUCK_CLEAR_Q15, DUCK_OFF_Q15, DUCK_SUBTLE_Q15, MAX_GAME_GAIN_Q15, MAX_PAN_Q15,
    MIN_DUCK_Q15, MIN_PAN_Q15, Opcode, PARTY_AUDIO_CONTROL_MESSAGE_TYPE, PartyAudioCommand,
    PartyAudioMessage, PartyAudioState as WireState, SlotSummary, UNITY_GAIN_Q15,
    flags as wire_flags, gain_q15_to_pct, pan_pct_to_q15, pan_q15_to_pct, pct_to_gain_q15,
    slot_flags,
};
use rusty_enet::{Host, Packet, PacketKind, PeerID};
use std::{
    collections::{HashMap, VecDeque},
    net::UdpSocket,
    path::Path,
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const WARNING_MIRROR: &str = "party_audio_mirror";
const VAD_BROADCAST_MIN_INTERVAL: Duration = Duration::from_millis(120);
const MIRROR_UNAVAILABLE_MSG: &str = "Could not play on PC speakers while streaming (device busy or disconnected). Headphones and remote devices continue normally.";
const MIRROR_OWNER_ONLY_MSG: &str =
    "Only the device hosting this session can change PC speaker output.";

#[derive(Clone, Copy)]
struct SavedOwnerMix {
    game_gain_q15: u16,
    voice_gain_q15: u16,
    duck_depth_q15: u16,
    ducking_enabled: bool,
    muted: bool,
}

struct Participant {
    /// Physical index in `PartyVoiceBus` (`0..MAX_SLOTS`).
    bus_index: usize,
    /// Stable logical slot ID (`1..=MAX_SLOTS`).
    slot_id: u32,
    launch_id: String,
    client_uuid: String,
    device_name: String,
    app_id: u32,
    is_owner: bool,
    opted_in: bool,
    controls: Arc<PartyControls>,
    outgoing: VecDeque<Vec<u8>>,
    wake: Option<Arc<UdpSocket>>,
}

#[derive(Default)]
struct HubInner {
    participants: Vec<Participant>,
    host_output_mode: HostOutputMode,
    mirror: Option<CouchMirror>,
    mirror_fault: Option<String>,
    owner_recall: HashMap<(String, u32), SavedOwnerMix>,
    revision: u64,
    last_vad_broadcast: Option<Instant>,
}

/// Host-wide coordinator for Couch Party Audio slots, mix controls, and PC speaker mirroring.
pub struct PartyHub {
    voice_bus: Arc<PartyVoiceBus>,
    mirror_active: AtomicBool,
    vad_broadcast_dirty: AtomicBool,
    mirror_ring: RwLock<Option<Arc<CouchMirrorRing>>>,
    inner: Mutex<HubInner>,
}

impl Default for PartyHub {
    fn default() -> Self {
        Self::new()
    }
}

impl PartyHub {
    pub fn new() -> Self {
        Self {
            voice_bus: Arc::new(PartyVoiceBus::new()),
            mirror_active: AtomicBool::new(false),
            vad_broadcast_dirty: AtomicBool::new(false),
            mirror_ring: RwLock::new(None),
            inner: Mutex::new(HubInner::default()),
        }
    }

    pub fn voice_bus(&self) -> &Arc<PartyVoiceBus> {
        &self.voice_bus
    }

    /// Lock-free hot-path mirror tap called from the owner's audio thread after `CouchAudio::process`.
    /// Executes one relaxed atomic load (0.00 ms) when couch mirroring is off.
    #[inline]
    pub fn push_mirror(&self, samples: &[f32], channels: usize, is_owner: bool) {
        if !is_owner || !self.mirror_active.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(guard) = self.mirror_ring.try_read()
            && let Some(ring) = guard.as_ref()
        {
            ring.push_interleaved(samples, channels);
        }
    }

    /// Registers a live stream session (idempotent) and returns its `(slot_id, controls)`.
    pub fn register_stream(&self, s: &Session) -> (u32, Arc<PartyControls>) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = inner
            .participants
            .iter()
            .find(|p| p.launch_id == s.launch.id)
        {
            return (existing.slot_id, existing.controls.clone());
        }
        let Some(bus_index) =
            (0..MAX_SLOTS).find(|idx| !inner.participants.iter().any(|p| p.bus_index == *idx))
        else {
            return (0, Arc::new(PartyControls::new()));
        };
        let slot_id = (bus_index as u32) + 1;
        let is_owner = s.launch.guest().is_none();
        let opted_in = party_audio::requested(
            s.launch
                .options
                .get(party_audio::LAUNCH_PARAMETER)
                .map(String::as_str),
        );
        let controls = Arc::new(PartyControls::new());
        controls.set_self_slot_id(slot_id);
        if is_owner
            && let Some(saved) = inner
                .owner_recall
                .get(&(s.launch.client.uuid.clone(), s.launch.app_id))
                .copied()
        {
            controls.set_own_mix(
                saved.game_gain_q15,
                saved.voice_gain_q15,
                saved.duck_depth_q15,
                saved.ducking_enabled,
                saved.muted,
            );
        }
        if let Some(slot) = self.voice_bus.slot(bus_index) {
            slot.assign(slot_id);
            slot.set_mic_inactive();
        }
        inner.participants.push(Participant {
            bus_index,
            slot_id,
            launch_id: s.launch.id.clone(),
            client_uuid: s.launch.client.uuid.clone(),
            device_name: s.launch.client.name.clone(),
            app_id: s.launch.app_id,
            is_owner,
            opted_in,
            controls: controls.clone(),
            outgoing: VecDeque::new(),
            wake: None,
        });
        inner.revision = inner.revision.wrapping_add(1);
        recompute_active(&mut inner);
        queue_broadcast(&mut inner, &self.voice_bus);
        (slot_id, controls)
    }

    /// Unregisters a stream when its audio thread or control peer ends. Stops PC speaker
    /// mirroring and restores the speaker journal when the last stream exits.
    pub fn unregister_stream(&self, launch_id: &str, directory: &Path) {
        let dropped_mirror = {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(pos) = inner
                .participants
                .iter()
                .position(|p| p.launch_id == launch_id)
            else {
                return;
            };
            let removed = inner.participants.remove(pos);
            if let Some(slot) = self.voice_bus.slot(removed.bus_index) {
                slot.assign(0);
            }
            for other in &inner.participants {
                if let Some(ctrl) = other.controls.slot(removed.bus_index) {
                    ctrl.reset(0);
                }
            }
            inner.revision = inner.revision.wrapping_add(1);
            recompute_active(&mut inner);
            if inner.participants.is_empty() {
                inner.host_output_mode = HostOutputMode::RemoteOnly;
                inner.mirror_fault = None;
                self.mirror_active.store(false, Ordering::Release);
                *self
                    .mirror_ring
                    .write()
                    .unwrap_or_else(PoisonError::into_inner) = None;
                inner.mirror.take()
            } else {
                queue_broadcast(&mut inner, &self.voice_bus);
                None
            }
        };
        drop(dropped_mirror);
        if self.is_empty() {
            let _ = audio_party_route::recover(directory);
        }
    }

    /// Stops any active mirror thread and runs crash-safe speaker recovery on app stop / shutdown.
    pub fn teardown(&self, directory: &Path) {
        let mirror = {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            inner.host_output_mode = HostOutputMode::RemoteOnly;
            inner.mirror_fault = None;
            self.mirror_active.store(false, Ordering::Release);
            *self
                .mirror_ring
                .write()
                .unwrap_or_else(PoisonError::into_inner) = None;
            inner.mirror.take()
        };
        drop(mirror);
        if let Err(error) = audio_party_route::recover(directory) {
            tracing::warn!(%error, "party-audio speaker recovery failed during teardown");
        }
    }

    pub fn is_empty(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .participants
            .is_empty()
    }

    /// Looks up `(bus_index, slot_id)` for a live launch ID (used by `mic/party_tap.rs`).
    pub fn slot_for_launch(&self, launch_id: &str) -> Option<(usize, u32)> {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner
            .participants
            .iter()
            .find(|p| p.launch_id == launch_id)
            .map(|p| (p.bus_index, p.slot_id))
    }

    /// Pushes decoded mono 48 kHz voice PCM directly into the lock-free voice slot ring, and
    /// broadcasts a rate-limited `0x554C StateSync` off any stream audio thread on `(mic_active,
    /// speaking)` edge transitions so live speaking LEDs update immediately.
    pub fn push_voice_pcm(&self, bus_index: usize, slot_id: u32, pcm: &[f32]) {
        if let Some(slot) = self.voice_bus.slot(bus_index)
            && slot.occupied()
            && slot.slot_id() == slot_id
            && slot.push_mono(pcm)
        {
            self.broadcast_vad_edge();
        }
    }

    /// Marks a slot's microphone as idle (no recent speech) and broadcasts an edge update if
    /// `speaking` cleared.
    pub fn mark_voice_idle(&self, bus_index: usize, slot_id: u32) {
        if let Some(slot) = self.voice_bus.slot(bus_index)
            && slot.occupied()
            && slot.slot_id() == slot_id
            && slot.set_mic_idle()
        {
            self.broadcast_vad_edge();
        }
    }

    fn broadcast_vad_edge(&self) {
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner
            .last_vad_broadcast
            .is_some_and(|last| now.saturating_duration_since(last) < VAD_BROADCAST_MIN_INTERVAL)
        {
            self.vad_broadcast_dirty.store(true, Ordering::Release);
            return;
        }
        self.vad_broadcast_dirty.store(false, Ordering::Release);
        inner.last_vad_broadcast = Some(now);
        inner.revision = inner.revision.wrapping_add(1);
        queue_broadcast(&mut inner, &self.voice_bus);
    }

    /// Flushes any rate-limited `(mic_active, speaking)` edge transition once the cooldown window
    /// elapses so a brief speech burst never leaves a speaking LED stuck on. Fast-paths with a
    /// single atomic load when clean so steady-state 20 ms sweeps never take `self.inner`.
    pub fn flush_vad_broadcast(&self) {
        if !self.vad_broadcast_dirty.load(Ordering::Acquire) {
            return;
        }
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.vad_broadcast_dirty.load(Ordering::Relaxed)
            || inner.last_vad_broadcast.is_some_and(|last| {
                now.saturating_duration_since(last) < VAD_BROADCAST_MIN_INTERVAL
            })
        {
            return;
        }
        self.vad_broadcast_dirty.store(false, Ordering::Release);
        inner.last_vad_broadcast = Some(now);
        inner.revision = inner.revision.wrapping_add(1);
        queue_broadcast(&mut inner, &self.voice_bus);
    }

    /// Ensures all live `Role::Stream` sessions are synced into the participant table.
    pub fn sync_from_sessions(&self, h: &Shared) {
        let live_streams: Vec<Arc<Session>> = {
            let sessions = h.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            sessions
                .active
                .values()
                .filter(|s| !s.stopping() && s.launch.role == Role::Stream)
                .cloned()
                .collect()
        };
        let live_ids: Vec<String> = live_streams.iter().map(|s| s.launch.id.clone()).collect();
        let stale: Vec<String> = {
            let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            inner
                .participants
                .iter()
                .filter(|p| !live_ids.contains(&p.launch_id))
                .map(|p| p.launch_id.clone())
                .collect()
        };
        for id in stale {
            self.unregister_stream(&id, &h.directory);
        }
        for s in &live_streams {
            let _ = self.register_stream(s);
        }
    }

    /// Builds the Native API v1 `PartyAudioState` snapshot for `client`.
    pub fn api_state(&self, h: &Shared, client: &Client) -> ApiState {
        self.sync_from_sessions(h);
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(caller) = inner
            .participants
            .iter()
            .find(|p| p.client_uuid == client.uuid)
        else {
            return ApiState {
                revision: inner.revision,
                active: false,
                reason: Some(api_reason::NO_SESSION.to_owned()),
                caller_slot_id: 0,
                caller_is_owner: false,
                host_output: HostOutputState {
                    mode: inner.host_output_mode,
                    configurable: false,
                    endpoint_name: None,
                    reason: Some(api_reason::NO_SESSION.to_owned()),
                    message: None,
                },
                own_mix: OwnMix::default(),
                slots: Vec::new(),
            };
        };
        build_api_state(h, &inner, caller, &self.voice_bus, client)
    }

    /// Applies a `POST /api/native/v1/audio/party` write from `client`.
    pub fn apply_api_write(
        &self,
        h: &Shared,
        client: &Client,
        write: &PartyAudioWrite,
    ) -> Result<ApiState, Failure> {
        self.sync_from_sessions(h);
        let caller_launch = {
            let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            inner
                .participants
                .iter()
                .find(|p| p.client_uuid == client.uuid)
                .map(|p| (p.launch_id.clone(), p.is_owner))
        };
        let Some((launch_id, is_owner)) = caller_launch else {
            return Err(Failure::from(Refusal::NoSession));
        };
        if let Some(own) = write.own_mix {
            if own.game_volume_pct.is_some_and(|v| v > 100) {
                return Err(Failure::new(
                    ErrorCode::InvalidRequest,
                    "game_volume_pct must be between 0 and 100.",
                ));
            }
            if own.voice_volume_pct.is_some_and(|v| v > 200) {
                return Err(Failure::new(
                    ErrorCode::InvalidRequest,
                    "voice_volume_pct must be between 0 and 200.",
                ));
            }
            if own.ducking == Some(DuckingLevel::Unknown) {
                return Err(Failure::new(
                    ErrorCode::InvalidRequest,
                    "ducking must be off, subtle, or clear.",
                ));
            }
        }
        for slot in &write.slot_updates {
            if slot.volume_pct.is_some_and(|v| v > 200) {
                return Err(Failure::new(
                    ErrorCode::InvalidRequest,
                    "slot volume_pct must be between 0 and 200.",
                ));
            }
            if slot.pan.is_some_and(|p| !(-100..=100).contains(&p)) {
                return Err(Failure::new(
                    ErrorCode::InvalidRequest,
                    "slot pan must be between -100 and 100.",
                ));
            }
        }
        if let Some(mode) = write.host_output_mode {
            if mode == HostOutputMode::Unknown {
                return Err(Failure::new(
                    ErrorCode::InvalidRequest,
                    "host_output_mode must be remote_only or couch_mirror.",
                ));
            }
            let can_change_host_output = is_owner || client.allows_host_control();
            if !can_change_host_output {
                return Err(Failure::new(
                    ErrorCode::NotSessionOwner,
                    MIRROR_OWNER_ONLY_MSG,
                ));
            }
        }

        if let Some(mode) = write.host_output_mode {
            self.set_host_output_mode(h, mode)?;
        }

        {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            let target_indices: Vec<(u32, usize)> = inner
                .participants
                .iter()
                .map(|p| (p.slot_id, p.bus_index))
                .collect();
            let Some(p) = inner
                .participants
                .iter_mut()
                .find(|p| p.launch_id == launch_id)
            else {
                return Err(Failure::from(Refusal::NoSession));
            };
            if let Some(own) = write.own_mix {
                let game_q15 = own
                    .game_volume_pct
                    .map_or_else(|| p.controls.game_gain_q15(), |v| pct_to_gain_q15(v, 100));
                let voice_q15 = own
                    .voice_volume_pct
                    .map_or_else(|| p.controls.voice_gain_q15(), |v| pct_to_gain_q15(v, 200));
                let (duck_depth_q15, ducking_enabled) = match own.ducking {
                    Some(level) => ducking_level_to_q15(level),
                    None => (p.controls.duck_depth_q15(), p.controls.ducking_enabled()),
                };
                let muted = own.muted.unwrap_or_else(|| p.controls.muted());
                p.controls
                    .set_own_mix(game_q15, voice_q15, duck_depth_q15, ducking_enabled, muted);
                let recall_key = (p.client_uuid.clone(), p.app_id);
                let is_owner_p = p.is_owner;
                if is_owner_p {
                    inner.owner_recall.insert(
                        recall_key,
                        SavedOwnerMix {
                            game_gain_q15: game_q15,
                            voice_gain_q15: voice_q15,
                            duck_depth_q15,
                            ducking_enabled,
                            muted,
                        },
                    );
                }
            }
            if !write.slot_updates.is_empty()
                && let Some(p) = inner.participants.iter().find(|p| p.launch_id == launch_id)
            {
                for update in &write.slot_updates {
                    if update.slot_id == p.slot_id {
                        continue; // Never override self-echo exclusion.
                    }
                    if let Some(&(_, bus_idx)) = target_indices
                        .iter()
                        .find(|(sid, _)| *sid == update.slot_id)
                    {
                        let cur = p.controls.slot(bus_idx);
                        let (cur_muted, cur_gain, cur_pan) = cur
                            .filter(|c| c.slot_id() == update.slot_id)
                            .map_or((false, UNITY_GAIN_Q15, 0), |c| {
                                (c.muted_for_me(), c.gain_q15(), c.pan_q15())
                            });
                        let muted = update.muted_for_me.unwrap_or(cur_muted);
                        let gain = update
                            .volume_pct
                            .map_or(cur_gain, |v| pct_to_gain_q15(v, 200));
                        let pan = update.pan.map_or(cur_pan, pan_pct_to_q15);
                        p.controls
                            .set_slot_override(bus_idx, update.slot_id, muted, gain, pan);
                    }
                }
            }
            inner.revision = inner.revision.wrapping_add(1);
            recompute_active(&mut inner);
            queue_broadcast(&mut inner, &self.voice_bus);
            let caller = inner
                .participants
                .iter()
                .find(|p| p.launch_id == launch_id)
                .ok_or(Failure::from(Refusal::NoSession))?;
            Ok(build_api_state(h, &inner, caller, &self.voice_bus, client))
        }
    }

    fn set_host_output_mode(&self, h: &Shared, mode: HostOutputMode) -> Result<(), Failure> {
        let existing_mode = self
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .host_output_mode;
        if existing_mode == mode {
            return Ok(());
        }
        match mode {
            HostOutputMode::RemoteOnly => {
                let dropped = {
                    let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
                    inner.host_output_mode = HostOutputMode::RemoteOnly;
                    inner.mirror_fault = None;
                    self.mirror_active.store(false, Ordering::Release);
                    *self
                        .mirror_ring
                        .write()
                        .unwrap_or_else(PoisonError::into_inner) = None;
                    inner.revision = inner.revision.wrapping_add(1);
                    recompute_active(&mut inner);
                    inner.mirror.take()
                };
                drop(dropped);
                h.warnings.clear(WARNING_MIRROR);
                Ok(())
            }
            HostOutputMode::CouchMirror => {
                #[cfg(any(test, feature = "test-support"))]
                if h.reconnect_fixture.is_some() {
                    // GPU-free test harness: toggle logical state without opening real WASAPI.
                    let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
                    inner.host_output_mode = HostOutputMode::CouchMirror;
                    inner.mirror_fault = None;
                    inner.revision = inner.revision.wrapping_add(1);
                    recompute_active(&mut inner);
                    return Ok(());
                }
                let weak_host = Arc::downgrade(h);
                let on_fault: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |reason| {
                    if let Some(host) = weak_host.upgrade() {
                        host.party_audio.on_mirror_fault(&host, reason);
                    }
                });
                match CouchMirror::start(&h.directory, Some(on_fault)) {
                    Ok(mirror) => {
                        let ring = mirror.ring().clone();
                        let old = {
                            let mut inner =
                                self.inner.lock().unwrap_or_else(PoisonError::into_inner);
                            inner.host_output_mode = HostOutputMode::CouchMirror;
                            inner.mirror_fault = None;
                            *self
                                .mirror_ring
                                .write()
                                .unwrap_or_else(PoisonError::into_inner) = Some(ring);
                            self.mirror_active.store(true, Ordering::Release);
                            inner.revision = inner.revision.wrapping_add(1);
                            recompute_active(&mut inner);
                            inner.mirror.replace(mirror)
                        };
                        drop(old);
                        h.warnings.clear(WARNING_MIRROR);
                        Ok(())
                    }
                    Err(error) => {
                        tracing::warn!(%error, "party audio: couch mirror could not start");
                        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
                        inner.host_output_mode = HostOutputMode::RemoteOnly;
                        inner.mirror_fault = Some(MIRROR_UNAVAILABLE_MSG.to_owned());
                        recompute_active(&mut inner);
                        h.warnings.set(WARNING_MIRROR, MIRROR_UNAVAILABLE_MSG);
                        Err(Failure::new(
                            ErrorCode::TemporarilyUnavailable,
                            MIRROR_UNAVAILABLE_MSG,
                        ))
                    }
                }
            }
            HostOutputMode::Unknown => Err(Failure::new(
                ErrorCode::InvalidRequest,
                "Unknown host_output_mode.",
            )),
        }
    }

    fn on_mirror_fault(&self, h: &Shared, reason: String) {
        self.mirror_active.store(false, Ordering::Release);
        *self
            .mirror_ring
            .write()
            .unwrap_or_else(PoisonError::into_inner) = None;
        let dropped = {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            inner.host_output_mode = HostOutputMode::RemoteOnly;
            inner.mirror_fault = Some(reason.clone());
            inner.revision = inner.revision.wrapping_add(1);
            recompute_active(&mut inner);
            queue_broadcast(&mut inner, &self.voice_bus);
            inner.mirror.take()
        };
        drop(dropped);
        h.warnings.set(WARNING_MIRROR, &reason);
    }
}

/// Syncs slot membership from `multiclient` when guests join, leave, or are swept.
pub(crate) fn sync_slots(h: &Shared) {
    h.party_audio.sync_from_sessions(h);
}

/// Called from `stream/control/extensions.rs` on incoming `0x554C` frames.
pub(crate) fn handle_control(
    h: &Shared,
    control_wake: &Arc<UdpSocket>,
    s: &Arc<Session>,
    payload: &[u8],
    encrypted: bool,
) {
    if !encrypted {
        tracing::debug!("ignoring unencrypted 0x554C party audio packet");
        return;
    }
    let Some(PartyAudioMessage::Command(cmd)) = PartyAudioMessage::decode(payload) else {
        tracing::debug!(len = payload.len(), "invalid 0x554C party audio command");
        return;
    };
    let _ = h.party_audio.register_stream(s);
    match cmd.opcode {
        Opcode::SetOwnMix => apply_wire_own_mix(&h.party_audio, control_wake, s, &cmd),
        Opcode::SetGuestSlot => apply_wire_guest_slot(&h.party_audio, control_wake, s, &cmd),
        Opcode::SetHostOutput => apply_wire_host_output(h, control_wake, s, &cmd),
        Opcode::StateSync => {}
    }
}

/// Called from `stream/control/extensions.rs` in `send_extension_updates` to flush queued `0x554C`
/// `StateSync` packets for opted-in peers. Stock clients never receive `0x554C`.
pub(super) fn send_outgoing(
    h: &Shared,
    control_wake: &Arc<UdpSocket>,
    host: &mut Host<ControlSocket>,
    peer_id: PeerID,
    p: &mut ControlPeer,
    s: &Arc<Session>,
) {
    let opted_in = party_audio::requested(
        s.launch
            .options
            .get(party_audio::LAUNCH_PARAMETER)
            .map(String::as_str),
    );
    let frames: Vec<Vec<u8>> = {
        let mut inner = h
            .party_audio
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let maybe_idx = inner
            .participants
            .iter()
            .position(|part| part.launch_id == s.launch.id);
        let idx = match maybe_idx {
            Some(idx) => idx,
            None if opted_in && s.launch.role == Role::Stream && !s.stopping() => {
                drop(inner);
                let _ = h.party_audio.register_stream(s);
                inner = h
                    .party_audio
                    .inner
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                match inner
                    .participants
                    .iter()
                    .position(|part| part.launch_id == s.launch.id)
                {
                    Some(idx) => idx,
                    None => return,
                }
            }
            None => return,
        };
        let part = &mut inner.participants[idx];
        if !part.opted_in {
            return;
        }
        if part.wake.is_none() {
            part.wake = Some(control_wake.clone());
        }
        if part.outgoing.is_empty() {
            return;
        }
        part.outgoing.drain(..).collect()
    };
    for frame in frames {
        match p.encrypt(s, PARTY_AUDIO_CONTROL_MESSAGE_TYPE, &frame) {
            Ok(message) => {
                if let Err(error) = host
                    .peer_mut(peer_id)
                    .send(0, &Packet::new(message, PacketKind::Reliable))
                {
                    tracing::debug!(%error, "party audio StateSync not sent");
                }
            }
            Err(error) => {
                tracing::debug!(error = %format!("{error:#}"), "party audio StateSync not encrypted");
            }
        }
    }
}

fn apply_wire_own_mix(
    hub: &PartyHub,
    control_wake: &Arc<UdpSocket>,
    s: &Arc<Session>,
    cmd: &PartyAudioCommand,
) {
    let mut inner = hub.inner.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(p) = inner
        .participants
        .iter_mut()
        .find(|p| p.launch_id == s.launch.id)
    else {
        return;
    };
    p.opted_in = true;
    p.wake = Some(control_wake.clone());
    let game_q15 = cmd.game_gain_q15.min(MAX_GAME_GAIN_Q15);
    let voice_q15 = cmd.voice_gain_q15;
    let ducking_enabled = cmd.flags & wire_flags::DUCKING_ENABLED != 0;
    let duck_depth_q15 = if ducking_enabled {
        cmd.duck_depth_q15.clamp(MIN_DUCK_Q15, DUCK_OFF_Q15)
    } else {
        DUCK_OFF_Q15
    };
    let muted = cmd.flags & wire_flags::MUTED != 0;
    p.controls
        .set_own_mix(game_q15, voice_q15, duck_depth_q15, ducking_enabled, muted);
    let is_owner = p.is_owner;
    let recall_key = (p.client_uuid.clone(), p.app_id);
    if is_owner {
        inner.owner_recall.insert(
            recall_key,
            SavedOwnerMix {
                game_gain_q15: game_q15,
                voice_gain_q15: voice_q15,
                duck_depth_q15,
                ducking_enabled,
                muted,
            },
        );
    }
    inner.revision = inner.revision.wrapping_add(1);
    recompute_active(&mut inner);
    queue_state_for_launch(&mut inner, &hub.voice_bus, &s.launch.id);
}

fn apply_wire_guest_slot(
    hub: &PartyHub,
    control_wake: &Arc<UdpSocket>,
    s: &Arc<Session>,
    cmd: &PartyAudioCommand,
) {
    let mut inner = hub.inner.lock().unwrap_or_else(PoisonError::into_inner);
    let target_bus = inner
        .participants
        .iter()
        .find(|p| p.slot_id == cmd.target_slot_id)
        .map(|p| p.bus_index);
    let Some(p) = inner
        .participants
        .iter_mut()
        .find(|p| p.launch_id == s.launch.id)
    else {
        return;
    };
    p.opted_in = true;
    p.wake = Some(control_wake.clone());
    if cmd.target_slot_id != 0
        && cmd.target_slot_id != p.slot_id
        && let Some(bus_index) = target_bus
    {
        let muted_for_me = cmd.flags & wire_flags::MUTED != 0;
        let pan_q15 = cmd.target_pan_q15.clamp(MIN_PAN_Q15, MAX_PAN_Q15);
        p.controls.set_slot_override(
            bus_index,
            cmd.target_slot_id,
            muted_for_me,
            cmd.voice_gain_q15,
            pan_q15,
        );
        inner.revision = inner.revision.wrapping_add(1);
        recompute_active(&mut inner);
    }
    queue_state_for_launch(&mut inner, &hub.voice_bus, &s.launch.id);
}

fn apply_wire_host_output(
    h: &Shared,
    control_wake: &Arc<UdpSocket>,
    s: &Arc<Session>,
    cmd: &PartyAudioCommand,
) {
    let hub = &h.party_audio;
    let is_owner = s.launch.guest().is_none();
    let host_control = h
        .paired
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clients
        .iter()
        .find(|c| c.uuid == s.launch.client.uuid)
        .is_some_and(Client::allows_host_control);
    {
        let mut inner = hub.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(p) = inner
            .participants
            .iter_mut()
            .find(|p| p.launch_id == s.launch.id)
        {
            p.opted_in = true;
            p.wake = Some(control_wake.clone());
        }
    }
    if !(is_owner || host_control) {
        tracing::warn!(
            client = %s.launch.client.name,
            "party audio: non-owner guest refused SetHostOutput; resyncing authoritative state"
        );
        let mut inner = hub.inner.lock().unwrap_or_else(PoisonError::into_inner);
        queue_state_for_launch(&mut inner, &hub.voice_bus, &s.launch.id);
        return;
    }
    let desired = if cmd.flags & wire_flags::HOST_COUCH_MIRROR != 0 {
        HostOutputMode::CouchMirror
    } else {
        HostOutputMode::RemoteOnly
    };
    let _ = hub.set_host_output_mode(h, desired);
    let mut inner = hub.inner.lock().unwrap_or_else(PoisonError::into_inner);
    queue_broadcast(&mut inner, &hub.voice_bus);
}

fn recompute_active(inner: &mut HubInner) {
    let multi = inner.participants.len() >= 2;
    let mirror = inner.host_output_mode == HostOutputMode::CouchMirror;
    for p in &inner.participants {
        let active = multi || mirror || p.controls.has_non_default_mix();
        p.controls.set_active(active);
    }
}

fn build_wire_state(inner: &HubInner, caller: &Participant, bus: &PartyVoiceBus) -> WireState {
    let mut flags = 0u16;
    if caller.controls.muted() {
        flags |= wire_flags::MUTED;
    }
    if caller.controls.ducking_enabled() {
        flags |= wire_flags::DUCKING_ENABLED;
    }
    if inner.host_output_mode == HostOutputMode::CouchMirror {
        flags |= wire_flags::HOST_COUCH_MIRROR;
    }
    // Active session: DSP fast-path bypass is tracked separately via `controls.is_active()`,
    // while `PARTY_ACTIVE` tells clients the stream's party mixer controls are interactive.
    flags |= wire_flags::PARTY_ACTIVE;
    let slots = inner
        .participants
        .iter()
        .map(|part| {
            let mut sflags = 0u16;
            if part.slot_id == caller.slot_id {
                sflags |= slot_flags::IS_SELF;
            }
            if part.is_owner {
                sflags |= slot_flags::IS_OWNER;
            }
            if let Some(voice) = bus.slot(part.bus_index) {
                if voice.mic_active() {
                    sflags |= slot_flags::MIC_ACTIVE;
                }
                if voice.speaking() {
                    sflags |= slot_flags::SPEAKING;
                }
            }
            let (muted_for_me, gain_q15, pan_q15) = caller
                .controls
                .slot(part.bus_index)
                .filter(|ctrl| ctrl.slot_id() == part.slot_id)
                .map_or((false, UNITY_GAIN_Q15, 0), |ctrl| {
                    (ctrl.muted_for_me(), ctrl.gain_q15(), ctrl.pan_q15())
                });
            if muted_for_me && part.slot_id != caller.slot_id {
                sflags |= slot_flags::MUTED;
            }
            SlotSummary {
                slot_id: part.slot_id,
                flags: sflags,
                gain_q15,
                pan_q15,
            }
        })
        .collect();
    WireState {
        flags,
        revision: inner.revision as u32,
        game_gain_q15: caller.controls.game_gain_q15(),
        voice_gain_q15: caller.controls.voice_gain_q15(),
        duck_depth_q15: caller.controls.duck_depth_q15(),
        target_pan_q15: 0,
        target_slot_id: caller.slot_id,
        slots,
    }
}

fn queue_broadcast(inner: &mut HubInner, bus: &PartyVoiceBus) {
    let encoded: Vec<(usize, Vec<u8>)> = inner
        .participants
        .iter()
        .enumerate()
        .filter(|(_, p)| p.opted_in)
        .filter_map(|(i, p)| {
            let wire = build_wire_state(inner, p, bus);
            wire.encode().map(|bytes| (i, bytes))
        })
        .collect();
    for (i, bytes) in encoded {
        let p = &mut inner.participants[i];
        if p.outgoing.len() >= 8 {
            p.outgoing.pop_front();
        }
        p.outgoing.push_back(bytes);
        if let Some(wake) = &p.wake {
            let _ = wake.send(&[1]);
        }
    }
}

fn queue_state_for_launch(inner: &mut HubInner, bus: &PartyVoiceBus, launch_id: &str) {
    let Some(idx) = inner
        .participants
        .iter()
        .position(|p| p.launch_id == launch_id)
    else {
        return;
    };
    if !inner.participants[idx].opted_in {
        return;
    }
    let Some(bytes) = build_wire_state(inner, &inner.participants[idx], bus).encode() else {
        return;
    };
    let p = &mut inner.participants[idx];
    if p.outgoing.len() >= 8 {
        p.outgoing.pop_front();
    }
    p.outgoing.push_back(bytes);
    if let Some(wake) = &p.wake {
        let _ = wake.send(&[1]);
    }
}

fn ducking_level_to_q15(level: DuckingLevel) -> (u16, bool) {
    match level {
        DuckingLevel::Subtle => (DUCK_SUBTLE_Q15, true),
        DuckingLevel::Clear => (DUCK_CLEAR_Q15, true),
        DuckingLevel::Off | DuckingLevel::Unknown => (DUCK_OFF_Q15, false),
    }
}

fn q15_to_ducking_level(enabled: bool, depth_q15: u16) -> DuckingLevel {
    if !enabled || depth_q15 >= DUCK_OFF_Q15 {
        DuckingLevel::Off
    } else if depth_q15 <= 12_000 {
        DuckingLevel::Clear
    } else {
        DuckingLevel::Subtle
    }
}

fn build_api_state(
    h: &Shared,
    inner: &HubInner,
    caller: &Participant,
    bus: &PartyVoiceBus,
    client: &Client,
) -> ApiState {
    let can_toggle_host = caller.is_owner || client.allows_host_control();
    let endpoint_name = inner
        .mirror
        .as_ref()
        .map(|m| m.endpoint_name().to_owned())
        .or_else(|| {
            #[cfg(any(test, feature = "test-support"))]
            if h.reconnect_fixture.is_some() {
                return Some("Speakers (Test Fixture)".to_owned());
            }
            audio_party_route::physical_speaker_available(&h.directory).map(|ep| ep.name)
        });
    let (configurable, reason, message) = if !can_toggle_host {
        (
            false,
            Some(api_reason::NOT_SESSION_OWNER.to_owned()),
            Some(MIRROR_OWNER_ONLY_MSG.to_owned()),
        )
    } else if let Some(fault) = &inner.mirror_fault {
        (
            endpoint_name.is_some(),
            Some(api_reason::ENDPOINT_UNAVAILABLE.to_owned()),
            Some(fault.clone()),
        )
    } else if endpoint_name.is_none() {
        (
            false,
            Some(api_reason::ENDPOINT_UNAVAILABLE.to_owned()),
            Some(MIRROR_UNAVAILABLE_MSG.to_owned()),
        )
    } else {
        (true, None, None)
    };
    let slots = inner
        .participants
        .iter()
        .map(|part| {
            let is_self = part.slot_id == caller.slot_id;
            let (mic_active, speaking) = bus
                .slot(part.bus_index)
                .map_or((false, false), |s| (s.mic_active(), s.speaking()));
            let (muted_for_me, gain_q15, pan_q15) = caller
                .controls
                .slot(part.bus_index)
                .filter(|c| c.slot_id() == part.slot_id)
                .map_or((false, UNITY_GAIN_Q15, 0), |c| {
                    (c.muted_for_me(), c.gain_q15(), c.pan_q15())
                });
            SlotMix {
                slot_id: part.slot_id,
                device_name: part.device_name.clone(),
                is_owner: part.is_owner,
                is_self,
                mic_active,
                speaking,
                muted_for_me: !is_self && muted_for_me,
                volume_pct: gain_q15_to_pct(gain_q15),
                pan: pan_q15_to_pct(pan_q15),
            }
        })
        .collect();
    ApiState {
        revision: inner.revision,
        active: true,
        reason: None,
        caller_slot_id: caller.slot_id,
        caller_is_owner: caller.is_owner,
        host_output: HostOutputState {
            mode: inner.host_output_mode,
            configurable,
            endpoint_name,
            reason,
            message,
        },
        own_mix: OwnMix {
            game_volume_pct: gain_q15_to_pct(caller.controls.game_gain_q15()),
            voice_volume_pct: gain_q15_to_pct(caller.controls.voice_gain_q15()),
            ducking: q15_to_ducking_level(
                caller.controls.ducking_enabled(),
                caller.controls.duck_depth_q15(),
            ),
            muted: caller.controls.muted(),
        },
        slots,
    }
}
