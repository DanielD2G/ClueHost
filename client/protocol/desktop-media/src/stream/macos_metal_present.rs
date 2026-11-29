//! macOS dual-path zero-copy video presenter (`AVSampleBufferDisplayLayer` direct display plane
//! vs `CVMetalTextureCache` -> `CAMetalLayer` single-pass render with optional async MetalFX),
//! ProMotion `presentAtTime` scheduling, and `CADisplayLink` latch timing for phase lock (#116).

use std::sync::OnceLock;

use crate::mac_display::{DisplayLatch, DisplayTiming};

/// Environment switch to disable the `AVSampleBufferDisplayLayer` direct display plane (`=0`).
pub const DIRECT_PLANE_ENV: &str = "NIGHTJAR_MACOS_DIRECT_PLANE";

/// Whether the direct `AVSampleBufferDisplayLayer` plane is permitted (`=0` disables it).
pub fn direct_plane_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| direct_plane_wanted(std::env::var(DIRECT_PLANE_ENV).ok().as_deref()))
}

/// Pure check for [`DIRECT_PLANE_ENV`].
pub fn direct_plane_wanted(setting: Option<&str>) -> bool {
    setting.map(str::trim) != Some("0")
}

/// Active macOS presentation path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentPath {
    /// Clean video-only path: `CVPixelBuffer` enqueued onto `AVSampleBufferDisplayLayer` so the
    /// WindowServer promotes the decoded IOSurface to a hardware display plane.
    DirectPlane,
    /// Interactive / post-processed path: `CVMetalTextureCache` zero-copy bind into a single-pass
    /// `CAMetalLayer` command buffer (with optional async `MTLFXSpatialScaler` encode).
    MetalZeroCopy,
}

/// Per-frame conditions governing the atomic `DirectPlane` <-> `MetalZeroCopy` switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PresentConditions {
    /// `direct_plane_enabled()` and layer creation succeeded.
    pub direct_plane_available: bool,
    /// Control Center or modal sheet is open over the stream.
    pub control_center_open: bool,
    /// Performance stats HUD or toast is visible.
    pub stats_hud_visible: bool,
    /// MetalFX spatial upscaling is active for this frame.
    pub metalfx_active: bool,
    /// Frame Warp is active for this frame.
    pub frame_warp_active: bool,
    /// Custom post-processing shader (FSR/CAS/etc.) is active.
    pub shader_active: bool,
    /// Stream picture is software-decoded or packed/non-VideoToolbox.
    pub non_vt_frame: bool,
    /// Direct plane previously returned a rendering error for this stream.
    pub direct_plane_failed: bool,
}

/// Selects the presentation path for the next frame. Any interactive overlay, MetalFX, Frame Warp,
/// custom shader, non-VideoToolbox frame, or prior plane failure atomically routes to
/// `MetalZeroCopy`.
pub const fn select_path(c: PresentConditions) -> PresentPath {
    if c.direct_plane_available
        && !c.direct_plane_failed
        && !c.control_center_open
        && !c.stats_hud_visible
        && !c.metalfx_active
        && !c.frame_warp_active
        && !c.shader_active
        && !c.non_vt_frame
    {
        PresentPath::DirectPlane
    } else {
        PresentPath::MetalZeroCopy
    }
}

/// Action required on a path transition so the switch completes in `<= 1` frame with no black
/// flicker or stale layer frame left on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathTransition {
    /// Same path as the previous frame; no layer visibility change needed.
    Unchanged(PresentPath),
    /// Entering `DirectPlane`: unhide the `AVSampleBufferDisplayLayer` atomically on the same
    /// frame the first sample buffer is enqueued.
    EnterDirectPlane,
    /// Leaving `DirectPlane` to `MetalZeroCopy`: flush and hide `AVSampleBufferDisplayLayer`
    /// atomically before presenting the `CAMetalLayer` drawable for this frame.
    ExitDirectPlane,
}

