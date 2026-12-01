//! Windows DXGI DirectFlip / Independent Flip / MPO presentation policy, waitable swapchain
//! latency control (`SetMaximumFrameLatency` honoring `NIGHTJAR_D3D11_MAX_LATENCY` +
//! `GetFrameLatencyWaitableObject`), decode-to-present wake coalescing, and Win10 Exclusive
//! Fullscreen scaled PyroWave color-metadata checks (Nightjar #120).
//!
//! `NIGHTJAR_WIN_DIRECTFLIP=0` disables waitable-latency and DirectFlip optimizations and keeps
//! SDL's default DXGI flip behavior.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Environment escape hatch (`=0` disables waitable-latency / DirectFlip optimization).
pub const WIN_DIRECTFLIP_ENV: &str = "NIGHTJAR_WIN_DIRECTFLIP";

/// Target maximum frame latency requested on waitable flip-model swapchains.
pub const TARGET_MAX_FRAME_LATENCY: u32 = 1;

/// Default wait timeout (ms) on `GetFrameLatencyWaitableObject` so an occluded window or DWM
/// stall never blocks the presenting thread indefinitely.
pub const DEFAULT_WAITABLE_TIMEOUT_MS: u32 = 100;

/// Consecutive wait timeouts before waitable waits step aside cleanly for the stream.
pub const MAX_CONSECUTIVE_TIMEOUTS: u32 = 3;

/// `DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING` (`0x0800`).
pub const FLAG_ALLOW_TEARING: u32 = 0x0800;
/// `DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT` (`0x0040`).
pub const FLAG_FRAME_LATENCY_WAITABLE_OBJECT: u32 = 0x0040;

/// Whether Windows DirectFlip / waitable-swapchain optimizations are enabled (`=0` disables).
pub fn directflip_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| directflip_wanted(std::env::var(WIN_DIRECTFLIP_ENV).ok().as_deref()))
}

/// Pure check for [`WIN_DIRECTFLIP_ENV`].
pub fn directflip_wanted(setting: Option<&str>) -> bool {
    setting.map(str::trim) != Some("0")
}

/// Computes the DXGI swapchain creation flags for flip-model presentation.
pub const fn desired_swapchain_flags(waitable: bool, allow_tearing: bool) -> u32 {
    let mut flags = 0u32;
    if waitable {
        flags |= FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
    }
    if allow_tearing {
        flags |= FLAG_ALLOW_TEARING;
    }
    flags
}

/// Expected DWM presentation promotion state for a flip-model window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlipMode {
    /// Exclusive fullscreen swapchain bypassing DWM entirely.
    ExclusiveFullscreen,
    /// Borderless fullscreen flip-discard promoted to Independent Flip (DWM bypassed, 0-copy).
    IndependentFlip,
    /// Multi-Plane Overlay (MPO) direct scanout in windowed or borderless mode.
    MpoDirectFlip,
    /// Standard DWM desktop composition (fallback when occluded, non-flip, or disabled).
    Composed,
}

/// Inputs classifying the active Windows DXGI flip promotion mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlipConditions {
    pub switch_enabled: bool,
    pub exclusive_fullscreen: bool,
    pub borderless_fullscreen: bool,
    pub flip_model: bool,
    pub mpo_supported: bool,
    pub overlay_occluded: bool,
    pub waitable_active: bool,
}

/// Classifies the expected DXGI flip promotion mode from window and adapter conditions.
pub const fn classify_flip_mode(c: FlipConditions) -> FlipMode {
    if c.exclusive_fullscreen {
        return FlipMode::ExclusiveFullscreen;
    }
    if !c.switch_enabled || !c.flip_model {
        return FlipMode::Composed;
    }
    if c.borderless_fullscreen && !c.overlay_occluded {
        FlipMode::IndependentFlip
    } else if c.mpo_supported && !c.overlay_occluded {
        FlipMode::MpoDirectFlip
    } else {
        FlipMode::Composed
    }
}

/// Whether DXGI waitable-swapchain waiting is permitted for this present.
///
/// Strictly gated to blocking V-Sync presents (`is_vsync && !no_wait && !blank_present`);
/// `Immediate`, `HostTimes`, `BeamRace`, and `NoWait` (`DXGI_PRESENT_DO_NOT_WAIT`) modes must
/// never wait on `GetFrameLatencyWaitableObject`.
pub const fn waitable_wait_allowed(is_vsync: bool, no_wait: bool, blank_present: bool) -> bool {
    is_vsync && !no_wait && !blank_present
}

