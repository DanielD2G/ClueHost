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
    // AC3: negotiated per-channel bitrate (640 kbps for 5.1, 192 kbps for stereo).
    assert_eq!(budget_for(CODEC_AC3, 6, false), 640 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_AC3, 2, false), 192 * 1500 + 500_000);
    // E-AC3: negotiated per-channel bitrate (1024 kbps for 7.1) or 1536 kbps fallback.
    assert_eq!(budget_for(CODEC_EAC3, 8, false), 1024 * 1500 + 500_000);
    assert_eq!(budget_for(CODEC_EAC3, 12, false), 1536 * 1500 + 500_000);
}
