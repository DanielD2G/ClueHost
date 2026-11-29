//! Cross-platform unit tests for Linux desktop performance modules and Nightjar #181:
//! - Gamescope stuck-FIFO recovery with decoder-thread queue evictions (#181)
//! - Gamescope 4K120 HDR VRR swapchain audit (#139)
//! - Wayland DMA-BUF child-subsurface eligibility, Gamescope gate, and sticky fallback
//! - DRM syncobj acquire/release timeline monotonicity
//! - KMS atomic framebuffer inode+modifier LRU cache & non-blocking/async commit flags
//! - V4L2 M2M `P010` / `P010M` 10-bit HDR DMA-BUF selection and zero-cost x86 skip

use crate::linux_video::{v4l2_m2m_line, wayland_direct_line};
use crate::media::Codec;
use crate::stream::kms_atomic_fast::{
    AtomicCommitPlan, DRM_MODE_ATOMIC_ALLOW_MODESET, DRM_MODE_ATOMIC_NONBLOCK,
    DRM_MODE_PAGE_FLIP_ASYNC, DRM_MODE_PAGE_FLIP_EVENT, FbCacheKey, FbIdCache,
    resolve_atomic_commit,
};
use crate::stream::linux_dmabuf_direct::{
    DirectRoute, DirectScanoutConditions, GamescopeAudit, GamescopeSwapchainConfig,
    SubsurfaceController, SubsurfaceTransition, audit_gamescope_swapchain, dmabuf_direct_wanted,
    select_route,
};
use crate::stream::linux_syncobj::{SyncobjCapability, TimelinePair, TimelinePoint};
use crate::stream::present::{FifoStep, FifoWatch};
use crate::stream::v4l2_m2m::{
    V4L2_PIX_FMT_AV1_FRAME, V4L2_PIX_FMT_H264, V4L2_PIX_FMT_HEVC, V4L2_PIX_FMT_NV12,
    V4L2_PIX_FMT_NV12M, V4L2_PIX_FMT_P010, V4L2_PIX_FMT_P010M, V4l2CaptureFormat, V4l2M2mDevice,
    select_m2m_device,
};

#[test]
fn issue_181_gamescope_stuck_fifo_recovers_when_decoder_evicts_while_present_blocks() {
    // Reproduces Nightjar #181 on AYN Odin 2 Portal (120 Hz, gamescope 3.17, PyroWave HDR10,
    // Lowest latency V-Sync): after source rate changes 60 -> 45 -> 30 -> 60, `SDL_RenderPresent`
    // blocks for ~27.9 ms (~3.3 refreshes). With `queue_limit = 1`, frames arriving during the
    // present block are evicted on the decoder thread (`Shared::counters.replaced`), so the
    // pacer's own `dropped` argument stays 0 on the UI thread.
    let refresh_us = 8_333u64;
    let mut watch = FifoWatch::default();
    let mut total_replaced = 500u64; // prior replacements from earlier in the stream

    // Steady 60 fps before the rate change: short waits, no replacements.
    for s in 0..2u64 {
        for n in 0..60u64 {
            let now = s * 1_000_000 + n * 16_666;
            assert_eq!(
                watch.presented_with_total_replaced(now, 800, refresh_us, 0, total_replaced),
                None
            );
        }
    }

    // After source rate transition 60 -> 45 -> 30 -> 60: shown fps drops to ~37 fps with 27.9 ms
    // present waits while the decoder thread replaces ~23 frames/sec (`pacer_replaced == 0`).
    let mut leave = None;
    for s in 2..7u64 {
        for n in 0..37u64 {
            let now = s * 1_000_000 + n * 1_000_000 / 37;
            if n < 23 {
                total_replaced += 1;
            }
            if let Some(step) =
                watch.presented_with_total_replaced(now, 27_900, refresh_us, 0, total_replaced)
            {
                leave = Some(step);
                break;
            }
        }
        if leave.is_some() {
            break;
        }
    }
    assert_eq!(
        leave,
        Some(FifoStep::Leave),
        "#181: decoder-thread replacements must trigger Gamescope FIFO -> MAILBOX recovery even when pacer dropped == 0"
    );
    watch.asked();
    assert!(watch.mailbox());

    // After switching to MAILBOX, presents return quickly and full 60 fps is shown.
    let mut left = None;
    for s in 7..9u64 {
        for n in 0..60u64 {
            let now = s * 1_000_000 + n * 16_666;
            if let Some(step) =
                watch.presented_with_total_replaced(now, 600, refresh_us, 0, total_replaced)
            {
                left = Some(step);
                break;
            }
        }
        if left.is_some() {
            break;
        }
    }
    assert_eq!(left, Some(FifoStep::Left));
    assert!(watch.mailbox() && watch.settled());
}

