//! WebRTC ICE disconnect grace, fast ICE restart state machine, client trickle ICE candidate
//! intake, dual-stack IPv4+IPv6 candidate pairing, and optional RFC 5389 STUN `srflx` discovery.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};
use str0m::Candidate;

/// Total disconnect grace period before ending a WebRTC session. Gives browsers enough headroom
/// for Wi-Fi roaming, tab resume, and a fast ICE restart.
pub const DISCONNECT_GRACE: Duration = Duration::from_secs(12);
/// Wait after an ICE disconnect before asking the signalling layer for an ICE restart offer.
pub const ICE_RESTART_DELAY: Duration = Duration::from_secs(2);
/// Minimum spacing between successive ICE restart triggers within one outage.
pub const ICE_RESTART_COOLDOWN: Duration = Duration::from_secs(4);
/// Maximum ICE restart attempts allowed within a single disconnect grace window.
pub const MAX_ICE_RESTARTS: u32 = 2;
/// Bounded timeout for optional STUN server-reflexive discovery.
pub const STUN_TIMEOUT: Duration = Duration::from_millis(600);

const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_SUCCESS: u16 = 0x0101;
const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
const ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// Action decided by [`IceRestartState::poll`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IceAction {
    None,
    /// Path stayed down past [`ICE_RESTART_DELAY`]: trigger a fast ICE restart.
    TriggerRestart,
    /// Path did not recover within [`DISCONNECT_GRACE`]: close the session.
    GraceExpired,
}

/// Tracks one session's ICE outage grace window and fast ICE restart retries.
#[derive(Clone, Debug, Default)]
pub struct IceRestartState {
    disconnected_since: Option<Instant>,
    restarts: u32,
    last_restart: Option<Instant>,
}

impl IceRestartState {
    pub fn disconnected_since(&self) -> Option<Instant> {
        self.disconnected_since
    }

    pub fn is_disconnected(&self) -> bool {
        self.disconnected_since.is_some()
    }

    pub fn restart_count(&self) -> u32 {
        self.restarts
    }

    /// Record that ICE entered a disconnected/checking state after previously being connected.
    /// Returns `true` when this transitions from connected to disconnected.
    pub fn on_disconnected(&mut self, now: Instant) -> bool {
        if self.disconnected_since.is_some() {
            return false;
        }
        self.disconnected_since = Some(now);
        self.restarts = 0;
        self.last_restart = None;
        true
    }

    /// Record that ICE re-established connectivity. Returns `true` if recovering from an outage.
    pub fn on_reconnected(&mut self) -> bool {
        let was = self.disconnected_since.take().is_some();
        self.restarts = 0;
        self.last_restart = None;
        was
    }

    /// Next instant when [`Self::poll`] needs to run while disconnected.
    pub fn next_deadline(&self) -> Option<Instant> {
        let since = self.disconnected_since?;
        let grace = since + DISCONNECT_GRACE;
        if self.restarts >= MAX_ICE_RESTARTS {
            return Some(grace);
        }
        let restart_at = match self.last_restart {
            None => since + ICE_RESTART_DELAY,
            Some(last) => last + ICE_RESTART_COOLDOWN,
        };
        Some(grace.min(restart_at))
    }

    /// Evaluate the outage timers at `now`.
    pub fn poll(&mut self, now: Instant) -> IceAction {
        let Some(since) = self.disconnected_since else {
            return IceAction::None;
        };
        if now >= since + DISCONNECT_GRACE {
            return IceAction::GraceExpired;
        }
        if self.restarts < MAX_ICE_RESTARTS {
            let restart_at = match self.last_restart {
                None => since + ICE_RESTART_DELAY,
                Some(last) => last + ICE_RESTART_COOLDOWN,
            };
            if now >= restart_at {
                self.restarts += 1;
                self.last_restart = Some(now);
                return IceAction::TriggerRestart;
            }
        }
        IceAction::None
    }
}

/// Outcome of parsing a client trickle ICE candidate message.
#[derive(Debug)]
pub enum TrickleCandidate {
    Candidate(Candidate),
    EndOfCandidates,
    Invalid(String),
}

