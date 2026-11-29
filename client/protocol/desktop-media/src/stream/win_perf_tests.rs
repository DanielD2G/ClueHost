//! Cross-platform unit tests for Windows desktop performance modules:
//! - DirectFlip / Independent Flip / MPO state transitions & swapchain flags
//! - Waitable-handle timeout recovery & decode-to-present wake coalescing
//! - Nightjar #112 sticky D3D12 -> D3D11VA copy fallback latch & `GetDeviceRemovedReason` logging
//! - Windows ARM64 Qualcomm Adreno fallback policy
//! - Nightjar #120 Win10 Exclusive Fullscreen + `NIGHTJAR_DIRECT_PLANES=1` vs `=0` scaled PyroWave
//!   swapchain color-metadata verification

use crate::stream::win_d3d12_decode::{
    AdapterProfile, D3d12FallbackLatch, DecodeBackend, FenceHandoffTracker,
    HRESULT_DXGI_ERROR_DEVICE_HUNG, HRESULT_DXGI_ERROR_DEVICE_REMOVED, SurfaceState, VENDOR_AMD,
    VENDOR_INTEL, VENDOR_QUALCOMM_PCI, d3d12_decode_wanted, select_initial_backend,
};
use crate::stream::win_directflip::{
    EfsPyrowaveColorCheck, FLAG_ALLOW_TEARING, FLAG_FRAME_LATENCY_WAITABLE_OBJECT, FlipConditions,
    FlipMode, MAX_CONSECUTIVE_TIMEOUTS, SwapchainColorSpace, TARGET_MAX_FRAME_LATENCY, WaitOutcome,
    WaitableLatencyState, WakeCoalescer, classify_flip_mode, desired_swapchain_flags,
    directflip_wanted, resolve_efs_pyrowave_color,
};

#[test]
fn directflip_and_mpo_state_transitions_and_swapchain_flags() {
    assert!(
        directflip_wanted(None) && directflip_wanted(Some("1")) && !directflip_wanted(Some("0"))
    );
    assert_eq!(
        desired_swapchain_flags(true, true),
        FLAG_FRAME_LATENCY_WAITABLE_OBJECT | FLAG_ALLOW_TEARING
    );
    assert_eq!(
        desired_swapchain_flags(true, false),
        FLAG_FRAME_LATENCY_WAITABLE_OBJECT
    );

    let base = FlipConditions {
        switch_enabled: true,
        flip_model: true,
        borderless_fullscreen: true,
        mpo_supported: true,
        waitable_active: true,
        ..FlipConditions::default()
    };
    assert_eq!(classify_flip_mode(base), FlipMode::IndependentFlip);
    assert_eq!(
        classify_flip_mode(FlipConditions {
            borderless_fullscreen: false,
            ..base
        }),
        FlipMode::MpoDirectFlip
    );
    assert_eq!(
        classify_flip_mode(FlipConditions {
            overlay_occluded: true,
            ..base
        }),
        FlipMode::Composed
    );
    assert_eq!(
        classify_flip_mode(FlipConditions {
            exclusive_fullscreen: true,
            ..base
        }),
        FlipMode::ExclusiveFullscreen
    );
    assert_eq!(
        classify_flip_mode(FlipConditions {
            switch_enabled: false,
            ..base
        }),
        FlipMode::Composed
    );
}

#[test]
fn waitable_handle_recovers_from_transient_timeouts_and_disables_after_persistent_stall() {
    let mut state = WaitableLatencyState::new(true);
    assert!(state.active());
    assert_eq!(state.max_latency(), TARGET_MAX_FRAME_LATENCY);
    assert_eq!(TARGET_MAX_FRAME_LATENCY, 1);

    // Transient timeouts recover on next signal without disabling waitable waits.
    assert!(!state.record(WaitOutcome::TimedOut));
    assert!(state.active());
    assert!(state.record(WaitOutcome::Signaled));
    assert!(state.active());

    // Consecutive timeouts past MAX_CONSECUTIVE_TIMEOUTS disable cleanly without deadlocking.
    for _ in 0..MAX_CONSECUTIVE_TIMEOUTS {
        state.record(WaitOutcome::TimedOut);
    }
    assert!(!state.active());
    // Display/swapchain reset re-arms cleanly.
    state.reset(true);
    assert!(state.active());
    assert!(!state.record(WaitOutcome::Failed));
    assert!(!state.active());

    // Explicit latency honors NIGHTJAR_D3D11_MAX_LATENCY (default 1, custom 1..=16, 0 opts out).
    let custom = WaitableLatencyState::with_max_latency(true, 3);
    assert!(custom.active());
    assert_eq!(custom.max_latency(), 3);
    assert_eq!(crate::sdl::parse_d3d11_max_latency(Some("0")), 0);
    assert_eq!(crate::sdl::parse_d3d11_max_latency(Some("3")), 3);
    #[cfg(windows)]
    {
        assert_eq!(
            crate::stream::direct::win_perf_mode_label(false, true),
            "d3d11-copy + directflip-waitable"
        );
        assert_eq!(
            crate::stream::direct::win_perf_mode_label(false, false),
            "d3d11-copy + default-dxgi"
        );
    }
}

#[test]
fn wake_coalescer_collapses_decode_bursts_into_one_ui_wakeup() {
    let coalescer = WakeCoalescer::default();
    assert!(!coalescer.is_pending());
    assert!(coalescer.notify(), "first decoded frame triggers one wake");
    assert!(!coalescer.notify(), "burst frame while pending coalesces");
    assert!(!coalescer.notify());
    assert!(coalescer.is_pending());
    assert!(coalescer.drain(), "UI thread drains pending state");
    assert!(!coalescer.drain());
    assert!(
        coalescer.notify(),
        "next frame after drain triggers a fresh wake"
    );
}