#[test]
fn gamescope_4k120_hdr_vrr_swapchain_audit_detects_fifo_and_deep_queues() {
    let good = GamescopeSwapchainConfig {
        width: 3840,
        height: 2160,
        refresh_hz: 120,
        image_count: 3,
        hdr10_pq: true,
        vrr_enabled: true,
        present_mode: "IMMEDIATE",
    };
    assert_eq!(audit_gamescope_swapchain(good), GamescopeAudit::Optimal);
    assert_eq!(
        audit_gamescope_swapchain(GamescopeSwapchainConfig {
            present_mode: "FIFO",
            ..good
        }),
        GamescopeAudit::VrrPinnedToFifo
    );
    assert_eq!(
        audit_gamescope_swapchain(GamescopeSwapchainConfig {
            image_count: 4,
            ..good
        }),
        GamescopeAudit::ExcessiveQueueDepth(4)
    );
}

#[test]
fn wayland_dmabuf_subsurface_is_gated_off_under_gamescope_and_falls_back_cleanly() {
    let syncobj = SyncobjCapability {
        wayland_syncobj_manager: true,
        dmabuf_export_sync_file: true,
        drm_syncobj_timeline: true,
    };
    let clean = DirectScanoutConditions {
        switch_enabled: true,
        wayland: true,
        gamescope: false,
        syncobj,
        modifier_supported: true,
        ..DirectScanoutConditions::default()
    };
    assert_eq!(select_route(clean), DirectRoute::WaylandSubsurface);
    assert_eq!(
        select_route(DirectScanoutConditions {
            gamescope: true,
            ..clean
        }),
        DirectRoute::VulkanComposited,
        "Gamescope always stays on Vulkan WSI to avoid touching its layer surface"
    );
    assert_eq!(
        select_route(DirectScanoutConditions {
            syncobj: SyncobjCapability {
                wayland_syncobj_manager: false,
                ..syncobj
            },
            ..clean
        }),
        DirectRoute::VulkanComposited
    );
    assert_eq!(
        select_route(DirectScanoutConditions {
            modifier_supported: false,
            ..clean
        }),
        DirectRoute::VulkanComposited
    );
    assert!(dmabuf_direct_wanted(None) && !dmabuf_direct_wanted(Some("0")));

    // Atomic 1-frame enter/exit on HUD and sticky fallback on modifier/protocol failure.
    let mut ctrl = SubsurfaceController::default();
    assert_eq!(ctrl.step(clean), SubsurfaceTransition::EnterSubsurface);
    assert_eq!(ctrl.active(), DirectRoute::WaylandSubsurface);
    assert_eq!(
        ctrl.step(DirectScanoutConditions {
            control_center_open: true,
            ..clean
        }),
        SubsurfaceTransition::ExitSubsurface
    );
    assert_eq!(ctrl.step(clean), SubsurfaceTransition::EnterSubsurface);
    assert_eq!(
        ctrl.latch_failure("modifier mismatch"),
        SubsurfaceTransition::ExitSubsurface
    );
    assert_eq!(ctrl.failed_reason(), Some("modifier mismatch"));
    assert_eq!(
        ctrl.step(clean),
        SubsurfaceTransition::Unchanged(DirectRoute::VulkanComposited),
        "sticky failure keeps VulkanComposited for the rest of the stream"
    );
}

#[test]
fn syncobj_timeline_points_are_monotonic_and_split_cleanly_for_wayland_wire() {
    let mut pair = TimelinePair::default();
    let p1 = pair.next_commit().unwrap();
    let p2 = pair.next_commit().unwrap();
    assert!(p2.acquire > p1.acquire && p2.release > p1.release);
    assert_eq!(pair.in_flight(), 2);
    assert!(pair.note_released(p1.release));
    assert_eq!(pair.in_flight(), 1);
    assert!(!pair.note_released(p1.release), "duplicate release ignored");
    assert!(
        !pair.note_released(TimelinePoint(999)),
        "future point rejected"
    );
    assert!(pair.note_released(p2.release));
    assert_eq!(pair.in_flight(), 0);

    let wide = TimelinePoint(0x0000_0005_ABCD_1234);
    let (hi, lo) = wide.split_u32();
    assert_eq!((hi, lo), (0x0000_0005, 0xABCD_1234));
    assert_eq!(TimelinePoint::from_u32(hi, lo), wide);
}

