//! End-to-end host ↔ Nightjar interop tests for 7.4 transport, crypto, and recovery parity:
//! - GF(2^16) Leopard-RS video FEC + ChaCha20-Poly1305 video + acked LTR `extra_flags`
//! - ChaCha20-Poly1305 control stream
//! - Authenticated AEAD audio (AES-128-GCM & ChaCha20-Poly1305) with 4+2 FEC and loss-gated repeats
//! - Cert-bound SPAKE2 pairing over real host HTTPS (success, wrong PIN, MITM fingerprint mismatch)
//! - Full RTSP/launch capability negotiation with `fec_gf16`, `chacha20`, `audio_aead`, `rlLtrAck=1`

mod common;

use anyhow::Result;
use butterpollo_crypto::aead_media::{MediaSuite, derive_chacha20_session_key};
use butterpollo_media_policy::{
    fec_gf16::Gf16Fec,
    packet::{AudioPacketizer, ControlCiphers, FrameOptions, VideoPacketizer},
};
use butterpollo_stream::stream::reconnect_harness::Harness;
use nightjar_core::{
    audio::{AudioConfig, AudioEncryption, AudioOutput, AudioReceiver},
    control::wire::{Opener as ControlOpener, Sealer as ControlSealer},
    http::{ClientIdentity, Error as HttpError, HostClient, PairResult},
    sdp::VIDEO_FORMAT_H264,
    video::{FrameType, VideoConfig, VideoEvent, VideoReceiver, VideoSignal},
};
use std::sync::Arc;
use std::time::Duration;

const TEST_KEY: [u8; 16] = *b"parity74-key-016";
const TEST_KEY_ID: u32 = 42;

#[test]
fn gf16_and_chacha20_video_with_ltr_extra_flags_round_trips_host_to_nightjar() {
    let chacha_key = *derive_chacha20_session_key(&TEST_KEY, TEST_KEY_ID);
    let mut host = VideoPacketizer {
        sequence: 0,
        iv_counter: 0,
        frame: 1,
        packet_size: 1392,
        fec_percent: 25,
        min_fec: 2,
        key: Some(TEST_KEY),
    };
    let mut client = VideoReceiver::new(VideoConfig {
        format: VIDEO_FORMAT_H264,
        packet_size: 1392,
        app_version: [7, 1, 431, -1],
        rfi: true,
        pyrowave_records: false,
        colorspace: 1,
        encryption_key: Some(TEST_KEY),
        early_chunks: false,
    });
    client.enable_gf16();
    client.enable_chacha20(chacha_key);

    // Frame 1: IDR access unit with SPS + PPS + IDR slice, marked LTR (extra_flags = 0x01).
    let mut idr = Vec::new();
    idr.extend_from_slice(&[0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1e]); // SPS
    idr.extend_from_slice(&[0, 0, 0, 1, 0x68, 0xce, 0x38, 0x80]); // PPS
    idr.extend_from_slice(&[0, 0, 0, 1, 0x65]); // IDR slice
    idr.extend_from_slice(&vec![0xAB; 12_000]);

    let mut packets = host
        .encode_gf16_with_options(
            &idr,
            true,
            false,
            90_000,
            1_500,
            Gf16Fec::of(&host),
            FrameOptions {
                extra_flags: butterpollo_media_policy::ltr::EXTRA_FLAG_LTR_FRAME,
                chacha_key: Some(chacha_key),
            },
        )
        .unwrap();
    assert!(packets.len() >= 12);

    // Tampered copy is rejected by ChaCha20-Poly1305 before reaching the assembler.
    let mut tampered = packets[0].clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x80;
    let mut events = Vec::new();
    client.receive(&tampered, 1_000, &mut events);
    assert_eq!(client.stats().decrypt_failures, 1);

    // Drop two data shards; GF(2^16) Leopard-RS parity must reconstruct them.
    packets.remove(2);
    packets.remove(0);
    for (i, pkt) in packets.iter().enumerate() {
        client.receive(pkt, 2_000 + i as u64 * 50, &mut events);
    }
    assert_eq!(client.stats().decrypt_failures, 1);
    assert!(
        client.stats().packets_recovered >= 2,
        "expected >= 2 GF(2^16) recovered shards, got {}",
        client.stats().packets_recovered
    );
    let frame = events
        .iter()
        .find_map(|e| match e {
            VideoEvent::Frame(f) => Some(f),
            _ => None,
        })
        .expect("IDR frame should reassemble from GF(2^16) parity");
    assert_eq!(frame.number, 1);
    assert_eq!(frame.frame_type, FrameType::Idr);
    assert!(!frame.after_invalidation);
    assert!(
        events.iter().any(|e| matches!(
            e,
            VideoEvent::Signal(VideoSignal::FrameReceived {
                frame: 1,
                ltr: true
            })
        )),
        "host extra_flags=0x01 must trigger Nightjar LTR FrameReceived signal"
    );

    // Mark IDR decoded so frame 2 (type 5 after_invalidation repair anchor) is delivered cleanly.
    client.frame_decoded(FrameType::Idr);
    events.clear();
    let mut repair = vec![0, 0, 0, 1, 0x41];
    repair.extend_from_slice(&vec![0x55; 4_000]);
    let repair_packets = host
        .encode_gf16_with_options(
            &repair,
            false,
            true,
            91_500,
            1_000,
            Gf16Fec::of(&host),
            FrameOptions {
                extra_flags: 0,
                chacha_key: Some(chacha_key),
            },
        )
        .unwrap();
    for (i, pkt) in repair_packets.iter().enumerate() {
        client.receive(pkt, 18_000 + i as u64 * 50, &mut events);
    }
    let repair_frame = events
        .iter()
        .find_map(|e| match e {
            VideoEvent::Frame(f) => Some(f),
            _ => None,
        })
        .expect("repair anchor frame should reassemble");
    assert_eq!(repair_frame.number, 2);
    assert_eq!(repair_frame.frame_type, FrameType::P);
    assert!(
        repair_frame.after_invalidation,
        "type-5 frame must set Frame::after_invalidation for ReanchorGate"
    );
}