/// Result of waiting on a DXGI frame-latency waitable object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    /// Swapchain has room for the next frame (`WAIT_OBJECT_0`).
    Signaled,
    /// Wait timed out (`WAIT_TIMEOUT`); caller proceeds without deadlocking.
    TimedOut,
    /// Handle was abandoned or failed (`WAIT_ABANDONED` / `WAIT_FAILED`); disables waitable waits.
    Failed,
    /// Waitable waits are disabled or unavailable; caller proceeds immediately.
    Disabled,
}

/// State machine supervising DXGI waitable-object timeouts, exact 1:1 wait-per-actual-`Present`
/// credit accounting, and clean fallback recovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitableLatencyState {
    enabled: bool,
    max_latency: u32,
    consecutive_timeouts: u32,
    total_timeouts: u64,
    total_waits: u64,
    /// True once a `Signaled` wait has acquired a credit for the upcoming `Present` and no actual
    /// `Present` has consumed it yet (prevents double-waiting after early exits or refused presents).
    waited_for_next_present: bool,
    /// Count of actual `Present`s executed without a preceding wait (e.g. while in `Immediate`,
    /// `HostTimes`, `BeamRace`, or `NoWait` modes), drained non-blockingly when blocking V-Sync resumes.
    unwaited_presents: u32,
}

impl Default for WaitableLatencyState {
    fn default() -> Self {
        Self::new(true)
    }
}

impl WaitableLatencyState {
    /// Creates a waitable-latency state tracker with an explicit maximum frame latency.
    pub const fn with_max_latency(enabled: bool, max_latency: u32) -> Self {
        Self {
            enabled,
            max_latency,
            consecutive_timeouts: 0,
            total_timeouts: 0,
            total_waits: 0,
            waited_for_next_present: false,
            unwaited_presents: 0,
        }
    }

    /// Creates a waitable-latency state tracker (`enabled` reflects switch + swapchain flag)
    /// targeting [`TARGET_MAX_FRAME_LATENCY`].
    pub const fn new(enabled: bool) -> Self {
        Self::with_max_latency(enabled, TARGET_MAX_FRAME_LATENCY)
    }

    /// Whether the presenter should wait on the waitable handle before drawing the next frame.
    pub const fn active(&self) -> bool {
        self.enabled
    }

    /// Whether a prior `Signaled` wait already holds a credit for the upcoming `Present`.
    pub const fn has_wait_credit(&self) -> bool {
        self.waited_for_next_present
    }

    /// Whether the presenter should perform a wait before this frame (requires `allowed` from
    /// [`waitable_wait_allowed`], active waitable state, and no unconsumed wait credit).
    pub const fn should_wait(&self, allowed: bool) -> bool {
        allowed && self.enabled && !self.waited_for_next_present
    }

    /// Number of prior unwaited `Present`s whose semaphore signals should be drained with a 0 ms
    /// non-blocking wait before the next blocking wait.
    pub const fn drain_count(&self) -> u32 {
        self.unwaited_presents
    }

    /// Clears the pending non-blocking drain count once drained.
    pub fn clear_drain(&mut self) {
        self.unwaited_presents = 0;
    }

    /// Configured maximum frame latency (defaults to `1`, honors `NIGHTJAR_D3D11_MAX_LATENCY`).
    pub const fn max_latency(&self) -> u32 {
        self.max_latency
    }

    /// Records the result of one wait operation; consecutive timeouts past
    /// [`MAX_CONSECUTIVE_TIMEOUTS`] or a handle error disable waitable waits cleanly until reset
    /// (for example after display/mode recovery).
    pub fn record(&mut self, outcome: WaitOutcome) -> bool {
        if !self.enabled {
            return false;
        }
        self.total_waits = self.total_waits.saturating_add(1);
        match outcome {
            WaitOutcome::Signaled => {
                self.consecutive_timeouts = 0;
                self.waited_for_next_present = true;
                true
            }
            WaitOutcome::TimedOut => {
                self.consecutive_timeouts = self.consecutive_timeouts.saturating_add(1);
                self.total_timeouts = self.total_timeouts.saturating_add(1);
                if self.consecutive_timeouts >= MAX_CONSECUTIVE_TIMEOUTS {
                    self.enabled = false;
                }
                false
            }
            WaitOutcome::Failed | WaitOutcome::Disabled => {
                self.enabled = false;
                self.waited_for_next_present = false;
                self.unwaited_presents = 0;
                false
            }
        }
    }

