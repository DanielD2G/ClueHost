//! Direct-UDP input fast path on the host: AES-128-GCM key derivation, authentication,
//! decryption, and anti-replay state for [`rubylight_protocol::direct_input`].
//!
//! Each connected control peer registers its launch `rikey` and ENet peer address in
//! [`DirectInputTable`]. When a datagram starting with [`MAGIC`] arrives on the control UDP
//! socket, the socket resolves the sender through roaming (`peer_of`), authenticates and
//! decrypts it in-place, and hands the plaintext `NV_INPUT_*` payload straight to the
//! control loop's input handler without touching ENet.

use butterpollo_crypto::crypto::{PacketSealer, ecb_block, gcm_seal_aad};
use rubylight_protocol::direct_input::{
    DatagramRef, Header, KEY_BLOCK, MAX_DATAGRAM_BYTES, MAX_PAYLOAD_BYTES, ReplayGuard,
    SESSION_TAG_BYTES, TAG_BLOCK, write_datagram,
};
use std::net::SocketAddr;

pub use rubylight_protocol::direct_input::{FLAG_ADDITIVE, MAGIC, SDP_ATTRIBUTE, is_direct_input};

/// Keys derived from one launch's `rikey` for direct-UDP input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectInputKeys {
    /// `AES-128-ECB(rikey, KEY_BLOCK)`: AES-128-GCM key.
    pub key: [u8; 16],
    /// `AES-128-ECB(rikey, TAG_BLOCK)[0..8]`: O(1) session lookup tag.
    pub session_tag: [u8; SESSION_TAG_BYTES],
}

impl DirectInputKeys {
    pub fn derive(rikey: &[u8; 16]) -> Self {
        let mut session_tag = [0; SESSION_TAG_BYTES];
        session_tag.copy_from_slice(&ecb_block(rikey, TAG_BLOCK)[..SESSION_TAG_BYTES]);
        Self {
            key: ecb_block(rikey, KEY_BLOCK),
            session_tag,
        }
    }
}

/// Seals `plaintext` into a direct-UDP wire datagram in `out`. Returns the total wire length,
/// or `None` if `plaintext` is empty or exceeds [`MAX_PAYLOAD_BYTES`].
pub fn seal_into(
    key: &[u8; 16],
    header: Header,
    plaintext: &[u8],
    out: &mut [u8; MAX_DATAGRAM_BYTES],
) -> Option<usize> {
    if plaintext.is_empty() || plaintext.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    let mut ciphertext = [0u8; MAX_PAYLOAD_BYTES];
    let len = plaintext.len();
    ciphertext[..len].copy_from_slice(plaintext);
    let gcm_tag = gcm_seal_aad(key, &header.nonce(), &header.aad(), &mut ciphertext[..len]);
    write_datagram(&header, &gcm_tag, &ciphertext[..len], out)
}

/// Authenticated direct-UDP input table for one control socket, parameterized by peer handle `P`.
pub struct DirectInputTable<P> {
    entries: Vec<Entry<P>>,
}

impl<P> Default for DirectInputTable<P> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

struct Entry<P> {
    peer_id: P,
    peer_addr: SocketAddr,
    keys: DirectInputKeys,
    sealer: PacketSealer,
    replay: ReplayGuard,
}

impl<P: Copy + Eq> DirectInputTable<P> {
    /// Registers or replaces a peer's direct-UDP input credentials.
    pub fn insert(&mut self, peer_id: P, rikey: &[u8; 16], peer_addr: SocketAddr) {
        let keys = DirectInputKeys::derive(rikey);
        if let Some(existing) = self.entries.iter_mut().find(|e| e.peer_id == peer_id) {
            existing.peer_addr = peer_addr;
            if existing.keys != keys {
                existing.keys = keys;
                existing.sealer = PacketSealer::new(&keys.key);
                existing.replay = ReplayGuard::default();
            }
            return;
        }
        let sealer = PacketSealer::new(&keys.key);
        self.entries.push(Entry {
            peer_id,
            peer_addr,
            keys,
            sealer,
            replay: ReplayGuard::default(),
        });
    }

    /// Keeps only peers for which `keep` returns `true`.
    pub fn retain(&mut self, mut keep: impl FnMut(P) -> bool) {
        self.entries.retain(|e| keep(e.peer_id));
    }

