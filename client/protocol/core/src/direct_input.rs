//! Direct-UDP input fast path, wire format v1: continuous low-latency input on the host's
//! control UDP port, outside ENet.
//!
//! Continuous inputs (relative/absolute mouse, analog-only controller updates, non-zero
//! gyro/accel, and touchpad moves) are sealed with AES-128-GCM and multiplexed onto the
//! existing control UDP socket using [`MAGIC`]. Read as an ENet header, `0F FE` is peer id
//! `0xFFE` without flags, which every stock ENet host drops. A host offers this fast path
//! with the DESCRIBE attribute [`SDP_ATTRIBUTE`]. Discrete state transitions (button
//! presses/releases, keyboard, text, controller arrival, gyro park, neutral-stick return)
//! remain on reliable ENet.
//!
//! Every datagram is little-endian and sealed with AES-128-GCM:
//!
//! | Off | Len | Field |
//! |---|---|---|
//! | 0 | 4 | magic `0F FE 49 4E` |
//! | 4 | 1 | version `1` |
//! | 5 | 1 | flags: bit 0 ([`FLAG_ADDITIVE`]) for additive deltas (relative mouse) |
//! | 6 | 2 | reserved, 0 |
//! | 8 | 8 | session tag |
//! | 16 | 4 | seq, per session, starts at 1 and strictly increases |
//! | 20 | 16 | GCM tag; the AAD is bytes 0..20 |
//! | 36 | N | ciphertext of the `NV_INPUT_*` payload (`1..=MAX_PAYLOAD_BYTES`) |
//!
//! The GCM nonce is `0x49, 0x4E, version, flags, seq_le(4), 0, 0, 0, 0` ([`Header::nonce`]),
//! so it never repeats under one key while `seq` increases.
//!
//! Keys derive from the per-launch `rikey` with AES-128-ECB (domain-separated from ENet and
//! [`crate::roaming`]):
//!
//! - direct-input key = AES-128-ECB(rikey, [`KEY_BLOCK`])
//! - session tag = AES-128-ECB(rikey, [`TAG_BLOCK`])[0..8]

/// DESCRIBE attribute a host adds when it accepts direct-UDP input datagrams.
pub const SDP_ATTRIBUTE: &str = "a=x-rl-direct-input:1";
/// First four bytes of every direct-UDP input datagram (`0x0FFE` ENet no-flags + `"IN"`).
pub const MAGIC: [u8; 4] = [0x0F, 0xFE, 0x49, 0x4E];
/// Wire format version.
pub const VERSION: u8 = 1;
/// Size of the authenticated clear header (the AAD): magic through seq.
pub const AAD_BYTES: usize = 20;
/// Size of the AES-GCM tag.
pub const GCM_TAG_BYTES: usize = 16;
/// Fixed framing overhead before the ciphertext (`AAD_BYTES + GCM_TAG_BYTES`).
pub const HEADER_BYTES: usize = AAD_BYTES + GCM_TAG_BYTES;
/// Size of the AES-GCM nonce.
pub const NONCE_BYTES: usize = 12;
/// Size of the session tag.
pub const SESSION_TAG_BYTES: usize = 8;
/// Largest input payload carried in a direct-UDP datagram.
pub const MAX_PAYLOAD_BYTES: usize = 256;
/// Largest direct-UDP datagram on the wire.
pub const MAX_DATAGRAM_BYTES: usize = HEADER_BYTES + MAX_PAYLOAD_BYTES;
/// AES-128-ECB input that derives the direct-input key from the rikey.
pub const KEY_BLOCK: [u8; 16] = *b"RLDINPUT-KEY-v1\0";
/// AES-128-ECB input whose first [`SESSION_TAG_BYTES`] bytes under the rikey are the session tag.
pub const TAG_BLOCK: [u8; 16] = *b"RLDINPUT-TAG-v1\0";
/// Flag bit 0: payload is an additive delta (e.g. relative mouse motion) and accepts slight
/// UDP reordering within the 64-packet replay window instead of requiring strict monotonicity.
pub const FLAG_ADDITIVE: u8 = 1 << 0;
/// Known flag bits accepted by version 1.
const KNOWN_FLAGS: u8 = FLAG_ADDITIVE;