/// Parse a client trickle ICE candidate line (accepting `candidate:...`, `a=candidate:...`, or
/// bare candidate payloads, and treating empty/end-of-candidates cleanly).
pub fn parse_trickle_candidate(raw: &str) -> TrickleCandidate {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("end-of-candidates")
        || trimmed.eq_ignore_ascii_case("a=end-of-candidates")
    {
        return TrickleCandidate::EndOfCandidates;
    }
    let stripped = trimmed.strip_prefix("a=").unwrap_or(trimmed);
    let normalized = if stripped.starts_with("candidate:") {
        stripped.to_owned()
    } else {
        format!("candidate:{stripped}")
    };
    match Candidate::from_sdp_string(&normalized) {
        Ok(candidate) => {
            if candidate.addr().ip().is_unspecified() || candidate.addr().port() == 0 {
                TrickleCandidate::Invalid("unspecified address or zero port".into())
            } else {
                TrickleCandidate::Candidate(candidate)
            }
        }
        Err(error) => TrickleCandidate::Invalid(error.to_string()),
    }
}

/// Build local host candidates for `bound`, optional same-family reachable/forwarded addresses
/// (e.g. a router's forwarded address matching `bound`'s IP family), and an optional STUN
/// server-reflexive address (`srflx`). Cross-family addresses are always filtered out so a
/// single-family UDP socket never advertises an unreachable address family.
pub fn collect_local_candidates(
    bound: SocketAddr,
    extra_ips: &[IpAddr],
    srflx: Option<SocketAddr>,
) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    if let Ok(primary) = Candidate::host(bound, "udp") {
        seen.push(bound);
        out.push(primary);
    }
    let allow_loopback = bound.ip().is_loopback();
    for ip in extra_ips {
        let ip = ip.to_canonical();
        if ip.is_ipv4() != bound.is_ipv4()
            || ip.is_unspecified()
            || ip.is_multicast()
            || (ip.is_loopback() && !allow_loopback)
        {
            continue;
        }
        let addr = SocketAddr::new(ip, bound.port());
        if seen.contains(&addr) {
            continue;
        }
        if let Ok(candidate) = Candidate::host(addr, "udp") {
            seen.push(addr);
            out.push(candidate);
        }
    }
    if let Some(mapped) = srflx {
        let mapped = SocketAddr::new(mapped.ip().to_canonical(), mapped.port());
        if mapped != bound
            && mapped.is_ipv4() == bound.is_ipv4()
            && !mapped.ip().is_unspecified()
            && !mapped.ip().is_multicast()
            && let Ok(candidate) = Candidate::server_reflexive(mapped, bound, "udp")
        {
            out.push(candidate);
        }
    }
    out
}

/// Build a 20-byte RFC 5389 STUN Binding Request with transaction ID `tx_id`.
pub fn build_stun_binding_request(tx_id: [u8; 12]) -> [u8; 20] {
    let mut buf = [0u8; 20];
    buf[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    buf[2..4].copy_from_slice(&0u16.to_be_bytes());
    buf[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    buf[8..20].copy_from_slice(&tx_id);
    buf
}

/// Parse an RFC 5389 STUN Binding Success Response and extract `XOR-MAPPED-ADDRESS` (preferred)
/// or `MAPPED-ADDRESS`.
pub fn parse_stun_binding_response(packet: &[u8], expected_tx_id: [u8; 12]) -> Option<SocketAddr> {
    if packet.len() < 20 {
        return None;
    }
    let msg_type = u16::from_be_bytes([packet[0], packet[1]]);
    let msg_len = usize::from(u16::from_be_bytes([packet[2], packet[3]]));
    let cookie = u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]);
    if msg_type != STUN_BINDING_SUCCESS
        || cookie != STUN_MAGIC_COOKIE
        || packet[8..20] != expected_tx_id
        || 20 + msg_len > packet.len()
    {
        return None;
    }
    let mut offset = 20;
    let end = 20 + msg_len;
    let mut fallback = None;
    while offset + 4 <= end {
        let attr_type = u16::from_be_bytes([packet[offset], packet[offset + 1]]);
        let attr_len = usize::from(u16::from_be_bytes([packet[offset + 2], packet[offset + 3]]));
        offset += 4;
        if offset + attr_len > end {
            break;
        }
        let val = &packet[offset..offset + attr_len];
        match attr_type {
            ATTR_XOR_MAPPED_ADDRESS => {
                if let Some(addr) = decode_stun_addr(val, true, expected_tx_id) {
                    return Some(addr);
                }
            }
            ATTR_MAPPED_ADDRESS if fallback.is_none() => {
                fallback = decode_stun_addr(val, false, expected_tx_id);
            }
            _ => {}
        }
        offset += (attr_len + 3) & !3;
    }
    fallback
}