#[test]
fn issue_112_d3d12_fallback_latch_is_sticky_and_logs_exact_device_removed_reason() {
    assert!(d3d12_decode_wanted(None) && !d3d12_decode_wanted(Some("0")));
    let intel = AdapterProfile {
        vendor_id: VENDOR_INTEL,
        description: "Intel(R) UHD Graphics 770".into(),
        arch: "x86_64",
        d3d12_runtime_available: true,
        d3d12_video_supported: true,
    };
    let mut latch = D3d12FallbackLatch::new(true, &intel);
    assert_eq!(latch.backend(), DecodeBackend::D3d12Video);
    assert!(latch.using_d3d12());

    let log = latch
        .latch_fallback(
            "shared fence wait failed",
            HRESULT_DXGI_ERROR_DEVICE_REMOVED,
        )
        .expect("first fallback emits diagnostic line");
    assert!(log.contains("DXGI_ERROR_DEVICE_REMOVED"));
    assert!(log.contains("0x887A0005"));
    assert_eq!(latch.backend(), DecodeBackend::D3d11Copy);
    assert!(!latch.using_d3d12());
    assert_eq!(
        latch.latched_reason(),
        Some((
            "shared fence wait failed",
            HRESULT_DXGI_ERROR_DEVICE_REMOVED
        ))
    );
    // Sticky: subsequent failures do not oscillate or spam duplicate fallback logs.
    assert_eq!(
        latch.latch_fallback("another error", HRESULT_DXGI_ERROR_DEVICE_HUNG),
        None
    );
    assert_eq!(latch.backend(), DecodeBackend::D3d11Copy);

    // Fence handoff requires VideoDecodeWrite -> CommonReadable before signaling.
    let mut handoff = FenceHandoffTracker::default();
    assert!(
        handoff
            .signal_decode(SurfaceState::VideoDecodeWrite)
            .is_err()
    );
    let f1 = handoff.signal_decode(SurfaceState::CommonReadable).unwrap();
    let f2 = handoff.signal_decode(SurfaceState::CommonReadable).unwrap();
    assert_eq!(handoff.in_flight(), 2);
    assert!(handoff.wait_render(f1).is_ok());
    assert!(handoff.complete_render(f1));
    assert_eq!(handoff.in_flight(), 1);
    assert!(handoff.wait_render(f2).is_ok());
    assert!(handoff.complete_render(f2));
    assert_eq!(handoff.in_flight(), 0);
}

#[test]
fn windows_arm64_adreno_selects_safe_d3d11_copy_while_x86_amd_enables_d3d12_video() {
    let adreno = AdapterProfile {
        vendor_id: VENDOR_QUALCOMM_PCI,
        description: "Qualcomm(R) Adreno(TM) X1-85 GPU".into(),
        arch: "aarch64",
        d3d12_runtime_available: true,
        d3d12_video_supported: true,
    };
    assert!(adreno.is_windows_arm64_adreno());
    let (backend, why) = select_initial_backend(true, &adreno);
    assert_eq!(backend, DecodeBackend::D3d11Copy);
    assert!(why.contains("ARM64") && why.contains("Adreno"));

    let amd = AdapterProfile {
        vendor_id: VENDOR_AMD,
        description: "AMD Radeon RX 9070 XT".into(),
        arch: "x86_64",
        d3d12_runtime_available: true,
        d3d12_video_supported: true,
    };
    assert!(!amd.is_windows_arm64_adreno());
    assert_eq!(
        select_initial_backend(true, &amd).0,
        DecodeBackend::D3d12Video
    );
    assert_eq!(
        select_initial_backend(false, &amd).0,
        DecodeBackend::D3d11Copy
    );
}

#[test]
fn issue_120_win10_efs_scaled_pyrowave_preserves_swapchain_color_metadata_with_direct_planes_on_or_off()
 {
    // Win10 EFS, scaled PyroWave (1440p -> 4500x3000): NIGHTJAR_DIRECT_PLANES=1 and =0 must
    // yield identical non-direct linear texture scaling and identical swapchain color metadata.
    for (hdr, linear, expected_cs) in [
        (false, false, SwapchainColorSpace::SdrG22P709),
        (true, true, SwapchainColorSpace::ScRgbLinearP709),
        (true, false, SwapchainColorSpace::Hdr10PqP2020),
    ] {
        let on = resolve_efs_pyrowave_color(EfsPyrowaveColorCheck {
            exclusive_fullscreen: true,
            direct_planes_env: true,
            one_to_one: false,
            hdr_stream: hdr,
            linear_backbuffer: linear,
        });
        let off = resolve_efs_pyrowave_color(EfsPyrowaveColorCheck {
            exclusive_fullscreen: true,
            direct_planes_env: false,
            one_to_one: false,
            hdr_stream: hdr,
            linear_backbuffer: linear,
        });
        assert_eq!(
            on, off,
            "NIGHTJAR_DIRECT_PLANES=1 vs =0 must match on scaled EFS PyroWave (#120)"
        );
        assert!(
            !on.uses_direct_planes,
            "scaled PyroWave never runs direct planes"
        );
        assert!(on.linear_scale_preserved);
        assert_eq!(on.swapchain_color_space, expected_cs);
    }

    // 1:1 EFS PyroWave uses direct planes when enabled and keeps the exact same swapchain color space.
    let one_to_one = resolve_efs_pyrowave_color(EfsPyrowaveColorCheck {
        exclusive_fullscreen: true,
        direct_planes_env: true,
        one_to_one: true,
        hdr_stream: true,
        linear_backbuffer: true,
    });
    assert!(one_to_one.uses_direct_planes);
    assert_eq!(
        one_to_one.swapchain_color_space,
        SwapchainColorSpace::ScRgbLinearP709
    );
}
