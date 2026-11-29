//! Cross-platform unit tests for macOS VideoToolbox framing, zero-reorder queueing,
//! dual-path Metal/direct-plane presenter transitions, ProMotion `presentAtTime` math,
//! and `CADisplayLink` phase-lock timing (#116).

use crate::mac_display::{DisplayLatch, DisplayTiming, DisplayTracker};
use crate::stream::macos_metal_present::{
    PathSwitcher, PathTransition, PresentConditions, PresentPath, PromotionPacer,
    direct_plane_wanted, select_path,
};
use crate::stream::macos_vt::{
    VtCodec, VtPixelFormat, ZeroReorderQueue, annex_b_to_length_prefixed, extract_av1c_config,
    extract_h264_parameter_sets, extract_hevc_parameter_sets, select_pixel_format, split_annex_b,
    vt_direct_wanted,
};
use crate::stream::phase::Phase;

#[test]
fn annex_b_to_avcc_extracts_h264_parameter_sets_and_frames_vcl_slices() {
    // 4-byte start code SPS (0x67), 3-byte start code PPS (0x68), 4-byte start code IDR (0x65).
    let bitstream = [
        0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x2A, // SPS
        0x00, 0x00, 0x01, 0x68, 0xEE, 0x3C, 0x80, // PPS
        0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x21, 0xA0, // IDR slice
    ];
    assert_eq!(split_annex_b(&bitstream).len(), 3);
    let sets = extract_h264_parameter_sets(&bitstream);
    assert!(sets.is_complete());
    assert_eq!(sets.sps, vec![vec![0x67, 0x64, 0x00, 0x2A]]);
    assert_eq!(sets.pps, vec![vec![0x68, 0xEE, 0x3C, 0x80]]);

    let avcc = annex_b_to_length_prefixed(VtCodec::H264, &bitstream, true).unwrap();
    assert_eq!(
        avcc,
        vec![0x00, 0x00, 0x00, 0x05, 0x65, 0x88, 0x84, 0x21, 0xA0],
        "SPS/PPS stripped and IDR prefixed with 4-byte big-endian length"
    );
}

#[test]
fn annex_b_to_hvcc_extracts_hevc_parameter_sets_and_strips_aud() {
    // HEVC NAL header byte 0 = (nal_type << 1): VPS=32 (0x40), SPS=33 (0x42), PPS=34 (0x44),
    // AUD=35 (0x46), IDR_W_RADL=19 (0x26).
    let bitstream = [
        0x00, 0x00, 0x00, 0x01, 0x46, 0x01, 0x50, // AUD
        0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x0C, 0x01, // VPS
        0x00, 0x00, 0x00, 0x01, 0x42, 0x01, 0x01, 0x01, 0x60, // SPS
        0x00, 0x00, 0x01, 0x44, 0x01, 0xC1, 0x72, // PPS
        0x00, 0x00, 0x00, 0x01, 0x26, 0x01, 0xAF, 0x01, 0x02, 0x03, // IDR slice
    ];
    let sets = extract_hevc_parameter_sets(&bitstream);
    assert!(sets.is_complete());
    assert_eq!(sets.vps.len(), 1);
    assert_eq!(sets.sps.len(), 1);
    assert_eq!(sets.pps.len(), 1);

    let hvcc = annex_b_to_length_prefixed(VtCodec::Hevc, &bitstream, true).unwrap();
    assert_eq!(
        hvcc,
        vec![0x00, 0x00, 0x00, 0x06, 0x26, 0x01, 0xAF, 0x01, 0x02, 0x03]
    );
    assert!(annex_b_to_length_prefixed(VtCodec::Av1, &bitstream, true).is_err());
}

