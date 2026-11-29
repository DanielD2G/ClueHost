//! Multi-talker microphone voice tap feeding `PartyHub`'s lock-free `PartyVoiceBus`.
//!
//! `mic.rs` keeps its existing single-speaker virtual microphone handover for Windows in-game
//! VoIP, while this tap decodes every authenticated party participant's microphone stream into
//! its own lock-free `PartyVoiceSlot` ring so couch party chat supports simultaneous multi-talker
//! mixing without ever taking a lock on any stream's audio thread.

use crate::state::{Session, Shared};
use butterpollo_session::mic::{Arrival, Sequencer};
use butterpollo_win_io::audio::OpusDecoder;
use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

const IDLE_VOICE: Duration = Duration::from_millis(600);

struct Talker {
    bus_index: usize,
    slot_id: u32,
    sequencer: Sequencer,
    decoder: Option<OpusDecoder>,
    last_packet: Instant,
}

/// Per-receiver tap state owned exclusively by the microphone receiver thread (no locks).
#[derive(Default)]
pub(super) struct PartyTap {
    talkers: HashMap<String, Talker>,
    pcm: Vec<f32>,
}

impl PartyTap {
    /// Decodes `opus` for `session` and pushes mono 48 kHz PCM into its lock-free `PartyVoiceSlot`.
    /// Runs before `mic.rs`'s single-speaker handover refusal so concurrent talkers are mixed in
    /// couch party audio.
    pub(super) fn on_packet(
        &mut self,
        h: &Shared,
        directory: &Path,
        native: bool,
        session: &Session,
        sequence: u16,
        opus: &[u8],
    ) {
        if !native || opus.is_empty() {
            return;
        }
        // Fast path: reuse cached `(bus_index, slot_id)` verified lock-free against `PartyVoiceBus`
        // so normal 20 ms voice packets never take `PartyHub::inner`'s mutex.
        let (bus_index, slot_id) = match self.talkers.get(&session.launch.id) {
            Some(existing)
                if h.party_audio
                    .voice_bus()
                    .slot(existing.bus_index)
                    .is_some_and(|slot| slot.occupied() && slot.slot_id() == existing.slot_id) =>
            {
                (existing.bus_index, existing.slot_id)
            }
            _ => {
                let Some(resolved) = h.party_audio.slot_for_launch(&session.launch.id) else {
                    return;
                };
                resolved
            }
        };
        let talker = self
            .talkers
            .entry(session.launch.id.clone())
            .or_insert_with(|| Talker {
                bus_index,
                slot_id,
                sequencer: Sequencer::default(),
                decoder: None,
                last_packet: Instant::now(),
            });
        talker.bus_index = bus_index;
        talker.slot_id = slot_id;
        talker.last_packet = Instant::now();
        let arrival = talker.sequencer.arrive(sequence);
        if arrival == Arrival::Late {
            return;
        }
        if talker.decoder.is_none() {
            match OpusDecoder::new(directory) {
                Ok(decoder) => talker.decoder = Some(decoder),
                Err(_) => return,
            }
        }
        let Some(decoder) = talker.decoder.as_mut() else {
            return;
        };
        self.pcm.clear();
        if matches!(arrival, Arrival::Restart) {
            decoder.reset();
        }
        if let Arrival::AfterLoss { missing } = arrival {
            for _ in 1..missing.min(4) {
                let _ = decoder.decode(None, false, &mut self.pcm);
            }
            if decoder.decode(Some(opus), true, &mut self.pcm).is_err() {
                let _ = decoder.decode(None, false, &mut self.pcm);
            }
        }
        if decoder.decode(Some(opus), false, &mut self.pcm).is_err() {
            let _ = decoder.decode(None, false, &mut self.pcm);
        }
        if !self.pcm.is_empty() {
            h.party_audio.push_voice_pcm(bus_index, slot_id, &self.pcm);
        }
    }

    /// Marks silent talkers idle and evicts ended sessions.
    pub(super) fn sweep(&mut self, h: &Shared) {
        let now = Instant::now();
        let bus = h.party_audio.voice_bus();
        self.talkers.retain(|launch_id, talker| {
            let still_live = bus
                .slot(talker.bus_index)
                .is_some_and(|slot| slot.occupied() && slot.slot_id() == talker.slot_id)
                || h.party_audio.slot_for_launch(launch_id)
                    == Some((talker.bus_index, talker.slot_id));
            if !still_live {
                return false;
            }
            if now.saturating_duration_since(talker.last_packet) >= IDLE_VOICE {
                h.party_audio
                    .mark_voice_idle(talker.bus_index, talker.slot_id);
            }
            true
        });
        h.party_audio.flush_vad_broadcast();
    }
}