/// Why a datagram starting with [`MAGIC`] was refused before decryption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Shorter than `HEADER_BYTES + 1` or longer than [`MAX_DATAGRAM_BYTES`].
    Length,
    /// Does not start with [`MAGIC`].
    Magic,
    /// A version other than [`VERSION`].
    Version,
    /// Unknown flag bits set.
    Flags,
    /// Reserved bytes are not zero.
    Reserved,
    /// Seq 0, which no sender uses.
    Seq,
}

/// True when `datagram` starts with [`MAGIC`]. A receiver intercepts every such datagram
/// before ENet and drops it if parsing, authentication, or replay checks refuse it.
#[inline]
pub fn is_direct_input(datagram: &[u8]) -> bool {
    datagram.starts_with(&MAGIC)
}

/// Clear header of a direct-UDP input datagram, authenticated as the AAD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub flags: u8,
    pub session_tag: [u8; SESSION_TAG_BYTES],
    pub seq: u32,
}

impl Header {
    /// Bytes `0..20` of the datagram, covered by the GCM tag as AAD.
    pub fn aad(&self) -> [u8; AAD_BYTES] {
        let mut out = [0; AAD_BYTES];
        out[0..4].copy_from_slice(&MAGIC);
        out[4] = VERSION;
        out[5] = self.flags;
        out[8..16].copy_from_slice(&self.session_tag);
        out[16..20].copy_from_slice(&self.seq.to_le_bytes());
        out
    }

    /// AES-GCM nonce: `'I', 'N', version, flags, seq_le(4), 0, 0, 0, 0`.
    pub fn nonce(&self) -> [u8; NONCE_BYTES] {
        let mut out = [0; NONCE_BYTES];
        out[0] = MAGIC[2];
        out[1] = MAGIC[3];
        out[2] = VERSION;
        out[3] = self.flags;
        out[4..8].copy_from_slice(&self.seq.to_le_bytes());
        out
    }

    #[inline]
    pub fn is_additive(&self) -> bool {
        self.flags & FLAG_ADDITIVE != 0
    }
}

/// Borrowed view of a parsed direct-UDP input datagram prior to AES-GCM opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DatagramRef<'a> {
    pub header: Header,
    pub gcm_tag: [u8; GCM_TAG_BYTES],
    pub ciphertext: &'a [u8],
}

impl<'a> DatagramRef<'a> {
    /// Strictly parses `data` without copying the ciphertext.
    pub fn parse(data: &'a [u8]) -> Result<Self, DecodeError> {
        if data.len() <= HEADER_BYTES || data.len() > MAX_DATAGRAM_BYTES {
            return Err(DecodeError::Length);
        }
        if !is_direct_input(data) {
            return Err(DecodeError::Magic);
        }
        if data[4] != VERSION {
            return Err(DecodeError::Version);
        }
        let flags = data[5];
        if flags & !KNOWN_FLAGS != 0 {
            return Err(DecodeError::Flags);
        }
        if data[6] != 0 || data[7] != 0 {
            return Err(DecodeError::Reserved);
        }
        let seq = u32::from_le_bytes([data[16], data[17], data[18], data[19]]);
        if seq == 0 {
            return Err(DecodeError::Seq);
        }
        let mut session_tag = [0; SESSION_TAG_BYTES];
        session_tag.copy_from_slice(&data[8..16]);
        let mut gcm_tag = [0; GCM_TAG_BYTES];
        gcm_tag.copy_from_slice(&data[AAD_BYTES..HEADER_BYTES]);
        Ok(Self {
            header: Header {
                flags,
                session_tag,
                seq,
            },
            gcm_tag,
            ciphertext: &data[HEADER_BYTES..],
        })
    }
}

/// Writes header AAD, GCM tag, and ciphertext into `out` and returns the total wire length.
/// Returns `None` if `ciphertext` is empty, exceeds [`MAX_PAYLOAD_BYTES`], or `out` is too small.
pub fn write_datagram(
    header: &Header,
    gcm_tag: &[u8; GCM_TAG_BYTES],
    ciphertext: &[u8],
    out: &mut [u8],
) -> Option<usize> {
    if ciphertext.is_empty() || ciphertext.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    let total = HEADER_BYTES + ciphertext.len();
    if out.len() < total {
        return None;
    }
    out[..AAD_BYTES].copy_from_slice(&header.aad());
    out[AAD_BYTES..HEADER_BYTES].copy_from_slice(gcm_tag);
    out[HEADER_BYTES..total].copy_from_slice(ciphertext);
    Some(total)
}