    /// Records that an actual `Present` succeeded (not refused, not failed, not device-lost).
    /// Consumes the pending 1:1 wait credit if we waited for this present, or records an unwaited
    /// present so re-entering blocking V-Sync drains excess DXGI semaphore signals.
    pub fn note_presented(&mut self) {
        if self.waited_for_next_present {
            self.waited_for_next_present = false;
        } else if self.enabled {
            self.unwaited_presents = self.unwaited_presents.saturating_add(1).min(1024);
        }
    }

    /// Re-arms waitable latency tracking after a swapchain recreate or display change.
    pub fn reset(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.consecutive_timeouts = 0;
        self.waited_for_next_present = false;
        self.unwaited_presents = 0;
    }

    /// Total `(waits, timeouts)` recorded.
    pub const fn stats(&self) -> (u64, u64) {
        (self.total_waits, self.total_timeouts)
    }
}

/// Coalesces multiple decode-ready notifications into a single UI-thread wakeup so a burst of
/// decoded frames never floods SDL's event queue while the presenter waits on DXGI.
#[derive(Debug, Default)]
pub struct WakeCoalescer {
    pending: AtomicBool,
}

impl WakeCoalescer {
    /// Marks a wake as needed. Returns `true` only on the `false -> true` transition, telling the
    /// decoder thread to push a single wakeup event to the UI loop.
    pub fn notify(&self) -> bool {
        !self.pending.swap(true, Ordering::AcqRel)
    }

    /// Clears the pending flag when the UI thread begins draining decoded frames.
    pub fn drain(&self) -> bool {
        self.pending.swap(false, Ordering::AcqRel)
    }

    /// Whether a wakeup is currently pending.
    pub fn is_pending(&self) -> bool {
        self.pending.load(Ordering::Acquire)
    }
}

/// Expected DXGI swapchain color space for Windows SDR/HDR presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapchainColorSpace {
    /// `DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709` (8/10-bit SDR sRGB).
    SdrG22P709,
    /// `DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709` (16-bit scRGB linear HDR).
    ScRgbLinearP709,
    /// `DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020` (10-bit HDR10 PQ).
    Hdr10PqP2020,
}

/// Verification inputs for Win10 Exclusive Fullscreen + `NIGHTJAR_DIRECT_PLANES` scaled PyroWave
/// swapchain color metadata (Nightjar #120).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EfsPyrowaveColorCheck {
    pub exclusive_fullscreen: bool,
    pub direct_planes_env: bool,
    pub one_to_one: bool,
    pub hdr_stream: bool,
    pub linear_backbuffer: bool,
}

/// Resolved presentation path and swapchain color space invariant for scaled PyroWave frames (#120).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EfsColorResolution {
    /// Whether `direct_planes` draws directly into the back buffer (`false` whenever scaled).
    pub uses_direct_planes: bool,
    /// Swapchain color space that must remain consistent regardless of `NIGHTJAR_DIRECT_PLANES`.
    pub swapchain_color_space: SwapchainColorSpace,
    /// Whether linear RGB filtering is preserved during scaling (required to prevent #120 darkening).
    pub linear_scale_preserved: bool,
}

/// Verifies that Win10 Exclusive Fullscreen scaled PyroWave frames keep identical swapchain color
/// metadata and linear filtering whether `NIGHTJAR_DIRECT_PLANES=1` or `=0` (#120).
pub const fn resolve_efs_pyrowave_color(check: EfsPyrowaveColorCheck) -> EfsColorResolution {
    // Issue #120: direct planes only run 1:1 (`draws_one_to_one`); any scaled frame falls back to
    // SDL's linear RGBA64F texture draw so scaling happens in linear RGB rather than Y'CbCr.
    let uses_direct_planes = check.direct_planes_env && check.one_to_one;
    let swapchain_color_space = if !check.hdr_stream {
        SwapchainColorSpace::SdrG22P709
    } else if check.linear_backbuffer {
        SwapchainColorSpace::ScRgbLinearP709
    } else {
        SwapchainColorSpace::Hdr10PqP2020
    };
    let linear_scale_preserved = check.one_to_one || !uses_direct_planes;
    EfsColorResolution {
        uses_direct_planes,
        swapchain_color_space,
        linear_scale_preserved,
    }
}