#[test]
fn av1_obu_extracts_sequence_header_into_av1c_record() {
    // Temporal Delimiter OBU (type 2, size 0): header=0x12, size=0x00
    // Sequence Header OBU (type 1, has_size=1): header=0x0A, size=0x05, payload=[0x28, 0x0D, 0x00, 0x00, 0x00]
    // (seq_profile=1 [4:4:4 High], reduced_still=1, level=0x0D -> 5.1)
    let obu_stream = [0x12, 0x00, 0x0A, 0x05, 0x28, 0x0D, 0x00, 0x00, 0x00];
    let av1c = extract_av1c_config(&obu_stream).expect("valid Sequence Header OBU");
    assert_eq!(av1c.seq_profile, 1);
    assert!(av1c.high_bitdepth);
    assert!(!av1c.chroma_subsampling_x && !av1c.chroma_subsampling_y);
    assert_eq!(av1c.bytes[0], 0x81, "ISO BMFF av1C marker=1, version=1");
    assert_eq!(
        &av1c.bytes[4..],
        &obu_stream[2..],
        "configOBUs holds raw Sequence Header OBU"
    );
    // Corrupt forbidden bit must fail cleanly.
    assert!(extract_av1c_config(&[0x8A, 0x04, 0, 0, 0, 0]).is_none());
}

#[test]
fn zero_reorder_queue_bounds_depth_at_one_and_drops_stale_or_out_of_order_frames() {
    let mut queue = ZeroReorderQueue::default();
    assert!(queue.is_empty());
    assert!(!queue.push(10_000, "f1"));
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.dropped(), 0);
    // Newer frame evicts unconsumed stale frame immediately.
    assert!(queue.push(20_000, "f2"));
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.dropped(), 1);
    // Out-of-order older PTS is discarded without replacing f2.
    assert!(queue.push(15_000, "stale"));
    assert_eq!(queue.dropped(), 2);
    assert_eq!(queue.take(), Some((20_000, "f2")));
    assert!(queue.is_empty());
}

#[test]
fn pixel_format_selection_covers_420_and_444_eight_and_ten_bit() {
    assert_eq!(
        select_pixel_format(false, false, false),
        VtPixelFormat::Nv12Video
    );
    assert_eq!(
        select_pixel_format(false, false, true),
        VtPixelFormat::Nv12Full
    );
    assert_eq!(
        select_pixel_format(true, false, false),
        VtPixelFormat::P010Video
    );
    assert_eq!(
        select_pixel_format(true, false, true),
        VtPixelFormat::P010Full
    );
    assert_eq!(
        select_pixel_format(false, true, false),
        VtPixelFormat::Yuv444_8Video
    );
    assert_eq!(
        select_pixel_format(false, true, true),
        VtPixelFormat::Yuv444_8Full
    );
    assert_eq!(
        select_pixel_format(true, true, false),
        VtPixelFormat::Yuv444_10Video
    );
    assert_eq!(
        select_pixel_format(true, true, true),
        VtPixelFormat::Yuv444_10Full
    );
    assert_eq!(
        VtPixelFormat::Yuv444_10Video.fourcc(),
        u32::from_be_bytes(*b"x444")
    );
    assert!(VtPixelFormat::Yuv444_10Full.is_ten_bit() && VtPixelFormat::Yuv444_10Full.is_yuv444());
    assert!(vt_direct_wanted(None) && vt_direct_wanted(Some("1")) && !vt_direct_wanted(Some("0")));
    assert!(direct_plane_wanted(None) && !direct_plane_wanted(Some(" 0 ")));
}

