use super::*;

#[test]
fn fec_rounding_audio_encryption_and_headers_fit_the_same_wire_ceiling() {
    for size in [256, 1024, 1400] {
        for fec in [0, 5, 20, 50, 100] {
            let stream = Negotiated {
                packet_size: size,
                min_fec: 2,
                encryption: 2,
                audio_channels: 8,
                audio_quality: true,
                ..Default::default()
            };
            let budget = WireBudget::of(&stream);
            let period = Duration::from_secs_f64(1. / 120.);
            let rate = budget.encoder_kbps(30_000_000, 100_000, fec, period);
            assert!(budget.video_bps(rate, fec, period) + budget.audio_bps <= 30_000_000);
        }
    }
}

#[test]
fn wire_budget_accounts_for_passthrough_audio_codecs() {
    use rubylight_protocol::audio_ext::{CODEC_AC3, CODEC_EAC3, CODEC_OPUS, CODEC_PCM};
    let budget_for = |audio_codec, audio_channels, audio_quality| {
        WireBudget::of(&Negotiated {
            audio_codec,
            audio_channels,
            audio_quality,
            ..Default::default()
        })
        .audio_bps
    };
    // Opus: channels * (256 or 96) kbps * 1500 + 500_000.
    assert_eq!(budget_for(0, 6, false), 6 * 96 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_OPUS, 8, true), 8 * 256 * 1500 + 500_000);
    // PCM: 48 kHz * 16-bit * channels = 768 kbps/ch.
    assert_eq!(budget_for(CODEC_PCM, 2, false), 2 * 768 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_PCM, 12, false), 12 * 768 * 1500 + 500_000);
    // AC3: negotiated per-channel + quality bitrate (640/384 kbps for 5.1, 192/128 kbps for stereo).
    assert_eq!(budget_for(CODEC_AC3, 6, true), 640 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_AC3, 6, false), 384 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_AC3, 2, true), 192 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_AC3, 2, false), 128 * 1500 + 500_000);
    // E-AC3: chunked HQ/std (768/384 for 5.1, 1024/512 for 7.1) and unchunked x-ss-audio (384/192 for 5.1).
    assert_eq!(budget_for(CODEC_EAC3, 6, true), 768 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_EAC3, 6, false), 384 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_EAC3, 8, true), 1024 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_EAC3, 8, false), 512 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_EAC3, 12, false), 1536 * 1500 + 500_000);

    let unchunked_hq = WireBudget::of(&Negotiated {
        audio_codec: CODEC_EAC3,
        audio_channels: 6,
        audio_quality: true,
        audio_unchunked: true,
        ..Default::default()
    })
    .audio_bps;
    assert_eq!(unchunked_hq, 384 * 1500 + 500_000);
    let unchunked_std = WireBudget::of(&Negotiated {
        audio_codec: CODEC_EAC3,
        audio_channels: 6,
        audio_quality: false,
        audio_unchunked: true,
        ..Default::default()
    })
    .audio_bps;
    assert_eq!(unchunked_std, 192 * 1500 + 500_000);
}

#[test]
fn wire_budget_encoder_kbps_crosses_the_four_block_fec_off_cliff() {
    let stream = Negotiated {
        codec: 1,
        packet_size: 1392,
        min_fec: 2,
        fps: 60,
        rate_millihz: 60_000,
        bitrate_kbps: 700_000,
        ..Default::default()
    };
    let budget = WireBudget::of(&stream);
    let period = Duration::from_secs_f64(1. / 60.);
    // Just above the 4x255-shard threshold (~670 Mbps at 60 fps / 1392 B), conventional_fec
    // drops parity to 0, so wire demand dips below a slightly lower bitrate that still pays 20% FEC.
    let above_cliff = 680_000u32;
    let below_cliff = 640_000u32;
    let wire_above = budget.video_bps(above_cliff, 20, period);
    let wire_below = budget.video_bps(below_cliff, 20, period);
    assert!(
        wire_above < wire_below,
        "expected cliff dip: above={wire_above} below={wire_below}"
    );
    // With total allowance right between wire_above and wire_below, encoder_kbps must find
    // the higher bitrate above the cliff rather than getting trapped below it.
    let total = wire_above + budget.audio_bps + 500_000;
    let chosen = budget.encoder_kbps(total, 700_000, 20, period);
    assert!(
        chosen >= above_cliff,
        "expected chosen >= {above_cliff}, got {chosen}"
    );
    assert!(budget.video_bps(chosen, 20, period) + budget.audio_bps <= total);
}