/// Windows DXGI waitable-swapchain handle & MPO capability probe.
#[cfg(windows)]
pub mod native {
    use sdl3_sys::everything::*;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::Graphics::Dxgi::{
        DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, IDXGIOutput2,
        IDXGISwapChain, IDXGISwapChain2,
    };
    use windows::Win32::System::Threading::WaitForSingleObject;
    use windows::core::Interface;

    use super::{
        DEFAULT_WAITABLE_TIMEOUT_MS, WaitOutcome, WaitableLatencyState, directflip_enabled,
    };

    /// Owns the `HANDLE` returned by `IDXGISwapChain2::GetFrameLatencyWaitableObject` and closes
    /// it deterministically in `Drop`.
    pub struct WaitableSwapChain {
        handle: HANDLE,
        swapchain_ptr: usize,
        pub state: WaitableLatencyState,
    }

    impl WaitableSwapChain {
        /// Queries SDL's D3D11 DXGI swapchain and, when created with
        /// `DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT`, applies `NIGHTJAR_D3D11_MAX_LATENCY`
        /// (default `1`; `0` opts out and leaves DXGI's default depth untouched) and retains its
        /// waitable object. Returns `None` cleanly on non-waitable swapchains, when
        /// `NIGHTJAR_D3D11_MAX_LATENCY=0`, or when `NIGHTJAR_WIN_DIRECTFLIP=0`.
        ///
        /// # Safety
        /// `renderer` must be the live D3D11 `SDL_Renderer` on the presenting thread.
        pub unsafe fn attach(renderer: *mut SDL_Renderer) -> Option<Self> {
            if !directflip_enabled() {
                return None;
            }
            let max_latency = crate::sdl::d3d11_max_latency_from_env();
            if max_latency == 0 {
                return None;
            }
            let raw = crate::render_device::live_renderer_pointer(
                renderer,
                SDL_PROP_RENDERER_D3D11_SWAPCHAIN_POINTER,
            );
            if raw.is_null() {
                return None;
            }
            // SAFETY: borrowed live DXGI swapchain from SDL's D3D11 renderer on this thread.
            unsafe {
                let sc1 = IDXGISwapChain::from_raw_borrowed(&raw)?;
                let sc2: IDXGISwapChain2 = sc1.cast().ok()?;
                let desc: DXGI_SWAP_CHAIN_DESC1 = sc2.GetDesc1().ok()?;
                if desc.Flags & DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32 == 0 {
                    return None;
                }
                if sc2.SetMaximumFrameLatency(max_latency).is_err() {
                    return None;
                }
                let handle = sc2.GetFrameLatencyWaitableObject();
                if handle.is_invalid() {
                    return None;
                }
                Some(Self {
                    handle,
                    swapchain_ptr: raw as usize,
                    state: WaitableLatencyState::with_max_latency(true, max_latency),
                })
            }
        }

        /// Whether this handle still belongs to `renderer`'s active swapchain.
        pub fn matches(&self, renderer: *mut SDL_Renderer) -> bool {
            let raw = crate::render_device::live_renderer_pointer(
                renderer,
                SDL_PROP_RENDERER_D3D11_SWAPCHAIN_POINTER,
            );
            !raw.is_null() && raw as usize == self.swapchain_ptr
        }

        /// Whether this handle should wait before the upcoming present (`allowed` from
        /// [`super::waitable_wait_allowed`]).
        pub fn should_wait(&self, allowed: bool) -> bool {
            !self.handle.is_invalid() && self.state.should_wait(allowed)
        }