/// Tracks the active macOS presentation path and guarantees atomic `<= 1`-frame switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathSwitcher {
    active: PresentPath,
    transitions: u64,
    last_transition_frames: u32,
}

impl Default for PathSwitcher {
    fn default() -> Self {
        Self {
            active: PresentPath::MetalZeroCopy,
            transitions: 0,
            last_transition_frames: 0,
        }
    }
}

impl PathSwitcher {
    /// Updates the active path for the current frame's `conditions` and returns the atomic action.
    pub fn step(&mut self, conditions: PresentConditions) -> PathTransition {
        let next = select_path(conditions);
        if next == self.active {
            return PathTransition::Unchanged(next);
        }
        self.active = next;
        self.transitions = self.transitions.saturating_add(1);
        // Transition takes effect immediately on the current frame (`<= 1` frame).
        self.last_transition_frames = 1;
        match next {
            PresentPath::DirectPlane => PathTransition::EnterDirectPlane,
            PresentPath::MetalZeroCopy => PathTransition::ExitDirectPlane,
        }
    }

    /// Currently active path.
    pub const fn active(&self) -> PresentPath {
        self.active
    }

    /// Total path transitions recorded during this stream.
    pub const fn transitions(&self) -> u64 {
        self.transitions
    }

    /// Frame latency of the most recent transition (always `<= 1`).
    pub const fn last_transition_frames(&self) -> u32 {
        self.last_transition_frames
    }
}

/// Schedules `CAMetalDrawable` presentation timestamps (`presentDrawable:atTime:`) for ProMotion
/// and Adaptive-Sync displays using [`DisplayTiming`] and [`DisplayLatch`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PromotionPacer {
    timing: Option<DisplayTiming>,
    last_target_secs: Option<f64>,
}

impl PromotionPacer {
    /// Updates the display timing metadata (called at stream start and on display change).
    pub fn set_timing(&mut self, timing: Option<DisplayTiming>) {
        self.timing = timing.filter(DisplayTiming::valid);
        self.last_target_secs = None;
    }

    /// Resets anchor state after a display change or stream pause.
    pub fn reset(&mut self) {
        self.last_target_secs = None;
    }

    /// Computes the `CFTimeInterval` (seconds, `CACurrentMediaTime` domain) to pass to
    /// `-[MTLCommandBuffer presentDrawable:atTime:]` for a frame with desired presentation offset
    /// `lead_secs` from `now_secs`, using the latest `CADisplayLink` `latch` when available.
    ///
    /// Returns `None` when the frame should be presented immediately (`presentDrawable:`) without
    /// a scheduled timestamp (e.g. non-VRR fixed-refresh immediate mode or invalid timing).
    pub fn target_present_time(
        &mut self,
        now_secs: f64,
        lead_secs: f64,
        latch: Option<DisplayLatch>,
        paced: bool,
    ) -> Option<f64> {
        if !paced || !now_secs.is_finite() || !lead_secs.is_finite() || lead_secs < 0.0 {
            return None;
        }
        let timing = self.timing?;
        let desired = now_secs + lead_secs;
        let anchor = latch
            .filter(DisplayLatch::valid)
            .map(|l| l.target_timestamp_secs)
            .or(self.last_target_secs);
        let mut target = timing.snap_present_time(desired, anchor);
        // Never schedule earlier than `now_secs` or strictly behind the last scheduled target.
        let floor = self
            .last_target_secs
            .map_or(now_secs, |prev| prev.max(now_secs));
        if target < floor {
            target = timing.snap_present_time(floor, Some(floor));
        }
        self.last_target_secs = Some(target);
        Some(target)
    }

    /// Converts a `CADisplayLink` latch sample into `(latch_us, period_ns)` on the session clock
    /// (`now_us`) for `stream::phase::Phase` (#116).
    pub fn phase_timing(
        latch: DisplayLatch,
        now_media_secs: f64,
        now_session_us: u64,
    ) -> Option<(i64, i64)> {
        latch.to_phase_timing(now_media_secs, now_session_us)
    }
}