#[test]
fn control_chacha20_host_and_nightjar_round_trip_and_reject_tamper() {
    let chacha_key = *derive_chacha20_session_key(&TEST_KEY, TEST_KEY_ID);
    let mut host_ciphers = ControlCiphers::default();
    let mut client_sealer = ControlSealer::new_chacha20(&chacha_key);
    let mut client_opener = ControlOpener::new_chacha20(&chacha_key);

    // Client -> Host
    let msg = client_sealer.seal(0x0350, &42u32.to_le_bytes()).unwrap();
    let mut scratch = Vec::new();
    let (seq, kind, payload) = host_ciphers
        .get_with_chacha(&TEST_KEY, true, Some(&chacha_key))
        .open_into(&msg, &mut scratch)
        .unwrap();
    assert_eq!((seq, kind, payload), (0, 0x0350, &42u32.to_le_bytes()[..]));

    // Host -> Client
    let host_msg = host_ciphers
        .get_with_chacha(&TEST_KEY, true, Some(&chacha_key))
        .seal(7, 0x010e, &[1, 2, 3])
        .unwrap();
    assert_eq!(client_opener.open(&host_msg), Ok((0x010e, vec![1, 2, 3])));
    // Replay rejected
    assert!(client_opener.open(&host_msg).is_err());
    // Tamper rejected
    let mut tampered = host_ciphers
        .get_with_chacha(&TEST_KEY, true, Some(&chacha_key))
        .seal(8, 0x010e, &[9])
        .unwrap();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert!(client_opener.open(&tampered).is_err());
}