#[test]
fn kms_fb_cache_evicts_lru_by_inode_and_modifier_and_resolves_atomic_flags() {
    let mut cache = FbIdCache::new(2);
    let k1 = FbCacheKey {
        dmabuf_inode: 101,
        modifier: 1,
        width: 3840,
        height: 2160,
        fourcc: 0x3231_564E,
    };
    let k2 = FbCacheKey {
        dmabuf_inode: 102,
        modifier: 1,
        width: 3840,
        height: 2160,
        fourcc: 0x3231_564E,
    };
    let k3 = FbCacheKey {
        dmabuf_inode: 101,
        modifier: 2,
        width: 3840,
        height: 2160,
        fourcc: 0x3231_564E,
    };
    assert_eq!(cache.insert(k1, 10), None);
    assert_eq!(cache.insert(k2, 20), None);
    // Touch k1 so k2 becomes least-recently-used.
    assert_eq!(cache.get(k1), Some(10));
    assert_eq!(
        cache.insert(k3, 30),
        Some(20),
        "evicts k2 fb_id for drmModeRmFB"
    );
    assert_eq!(cache.get(k2), None);
    assert_eq!(cache.drain_all(), vec![10, 30]);
    assert!(cache.is_empty());

    let tearing = resolve_atomic_commit(AtomicCommitPlan {
        may_tear: true,
        async_flip_supported: true,
        allow_modeset: false,
        in_fence_fd: Some(7),
    });
    assert!(tearing.async_flip);
    assert_eq!(
        tearing.flags,
        DRM_MODE_ATOMIC_NONBLOCK | DRM_MODE_PAGE_FLIP_EVENT | DRM_MODE_PAGE_FLIP_ASYNC
    );
    assert_eq!(tearing.in_fence_fd, Some(7));

    // Modeset commit must never combine ALLOW_MODESET with PAGE_FLIP_ASYNC.
    let modeset = resolve_atomic_commit(AtomicCommitPlan {
        may_tear: true,
        async_flip_supported: true,
        allow_modeset: true,
        in_fence_fd: Some(-1),
    });
    assert!(!modeset.async_flip);
    assert_eq!(
        modeset.flags,
        DRM_MODE_ATOMIC_NONBLOCK | DRM_MODE_PAGE_FLIP_EVENT | DRM_MODE_ATOMIC_ALLOW_MODESET
    );
    assert_eq!(modeset.in_fence_fd, None);
}

#[test]
fn v4l2_m2m_selects_p010_for_hdr_and_skips_cleanly_on_x86_without_nodes() {
    // x86 host without V4L2 M2M nodes: clean None, zero overhead.
    assert_eq!(select_m2m_device(&[], Codec::Hevc, true), None);
    assert_eq!(v4l2_m2m_line(&[]), "v4l2-m2m: no hardware M2M decode nodes");

    let rockchip = V4l2M2mDevice {
        path: "/dev/video0".into(),
        driver: "rkvdec".into(),
        card: "rkvdec-hevc".into(),
        mplane: true,
        dmabuf_export: true,
        output_formats: vec![V4L2_PIX_FMT_H264, V4L2_PIX_FMT_HEVC, V4L2_PIX_FMT_AV1_FRAME],
        capture_formats: vec![V4L2_PIX_FMT_NV12M, V4L2_PIX_FMT_P010M],
    };
    let venus = V4l2M2mDevice {
        path: "/dev/video32".into(),
        driver: "qcom-venus".into(),
        card: "qcom-venus-decoder".into(),
        mplane: true,
        dmabuf_export: true,
        output_formats: vec![V4L2_PIX_FMT_H264, V4L2_PIX_FMT_HEVC],
        capture_formats: vec![V4L2_PIX_FMT_NV12, V4L2_PIX_FMT_P010],
    };
    let sel_10 = select_m2m_device(std::slice::from_ref(&rockchip), Codec::Hevc, true).unwrap();
    assert_eq!(sel_10.capture_format, V4l2CaptureFormat::P010M);
    assert!(sel_10.capture_format.is_ten_bit());

    let sel_venus_10 = select_m2m_device(std::slice::from_ref(&venus), Codec::Hevc, true).unwrap();
    assert_eq!(sel_venus_10.capture_format, V4l2CaptureFormat::P010);
    let sel_venus_8 = select_m2m_device(&[venus], Codec::H264, false).unwrap();
    assert_eq!(sel_venus_8.capture_format, V4l2CaptureFormat::Nv12);

    assert!(v4l2_m2m_line(&[rockchip]).contains("rkvdec"));
    assert!(wayland_direct_line(DirectRoute::WaylandSubsurface, None).contains("subsurface"));
    assert!(
        wayland_direct_line(DirectRoute::VulkanComposited, Some("gamescope")).contains("gamescope")
    );
}