/// Native macOS FFI wrappers backed by `src/stream/macos_metal_present.m`.
#[cfg(target_os = "macos")]
pub mod native {
    use std::ffi::c_void;

    use crate::mac_display::DisplayLatch;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct NjDisplayLatch {
        timestamp_secs: f64,
        target_timestamp_secs: f64,
        duration_secs: f64,
        valid: bool,
    }

    unsafe extern "C" {
        fn nj_direct_plane_new(cocoa_window: *mut c_void) -> *mut c_void;
        fn nj_direct_plane_enqueue(
            plane: *mut c_void,
            pixel_buffer: *mut c_void,
            pts_us: u64,
        ) -> bool;
        fn nj_direct_plane_set_visible(plane: *mut c_void, visible: bool, flush: bool);
        fn nj_direct_plane_free(plane: *mut c_void);

        fn nj_metal_present_new(metal_layer: *mut c_void, shared_queue: *mut c_void)
        -> *mut c_void;
        fn nj_metal_present_set_vsync(presenter: *mut c_void, display_sync: bool);
        fn nj_metal_present_frame(
            presenter: *mut c_void,
            pixel_buffer: *mut c_void,
            yuv_params: *const f32,
            target_time_secs: f64,
        ) -> bool;
        fn nj_metal_present_free(presenter: *mut c_void);

        fn nj_display_link_new(cocoa_window: *mut c_void) -> *mut c_void;
        fn nj_display_link_latest(link: *mut c_void, out: *mut NjDisplayLatch) -> bool;
        fn nj_display_link_media_time() -> f64;
        fn nj_display_link_free(link: *mut c_void);
    }

    /// Owns an `AVSampleBufferDisplayLayer` attached to SDL's `NSWindow`.
    pub struct DirectPlaneLayer {
        raw: *mut c_void,
    }

    impl DirectPlaneLayer {
        /// Attaches a hidden `AVSampleBufferDisplayLayer` to `cocoa_window`.
        ///
        /// # Safety
        /// `cocoa_window` must be SDL's live `NSWindow` on the main thread.
        pub unsafe fn new(cocoa_window: *mut c_void) -> Option<Self> {
            if cocoa_window.is_null() {
                return None;
            }
            // SAFETY: caller guarantees `cocoa_window` is a live `NSWindow` on the main thread.
            let raw = unsafe { nj_direct_plane_new(cocoa_window) };
            (!raw.is_null()).then_some(Self { raw })
        }

        /// Enqueues `pixel_buffer` (`CVPixelBufferRef`) onto the display plane.
        ///
        /// # Safety
        /// `pixel_buffer` must be a live `CVPixelBufferRef` on the main thread.
        pub unsafe fn enqueue(&mut self, pixel_buffer: *mut c_void, pts_us: u64) -> bool {
            // SAFETY: `self.raw` and `pixel_buffer` are valid live CoreFoundation/ObjC objects.
            unsafe { nj_direct_plane_enqueue(self.raw, pixel_buffer, pts_us) }
        }

        /// Atomically shows or hides the direct display plane (with optional flush on hide).
        pub fn set_visible(&mut self, visible: bool, flush: bool) {
            // SAFETY: `self.raw` is a live `NJDirectPlane` owned by `self`.
            unsafe { nj_direct_plane_set_visible(self.raw, visible, flush) };
        }
    }