    /// True if at least one peer is registered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Parses, authenticates, replay-checks, and decrypts `datagram` from `peer_addr` into `out`.
    /// Returns `Some((peer_id, plaintext_len))` on success, or `None` to silently drop.
    pub fn open_into(
        &mut self,
        peer_addr: SocketAddr,
        datagram: &[u8],
        out: &mut [u8; MAX_PAYLOAD_BYTES],
    ) -> Option<(P, usize)> {
        let parsed = DatagramRef::parse(datagram).ok()?;
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.keys.session_tag == parsed.header.session_tag)?;
        if entry.peer_addr != peer_addr {
            return None;
        }
        let additive = parsed.header.is_additive();
        if !entry.replay.check(parsed.header.seq, additive) {
            return None;
        }
        let len = parsed.ciphertext.len();
        out[..len].copy_from_slice(parsed.ciphertext);
        if !entry.sealer.open_aad(
            &parsed.header.nonce(),
            &parsed.header.aad(),
            &parsed.gcm_tag,
            &mut out[..len],
        ) {
            return None;
        }
        if !entry.replay.accept(parsed.header.seq, additive) {
            return None;
        }
        Some((entry.peer_id, len))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    const RIKEY: [u8; 16] = [
        0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xA9, 0xBA, 0xCB, 0xDC, 0xED, 0xFE,
        0x0F,
    ];

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
    }

    #[test]
    fn seal_open_rejects_wrong_peer_tamper_and_replay() {
        let keys = DirectInputKeys::derive(&RIKEY);
        let mut table = DirectInputTable::default();
        table.insert(7usize, &RIKEY, addr(50000));

        let payload = b"\x00\x00\x00\x07\x00\x00\x00\x07\x00\x01\xFF\xFF";
        let mut wire = [0u8; MAX_DATAGRAM_BYTES];
        let wire_len = seal_into(
            &keys.key,
            Header {
                flags: FLAG_ADDITIVE,
                session_tag: keys.session_tag,
                seq: 1,
            },
            payload,
            &mut wire,
        )
        .unwrap();

        let mut plain = [0u8; MAX_PAYLOAD_BYTES];
        // Wrong source address rejected before replay advances
        assert!(
            table
                .open_into(addr(50001), &wire[..wire_len], &mut plain)
                .is_none()
        );
        // Tampered ciphertext rejected before replay advances
        let mut tampered = wire;
        tampered[wire_len - 1] ^= 0x01;
        assert!(
            table
                .open_into(addr(50000), &tampered[..wire_len], &mut plain)
                .is_none()
        );
        // Authentic packet succeeds
        let (peer_id, len) = table
            .open_into(addr(50000), &wire[..wire_len], &mut plain)
            .unwrap();
        assert_eq!(peer_id, 7);
        assert_eq!(&plain[..len], payload);
        // Replay rejected
        assert!(
            table
                .open_into(addr(50000), &wire[..wire_len], &mut plain)
                .is_none()
        );
    }

    #[test]
    fn superseding_packets_reject_out_of_order_stale_state() {
        let keys = DirectInputKeys::derive(&RIKEY);
        let mut table = DirectInputTable::default();
        table.insert(1usize, &RIKEY, addr(50000));

        let mut wire1 = [0u8; MAX_DATAGRAM_BYTES];
        let len1 = seal_into(
            &keys.key,
            Header {
                flags: 0,
                session_tag: keys.session_tag,
                seq: 5,
            },
            b"old",
            &mut wire1,
        )
        .unwrap();
        let mut wire2 = [0u8; MAX_DATAGRAM_BYTES];
        let len2 = seal_into(
            &keys.key,
            Header {
                flags: 0,
                session_tag: keys.session_tag,
                seq: 6,
            },
            b"new",
            &mut wire2,
        )
        .unwrap();

        let mut plain = [0u8; MAX_PAYLOAD_BYTES];
        // Newer arrives first
        let (_, len) = table
            .open_into(addr(50000), &wire2[..len2], &mut plain)
            .unwrap();
        assert_eq!(&plain[..len], b"new");
        // Older superseding packet is dropped
        assert!(
            table
                .open_into(addr(50000), &wire1[..len1], &mut plain)
                .is_none()
        );
    }
}