fn decode_stun_addr(val: &[u8], xor: bool, tx_id: [u8; 12]) -> Option<SocketAddr> {
    if val.len() < 4 {
        return None;
    }
    let family = val[1];
    let raw_port = u16::from_be_bytes([val[2], val[3]]);
    let port = if xor {
        raw_port ^ (STUN_MAGIC_COOKIE >> 16) as u16
    } else {
        raw_port
    };
    match family {
        0x01 if val.len() >= 8 => {
            let mut octets = [val[4], val[5], val[6], val[7]];
            if xor {
                let cookie = STUN_MAGIC_COOKIE.to_be_bytes();
                for i in 0..4 {
                    octets[i] ^= cookie[i];
                }
            }
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(octets)), port))
        }
        0x02 if val.len() >= 20 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&val[4..20]);
            if xor {
                let cookie = STUN_MAGIC_COOKIE.to_be_bytes();
                for i in 0..4 {
                    octets[i] ^= cookie[i];
                }
                for i in 0..12 {
                    octets[4 + i] ^= tx_id[i];
                }
            }
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port))
        }
        _ => None,
    }
}

/// Optional bounded STUN `srflx` discovery over an already-bound media UDP socket. Always
/// restores the socket's read timeout and returns `None` on timeout or error without failing
/// session setup.
pub fn discover_srflx(
    socket: &UdpSocket,
    stun_server: SocketAddr,
    timeout: Duration,
) -> Option<SocketAddr> {
    let previous_timeout = socket.read_timeout().ok().flatten();
    let mut tx_id = [0u8; 12];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut tx_id);
    let request = build_stun_binding_request(tx_id);
    let _ = socket.set_read_timeout(Some(timeout));
    let result = (|| {
        socket.send_to(&request, stun_server).ok()?;
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 512];
        while Instant::now() < deadline {
            let (len, from) = socket.recv_from(&mut buf).ok()?;
            if from != stun_server {
                continue;
            }
            if let Some(mapped) = parse_stun_binding_response(&buf[..len], tx_id) {
                return Some(mapped);
            }
        }
        None
    })();
    let _ = socket.set_read_timeout(previous_timeout);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ice_restart_triggers_within_12s_grace_and_resets_on_reconnect() {
        let start = Instant::now();
        let mut state = IceRestartState::default();
        assert!(state.on_disconnected(start));
        assert!(!state.on_disconnected(start + Duration::from_secs(1)));

        assert_eq!(state.poll(start + Duration::from_secs(1)), IceAction::None);
        assert_eq!(
            state.poll(start + ICE_RESTART_DELAY),
            IceAction::TriggerRestart
        );
        assert_eq!(state.restart_count(), 1);
        // Cooldown holds back a second restart until 4 s later.
        assert_eq!(
            state.poll(start + ICE_RESTART_DELAY + Duration::from_secs(2)),
            IceAction::None
        );
        assert_eq!(
            state.poll(start + ICE_RESTART_DELAY + ICE_RESTART_COOLDOWN),
            IceAction::TriggerRestart
        );
        assert_eq!(state.restart_count(), 2);
        // No third restart; still alive until 12 s grace expires.
        assert_eq!(state.poll(start + Duration::from_secs(11)), IceAction::None);
        assert_eq!(
            state.poll(start + DISCONNECT_GRACE),
            IceAction::GraceExpired
        );

        assert!(state.on_reconnected());
        assert!(!state.is_disconnected());
        assert_eq!(state.restart_count(), 0);
    }

    #[test]
    fn trickle_candidate_parses_prefixes_end_marker_and_rejects_malformed() {
        let c1 =
            parse_trickle_candidate("candidate:1 1 udp 2113929471 192.168.1.40 50000 typ host");
        assert!(
            matches!(c1, TrickleCandidate::Candidate(c) if c.addr() == "192.168.1.40:50000".parse().unwrap())
        );

        let c2 =
            parse_trickle_candidate("a=candidate:2 1 udp 2113929471 2001:db8::5 51000 typ host");
        assert!(
            matches!(c2, TrickleCandidate::Candidate(c) if c.addr() == "[2001:db8::5]:51000".parse().unwrap())
        );

        assert!(matches!(
            parse_trickle_candidate(""),
            TrickleCandidate::EndOfCandidates
        ));
        assert!(matches!(
            parse_trickle_candidate("a=end-of-candidates"),
            TrickleCandidate::EndOfCandidates
        ));
        assert!(matches!(
            parse_trickle_candidate("not a candidate"),
            TrickleCandidate::Invalid(_)
        ));
    }

    #[test]
    fn collect_local_candidates_filters_wrong_family_and_keeps_same_family_and_srflx() {
        let bound: SocketAddr = "192.168.1.10:8001".parse().unwrap();
        let wrong_family_v6: IpAddr = "2001:db8::10".parse().unwrap();
        let forwarded_v4: IpAddr = "203.0.113.42".parse().unwrap();
        let srflx: SocketAddr = "198.51.100.7:41234".parse().unwrap();
        let candidates = collect_local_candidates(
            bound,
            &[
                wrong_family_v6,
                forwarded_v4,
                bound.ip(),
                IpAddr::V4(Ipv4Addr::LOCALHOST),
            ],
            Some(srflx),
        );
        assert_eq!(candidates.len(), 3);
        assert_eq!(candidates[0].addr(), bound);
        assert_eq!(candidates[1].addr(), SocketAddr::new(forwarded_v4, 8001));
        assert_eq!(candidates[2].addr(), srflx);
    }

    #[test]
    fn stun_xor_mapped_address_round_trips_ipv4_and_ipv6_over_loopback() {
        let tx_id = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let req = build_stun_binding_request(tx_id);
        assert_eq!(&req[4..8], &STUN_MAGIC_COOKIE.to_be_bytes());

        // IPv6 XOR-MAPPED-ADDRESS parsing check.
        let v6_target = Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 0x42);
        let v6_port: u16 = 54321;
        let mut resp6 = Vec::new();
        resp6.extend_from_slice(&STUN_BINDING_SUCCESS.to_be_bytes());
        resp6.extend_from_slice(&24u16.to_be_bytes());
        resp6.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
        resp6.extend_from_slice(&tx_id);
        resp6.extend_from_slice(&ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
        resp6.extend_from_slice(&20u16.to_be_bytes());
        resp6.push(0);
        resp6.push(0x02);
        resp6.extend_from_slice(&(v6_port ^ (STUN_MAGIC_COOKIE >> 16) as u16).to_be_bytes());
        let mut octets = v6_target.octets();
        let cookie = STUN_MAGIC_COOKIE.to_be_bytes();
        for i in 0..4 {
            octets[i] ^= cookie[i];
        }
        for i in 0..12 {
            octets[4 + i] ^= tx_id[i];
        }
        resp6.extend_from_slice(&octets);
        assert_eq!(
            parse_stun_binding_response(&resp6, tx_id),
            Some(SocketAddr::new(IpAddr::V6(v6_target), v6_port))
        );

        // Live loopback UDP STUN server test (127.0.0.1 only, zero firewall prompts).
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let server_addr = server.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 64];
            let (len, peer) = server.recv_from(&mut buf).unwrap();
            assert_eq!(len, 20);
            let mapped = Ipv4Addr::new(203, 0, 113, 9);
            let mapped_port: u16 = 45678;
            let mut resp = Vec::new();
            resp.extend_from_slice(&STUN_BINDING_SUCCESS.to_be_bytes());
            resp.extend_from_slice(&12u16.to_be_bytes());
            resp.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
            resp.extend_from_slice(&buf[8..20]);
            resp.extend_from_slice(&ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
            resp.extend_from_slice(&8u16.to_be_bytes());
            resp.push(0);
            resp.push(0x01);
            resp.extend_from_slice(&(mapped_port ^ (STUN_MAGIC_COOKIE >> 16) as u16).to_be_bytes());
            let mut ip = mapped.octets();
            let cookie = STUN_MAGIC_COOKIE.to_be_bytes();
            for i in 0..4 {
                ip[i] ^= cookie[i];
            }
            resp.extend_from_slice(&ip);
            server.send_to(&resp, peer).unwrap();
        });

        let client = UdpSocket::bind("127.0.0.1:0").unwrap();
        let found = discover_srflx(&client, server_addr, Duration::from_secs(1));
        handle.join().unwrap();
        assert_eq!(found, Some("203.0.113.9:45678".parse().unwrap()));
    }
}