    impl Drop for DirectPlaneLayer {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                // SAFETY: `self.raw` was created by `nj_direct_plane_new`.
                unsafe { nj_direct_plane_free(self.raw) };
                self.raw = std::ptr::null_mut();
            }
        }
    }

    /// Zero-copy `CVMetalTextureCache` -> `CAMetalLayer` single-pass presenter.
    pub struct MetalZeroCopyPresenter {
        raw: *mut c_void,
    }

    impl MetalZeroCopyPresenter {
        /// Creates a presenter over SDL's `CAMetalLayer` and optional shared `MTLCommandQueue`.
        ///
        /// # Safety
        /// `metal_layer` must be a live `CAMetalLayer`; `shared_queue` null or a live `MTLCommandQueue`.
        pub unsafe fn new(metal_layer: *mut c_void, shared_queue: *mut c_void) -> Option<Self> {
            if metal_layer.is_null() {
                return None;
            }
            // SAFETY: caller guarantees live Metal layer and optional command queue.
            let raw = unsafe { nj_metal_present_new(metal_layer, shared_queue) };
            (!raw.is_null()).then_some(Self { raw })
        }

        /// Updates `CAMetalLayer.displaySyncEnabled`.
        pub fn set_vsync(&mut self, display_sync: bool) {
            // SAFETY: `self.raw` is a live `NJMetalPresenter`.
            unsafe { nj_metal_present_set_vsync(self.raw, display_sync) };
        }

        /// Presents a `CVPixelBufferRef` with optional `presentDrawable:atTime:` timestamp (`<= 0.0`
        /// presents immediately).
        ///
        /// # Safety
        /// `pixel_buffer` must be a live `CVPixelBufferRef` backed by an IOSurface.
        pub unsafe fn present(
            &mut self,
            pixel_buffer: *mut c_void,
            yuv_params: &[f32; 8],
            target_time_secs: Option<f64>,
        ) -> bool {
            // SAFETY: `self.raw`, `pixel_buffer`, and `yuv_params` are valid for the call.
            unsafe {
                nj_metal_present_frame(
                    self.raw,
                    pixel_buffer,
                    yuv_params.as_ptr(),
                    target_time_secs.unwrap_or(0.0),
                )
            }
        }
    }

    impl Drop for MetalZeroCopyPresenter {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                // SAFETY: `self.raw` was created by `nj_metal_present_new`.
                unsafe { nj_metal_present_free(self.raw) };
                self.raw = std::ptr::null_mut();
            }
        }
    }

    /// `CADisplayLink` latch reader for macOS 14+ phase lock (#116).
    pub struct DisplayLinkLatch {
        raw: *mut c_void,
    }

    impl DisplayLinkLatch {
        /// Starts a `CADisplayLink` attached to `cocoa_window` (returns `None` on macOS 13).
        ///
        /// # Safety
        /// `cocoa_window` must be a live `NSWindow` on the main thread.
        pub unsafe fn new(cocoa_window: *mut c_void) -> Option<Self> {
            if cocoa_window.is_null() {
                return None;
            }
            // SAFETY: caller guarantees `cocoa_window` is a live `NSWindow` on the main thread.
            let raw = unsafe { nj_display_link_new(cocoa_window) };
            (!raw.is_null()).then_some(Self { raw })
        }

        /// Returns the latest display latch timing and current `CACurrentMediaTime()` in seconds.
        pub fn latest(&self) -> Option<(DisplayLatch, f64)> {
            let mut out = NjDisplayLatch::default();
            // SAFETY: `self.raw` is a live `NJDisplayLink` and `out` is a valid out-pointer.
            let ok = unsafe { nj_display_link_latest(self.raw, &mut out) };
            if !ok || !out.valid {
                return None;
            }
            let latch = DisplayLatch {
                timestamp_secs: out.timestamp_secs,
                target_timestamp_secs: out.target_timestamp_secs,
                duration_secs: out.duration_secs,
            };
            // SAFETY: plain `CACurrentMediaTime()` query.
            let now_media = unsafe { nj_display_link_media_time() };
            latch.valid().then_some((latch, now_media))
        }
    }

    impl Drop for DisplayLinkLatch {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                // SAFETY: `self.raw` was created by `nj_display_link_new`.
                unsafe { nj_display_link_free(self.raw) };
                self.raw = std::ptr::null_mut();
            }
        }
    }
}