/// Anti-replay and reordering guard for one session's direct-UDP input stream.
///
/// Uses a 64-packet sliding window for all packets (blocking duplicates and stale replays)
/// and additionally requires strictly increasing sequence numbers for superseding state
/// (`!additive`) so out-of-order UDP delivery never overwrites newer stick/gyro/cursor state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplayGuard {
    highest: u32,
    window: u64,
    last_superseding: u32,
}

impl ReplayGuard {
    /// Checks whether `seq` is fresh without mutating state. Call [`Self::accept`] only after
    /// AES-GCM authentication succeeds so forged datagrams cannot advance the window.
    pub fn check(&self, seq: u32, additive: bool) -> bool {
        if seq == 0 {
            return false;
        }
        if !additive && seq <= self.last_superseding {
            return false;
        }
        if seq > self.highest {
            return true;
        }
        let delta = self.highest - seq;
        if delta >= 64 {
            return false;
        }
        (self.window & (1u64 << delta)) == 0
    }

    /// Records an authenticated `seq`, returning `false` if it was a replay or stale.
    pub fn accept(&mut self, seq: u32, additive: bool) -> bool {
        if !self.check(seq, additive) {
            return false;
        }
        if seq > self.highest {
            let shift = seq - self.highest;
            self.window = if shift >= 64 {
                1
            } else {
                (self.window << shift) | 1
            };
            self.highest = seq;
        } else {
            let delta = self.highest - seq;
            self.window |= 1u64 << delta;
        }
        if !additive {
            self.last_superseding = seq;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_header_and_datagram() {
        let header = Header {
            flags: FLAG_ADDITIVE,
            session_tag: [1, 2, 3, 4, 5, 6, 7, 8],
            seq: 42,
        };
        let tag = [0xAA; GCM_TAG_BYTES];
        let payload = [0x11, 0x22, 0x33, 0x44];
        let mut wire = [0u8; MAX_DATAGRAM_BYTES];
        let len = write_datagram(&header, &tag, &payload, &mut wire).unwrap();
        assert_eq!(len, HEADER_BYTES + payload.len());
        assert!(is_direct_input(&wire[..len]));
        assert!(!crate::roaming::is_roaming(&wire[..len]));

        let parsed = DatagramRef::parse(&wire[..len]).unwrap();
        assert_eq!(parsed.header, header);
        assert_eq!(parsed.gcm_tag, tag);
        assert_eq!(parsed.ciphertext, &payload);
        assert!(parsed.header.is_additive());
        assert_eq!(
            parsed.header.nonce(),
            [0x49, 0x4E, 1, FLAG_ADDITIVE, 42, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn rejects_invalid_headers() {
        let header = Header {
            flags: 0,
            session_tag: [9; 8],
            seq: 1,
        };
        let mut wire = [0u8; MAX_DATAGRAM_BYTES];
        let len = write_datagram(&header, &[0; 16], &[1, 2], &mut wire).unwrap();

        assert_eq!(DatagramRef::parse(&wire[..HEADER_BYTES]), Err(DecodeError::Length));
        let mut bad = wire[..len].to_vec();
        bad[4] = 2;
        assert_eq!(DatagramRef::parse(&bad), Err(DecodeError::Version));

        let mut bad = wire[..len].to_vec();
        bad[5] = 0x02;
        assert_eq!(DatagramRef::parse(&bad), Err(DecodeError::Flags));

        let mut bad = wire[..len].to_vec();
        bad[6] = 1;
        assert_eq!(DatagramRef::parse(&bad), Err(DecodeError::Reserved));

        let mut bad = wire[..len].to_vec();
        bad[16..20].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(DatagramRef::parse(&bad), Err(DecodeError::Seq));
    }

    #[test]
    fn replay_guard_handles_additive_reordering_and_strict_superseding() {
        let mut g = ReplayGuard::default();
        assert!(!g.accept(0, true));
        assert!(g.accept(10, false));
        // Stale superseding packet rejected
        assert!(!g.accept(9, false));
        // Out-of-order additive packet within window accepted once, then rejected as replay
        assert!(g.accept(9, true));
        assert!(!g.accept(9, true));
        // Duplicate of highest rejected
        assert!(!g.accept(10, true));
        // Jump ahead by 70: old packets outside 64-window rejected
        assert!(g.accept(80, true));
        assert!(!g.accept(16, true));
        assert!(g.accept(17, true));
        // Superseding at 81 advances last_superseding
        assert!(g.accept(81, false));
        assert!(!g.accept(79, false));
    }
}