        /// Waits up to `timeout_ms` for the swapchain's frame-latency waitable object to signal,
        /// preserving exact 1:1 wait-per-actual-`Present` semantics (returns immediately if a
        /// wait credit from an unpresented/refused frame is already held, and drains any excess
        /// semaphore tokens from prior unwaited presents non-blockingly).
        pub fn wait(&mut self, timeout_ms: u32) -> WaitOutcome {
            if !self.state.active() || self.handle.is_invalid() {
                return WaitOutcome::Disabled;
            }
            if self.state.has_wait_credit() {
                return WaitOutcome::Signaled;
            }
            let drain = self.state.drain_count();
            if drain > 0 {
                for _ in 0..drain {
                    // SAFETY: `self.handle` is a live waitable event handle owned by `self`.
                    let rc = unsafe { WaitForSingleObject(self.handle, 0) };
                    if rc != WAIT_OBJECT_0 {
                        break;
                    }
                }
                self.state.clear_drain();
            }
            // SAFETY: `self.handle` is a live waitable event handle owned by `self`.
            let rc = unsafe { WaitForSingleObject(self.handle, timeout_ms) };
            let outcome = if rc == WAIT_OBJECT_0 {
                WaitOutcome::Signaled
            } else if rc == WAIT_TIMEOUT {
                WaitOutcome::TimedOut
            } else {
                WaitOutcome::Failed
            };
            self.state.record(outcome);
            outcome
        }

        /// Waits with [`DEFAULT_WAITABLE_TIMEOUT_MS`].
        pub fn wait_default(&mut self) -> WaitOutcome {
            self.wait(DEFAULT_WAITABLE_TIMEOUT_MS)
        }

        /// Records an actual completed `Present` (neither refused nor failed nor device-lost).
        pub fn note_presented(&mut self) {
            self.state.note_presented();
        }
    }

    impl Drop for WaitableSwapChain {
        fn drop(&mut self) {
            if !self.handle.is_invalid() {
                // SAFETY: `GetFrameLatencyWaitableObject` returns a handle owned by the caller.
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
                self.handle = HANDLE::default();
            }
        }
    }

    /// Probes whether the swapchain's current DXGI output supports hardware Multi-Plane Overlays.
    ///
    /// # Safety
    /// `renderer` must be the live D3D11 `SDL_Renderer` on the presenting thread.
    pub unsafe fn probe_mpo_support(renderer: *mut SDL_Renderer) -> bool {
        let raw = crate::render_device::live_renderer_pointer(
            renderer,
            SDL_PROP_RENDERER_D3D11_SWAPCHAIN_POINTER,
        );
        if raw.is_null() {
            return false;
        }
        // SAFETY: borrowed live DXGI swapchain from SDL's D3D11 renderer on this thread.
        unsafe {
            let Some(sc) = IDXGISwapChain::from_raw_borrowed(&raw) else {
                return false;
            };
            let Ok(output) = sc.GetContainingOutput() else {
                return false;
            };
            let Ok(output2) = output.cast::<IDXGIOutput2>() else {
                return false;
            };
            output2.SupportsOverlays().as_bool()
        }
    }
}

#[cfg(test)]
mod credit_tests {
    use super::*;

    #[test]
    fn waitable_latency_enforces_strict_1_to_1_vsync_credit_gating() {
        // Gated strictly to blocking V-Sync presents.
        assert!(waitable_wait_allowed(true, false, false));
        assert!(!waitable_wait_allowed(false, false, false), "Immediate/HostTimes/BeamRace must not wait");
        assert!(!waitable_wait_allowed(true, true, false), "NoWait mode must not wait");
        assert!(!waitable_wait_allowed(true, false, true), "blank_present must not wait");

        let mut state = WaitableLatencyState::new(true);
        assert!(state.should_wait(true));
        assert!(!state.should_wait(false));

        // 1. Wait succeeds -> credit held; a second wait before Present is suppressed.
        assert!(state.record(WaitOutcome::Signaled));
        assert!(state.has_wait_credit());
        assert!(!state.should_wait(true), "refused/aborted frame must not double-wait");

        // 2. Actual Present completes -> credit consumed, next frame (or redraw) waits 1:1.
        state.note_presented();
        assert!(!state.has_wait_credit());
        assert!(state.should_wait(true));

        // 3. Timed-out wait does NOT acquire a semaphore credit (still needs to wait next frame).
        assert!(!state.record(WaitOutcome::TimedOut));
        assert!(!state.has_wait_credit());
        assert!(state.should_wait(true));

        // 4. Presents executed while in Immediate/NoWait mode accumulate drain credits.
        state.note_presented();
        state.note_presented();
        assert_eq!(state.drain_count(), 2);
        state.clear_drain();
        assert_eq!(state.drain_count(), 0);
    }
}