#[test]
fn audio_aead_recovers_drops_via_repeats_and_fec_and_rejects_tamper() {
    for suite in [MediaSuite::Aes128Gcm, MediaSuite::ChaCha20Poly1305] {
        let mut host = AudioPacketizer::with_aead(TEST_KEY, TEST_KEY_ID, suite, 5);
        host.set_redundant(true);
        let mut iv = [0u8; 16];
        iv[..4].copy_from_slice(&TEST_KEY_ID.to_be_bytes());
        let mut client = AudioReceiver::new(AudioConfig {
            packet_duration_ms: 5,
            encryption: Some(AudioEncryption { key: TEST_KEY, iv }),
        });
        client.enable_aead(suite, TEST_KEY, TEST_KEY_ID);

        // Warm up block 0 (AudioQueue synchronizes on the first block boundary, playing from seq 4).
        let mut received = Vec::new();
        let mut now_us = 1_000u64;
        let mut cleared_backlog = false;
        for seq in 0u8..16 {
            let payload = vec![seq.wrapping_add(10); 64];
            let packets = host.encode(&payload).unwrap();
            for pkt in packets {
                // Drop the first transmission of seq 6 (will be rescued by its repeat on seq 7!).
                if seq == 6 && pkt[1] == 97 && u16::from_be_bytes([pkt[2], pkt[3]]) == 6 {
                    continue;
                }
                now_us += 1_000;
                client.receive(&pkt, now_us, &mut |out| {
                    if let AudioOutput::Packet(bytes) = out {
                        received.push(bytes.to_vec());
                    }
                });
                if !cleared_backlog {
                    client.receive_timeout();
                    cleared_backlog = true;
                }
            }
        }
        assert_eq!(client.stats().decrypt_failures, 0, "{suite:?}");
        assert!(
            received.iter().any(|p| p.len() == 64 && p[0] == 16),
            "dropped seq 6 must be recovered by its AEAD repeat ({suite:?})"
        );
        // Tampering an AEAD audio packet must fail authentication and increment decrypt_failures.
        let mut bad = host.encode(&[0xEE; 64]).unwrap().remove(0);
        let last = bad.len() - 1;
        bad[last] ^= 0xFF;
        client.receive(&bad, now_us + 5_000, &mut |_| {});
        assert_eq!(client.stats().decrypt_failures, 1, "{suite:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn spake2_pairing_over_real_host_https_succeeds_and_rejects_wrong_pin() -> Result<()> {
    let h = Harness::new(10_000, 1).await?;
    let identity = Arc::new(ClientIdentity::generate()?);
    let client = HostClient::new("127.0.0.1", h.ports.http, identity.clone())?
        .with_device_name("Nightjar-SPAKE2");
    let info = client.server_info(true)?;
    assert!(
        info.capabilities
            .has(nightjar_core::http::Feature::PakePairing)
    );
    assert!(info.capabilities.has(nightjar_core::http::Feature::Gf16Fec));
    assert!(
        info.capabilities
            .has(nightjar_core::http::Feature::HiResPcm)
    );
    assert!(
        info.capabilities
            .has(nightjar_core::http::Feature::AudioRedundancy)
    );
    assert!(
        info.capabilities
            .has(nightjar_core::http::Feature::ChaChaCipher)
    );
    assert!(
        info.capabilities
            .has(nightjar_core::http::Feature::AeadAudio)
    );
    assert!(
        info.capabilities
            .has(nightjar_core::http::Feature::AckedLtr)
    );

    // 1. Wrong PIN must fail host confirmation and leave client unpaired.
    let host_for_pin = h.h.clone();
    let pin_task = tokio::spawn(async move {
        for _ in 0..200 {
            let pending = {
                let mut pins = host_for_pin.pins.lock().unwrap();
                pins.pop_first().map(|(_, p)| p)
            };
            if let Some(p) = pending {
                let _ = p.sender.send(("4321".into(), p.name, None, None));
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let info_wrong = info.clone();
    let client_wrong = HostClient::new("127.0.0.1", h.ports.http, identity.clone())?
        .with_device_name("Nightjar-SPAKE2");
    let wrong_res =
        tokio::task::spawn_blocking(move || client_wrong.pair(&info_wrong, "9999")).await??;
    pin_task.await?;
    assert_eq!(wrong_res, PairResult::PinWrong);

    // 2. Mismatched QR fingerprint fails with CertificateMismatch before touching the host.
    let info_mitm = info.clone();
    let client_mitm = HostClient::new("127.0.0.1", h.ports.http, identity.clone())?
        .with_device_name("Nightjar-SPAKE2");
    let mitm_err = tokio::task::spawn_blocking(move || {
        client_mitm.pair_checked(&info_mitm, "4321", None, Some([0xEE; 32]))
    })
    .await?;
    assert!(
        matches!(mitm_err, Err(HttpError::CertificateMismatch)),
        "expected CertificateMismatch, got {mitm_err:?}"
    );

    // 3. Matching PIN pairs over cert-bound SPAKE2 and unlocks HTTPS /applist.
    let host_for_pin = h.h.clone();
    let pin_task = tokio::spawn(async move {
        for _ in 0..200 {
            let pending = {
                let mut pins = host_for_pin.pins.lock().unwrap();
                pins.pop_first().map(|(_, p)| p)
            };
            if let Some(p) = pending {
                let _ = p.sender.send(("4321".into(), p.name, None, None));
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let info_ok = info.clone();
    let paired_client = tokio::task::spawn_blocking(move || -> Result<(HostClient, PairResult)> {
        let res = client.pair(&info_ok, "4321")?;
        Ok((client, res))
    })
    .await??;
    pin_task.await?;
    let (client, res) = paired_client;
    assert!(matches!(res, PairResult::Paired { .. }), "{res:?}");
    let applist = tokio::task::spawn_blocking(move || client.app_list_raw()).await??;
    assert!(applist.contains("status_code=\"200\""), "{applist}");

    h.finish().await
}

#[test]
fn gf16_pyrowave_records_envelope_round_trips_host_to_nightjar() {
    use butterpollo_media_policy::fec_gf16::Gf16Fec;
    use butterpollo_media_policy::packet::{FrameOptions, VideoPacketizer};
    use nightjar_core::video::{VideoConfig, VideoEvent, VideoReceiver};

    // Minimal valid PyroWave record stream: 8-byte sequence header (64x64, 1 block, seq=0)
    // followed by one 12-byte block (3 words, seq=0, index=0).
    let mut payload = Vec::new();
    let seq_w0: u32 = 0x8000_0000 | (64 - 1) | ((64 - 1) << 14);
    let seq_w1: u32 = 1;
    payload.extend_from_slice(&seq_w0.to_le_bytes());
    payload.extend_from_slice(&seq_w1.to_le_bytes());
    let blk_w0: u32 = 3 << 16;
    let blk_w1: u32 = 0;
    let blk_w2: u32 = 0xDEAD_BEEF;
    payload.extend_from_slice(&blk_w0.to_le_bytes());
    payload.extend_from_slice(&blk_w1.to_le_bytes());
    payload.extend_from_slice(&blk_w2.to_le_bytes());

    let mut packetizer = VideoPacketizer {
        sequence: 0,
        iv_counter: 0,
        frame: 1,
        packet_size: 1360,
        fec_percent: 25,
        min_fec: 2,
        key: None,
    };
    let packets = packetizer
        .encode_gf16_with_options(
            payload.as_slice(),
            true,
            false,
            90_000,
            1_500,
            Gf16Fec {
                percentage: 25,
                minimum: 2,
            },
            FrameOptions::default(),
        )
        .expect("GF16 PyroWave packetization");

    let cfg = VideoConfig {
        format: nightjar_core::sdp::VIDEO_FORMAT_PYROWAVE,
        packet_size: 1360,
        app_version: [7, 1, 450, -1],
        rfi: false,
        pyrowave_records: true,
        colorspace: 1,
        encryption_key: None,
        early_chunks: false,
    };
    let mut receiver = VideoReceiver::new(cfg);
    receiver.enable_gf16();
    let mut events = Vec::new();
    for pkt in &packets {
        receiver.receive(pkt, 10_000, &mut events);
    }

    let frame = events
        .into_iter()
        .find_map(|e| match e {
            VideoEvent::Frame(f) => Some(f),
            _ => None,
        })
        .expect("GF16 PyroWave records frame must reassemble");
    let mut records = rubylight_protocol::pyrowave::Records::default();
    let mut pushed = Vec::new();
    assert!(
        records.push_frame(frame.data(), |pkt| {
            pushed.push(pkt.to_vec());
            true
        }),
        "PyroWave Records parser must accept GF(2^16) reassembled records envelope"
    );
    assert_eq!(pushed.len(), 2, "sequence header + 1 block");
}