#[test]
fn dual_path_switcher_handles_all_metal_triggers_atomically_within_one_frame() {
    let clean = PresentConditions {
        direct_plane_available: true,
        ..PresentConditions::default()
    };
    assert_eq!(select_path(clean), PresentPath::DirectPlane);

    let mut switcher = PathSwitcher::default();
    assert_eq!(switcher.step(clean), PathTransition::EnterDirectPlane);
    assert_eq!(switcher.active(), PresentPath::DirectPlane);
    assert!(switcher.last_transition_frames() <= 1);
    assert_eq!(
        switcher.step(clean),
        PathTransition::Unchanged(PresentPath::DirectPlane)
    );

    // Each interactive/post-processing trigger forces an atomic 1-frame exit to MetalZeroCopy.
    let triggers = [
        PresentConditions {
            control_center_open: true,
            ..clean
        },
        PresentConditions {
            stats_hud_visible: true,
            ..clean
        },
        PresentConditions {
            metalfx_active: true,
            ..clean
        },
        PresentConditions {
            frame_warp_active: true,
            ..clean
        },
        PresentConditions {
            shader_active: true,
            ..clean
        },
        PresentConditions {
            non_vt_frame: true,
            ..clean
        },
        PresentConditions {
            direct_plane_failed: true,
            ..clean
        },
    ];
    for trigger in triggers {
        assert_eq!(select_path(trigger), PresentPath::MetalZeroCopy);
        assert_eq!(switcher.step(trigger), PathTransition::ExitDirectPlane);
        assert_eq!(switcher.active(), PresentPath::MetalZeroCopy);
        assert!(switcher.last_transition_frames() <= 1);
        assert_eq!(switcher.step(clean), PathTransition::EnterDirectPlane);
    }
}

#[test]
fn promotion_pacer_snaps_to_discrete_granularity_and_tracks_display_changes() {
    let promotion = DisplayTiming {
        maximum_frames_per_second: 120,
        minimum_refresh_interval: 1.0 / 120.0,
        maximum_refresh_interval: 1.0 / 24.0,
        display_update_granularity: 1.0 / 240.0,
    };
    let mut pacer = PromotionPacer::default();
    pacer.set_timing(Some(promotion));
    let latch = DisplayLatch {
        timestamp_secs: 100.0,
        target_timestamp_secs: 100.0 + 1.0 / 120.0,
        duration_secs: 1.0 / 120.0,
    };
    let t1 = pacer
        .target_present_time(100.002, 0.005, Some(latch), true)
        .expect("scheduled ProMotion target");
    // Snapped to a 1/240s (~4.1667 ms) quantum relative to latch target.
    let step = promotion.display_update_granularity;
    let offset = (t1 - latch.target_timestamp_secs).abs();
    let remainder = (offset / step - (offset / step).round()).abs();
    assert!(
        remainder < 1e-6,
        "t1={t1} offset={offset} remainder={remainder}"
    );
    // Unpaced immediate presentation returns None.
    assert_eq!(
        pacer.target_present_time(100.002, 0.005, Some(latch), false),
        None
    );

    // DisplayTracker detects moving from 120 Hz ProMotion to a 60 Hz external monitor.
    let mut tracker = DisplayTracker::default();
    assert!(tracker.update(Some(promotion)));
    assert!(!tracker.update(Some(promotion)));
    let fixed_60 = DisplayTiming {
        maximum_frames_per_second: 60,
        minimum_refresh_interval: 1.0 / 60.0,
        maximum_refresh_interval: 1.0 / 60.0,
        display_update_granularity: 1.0 / 60.0,
    };
    assert!(tracker.update(Some(fixed_60)));
    assert_eq!(tracker.current(), Some(fixed_60));
}

#[test]
fn cadisplaylink_latch_feeds_phase_lock_reports_for_issue_116() {
    let mut phase = Phase::default();
    let period_secs = 1.0 / 120.0;
    let mut reported = None;
    for frame in 0..80u64 {
        let now_us = 1_000_000 + frame * 8_333;
        let ready_us = now_us - 1_500;
        let now_media = 500.0 + frame as f64 * period_secs;
        let latch = DisplayLatch {
            timestamp_secs: now_media - 0.001,
            target_timestamp_secs: now_media + period_secs - 0.001,
            duration_secs: period_secs,
        };
        let timing = PromotionPacer::phase_timing(latch, now_media, now_us);
        assert!(
            timing.is_some(),
            "valid CADisplayLink latch converts to session phase timing"
        );
        if let Some(report) = phase.sample(ready_us, now_us, timing, 0) {
            reported = Some(report);
        }
    }
    let report = reported.expect("phase lock emits report from CADisplayLink latches (#116)");
    assert!(
        report.period_ns.abs_diff(8_333_333) < 20_000,
        "120 Hz period: {:?}",
        report.period_ns
    );
}
