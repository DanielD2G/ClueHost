//! Direct Wayland DMA-BUF child-subsurface presentation (`zwp_linux_dmabuf_v1` +
//! `wp_linux_drm_syncobj_surface_v1` + `wp_viewport`) and Gamescope 4K120 HDR VRR swapchain audit
//! (#139).
//!
//! Mesa Vulkan WSI owns the single allowed `wp_linux_drm_syncobj_surface_v1` and
//! `wp_color_management_surface_v1` on SDL's main `wl_surface`. Direct DMA-BUF commits therefore
//! always target a dedicated child `wl_subsurface`, and are gated off under Gamescope where
//! Gamescope's own Vulkan WSI layer owns swapchain scanout.
//!
//! `NIGHTJAR_WAYLAND_DMABUF_DIRECT=0` disables direct subsurface scanout.

use std::sync::OnceLock;

use super::linux_syncobj::{SyncobjCapability, TimelinePair};

/// Environment escape hatch (`=0` disables direct Wayland DMA-BUF subsurface commits).
pub const WAYLAND_DMABUF_DIRECT_ENV: &str = "NIGHTJAR_WAYLAND_DMABUF_DIRECT";

/// Whether direct Wayland DMA-BUF subsurface presentation is enabled.
pub fn dmabuf_direct_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        dmabuf_direct_wanted(std::env::var(WAYLAND_DMABUF_DIRECT_ENV).ok().as_deref())
    })
}

/// Pure check for [`WAYLAND_DMABUF_DIRECT_ENV`].
pub fn dmabuf_direct_wanted(setting: Option<&str>) -> bool {
    setting.map(str::trim) != Some("0")
}

/// Active Linux Wayland video presentation route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectRoute {
    /// Zero-copy VA-API / V4L2 / Vulkan DMA-BUF committed onto a dedicated child `wl_subsurface`
    /// with explicit DRM syncobj acquire/release points.
    WaylandSubsurface,
    /// Standard SDL GPU Vulkan swapchain render path (used under Gamescope, on X11, when overlays
    /// or post-processing shaders are active, or after modifier/syncobj refusal).
    VulkanComposited,
}

/// Per-frame conditions governing Wayland direct DMA-BUF subsurface eligibility.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirectScanoutConditions {
    pub switch_enabled: bool,
    pub wayland: bool,
    /// Gamescope runs its own Vulkan WSI layer; direct child subsurfaces are always gated off.
    pub gamescope: bool,
    pub syncobj: SyncobjCapability,
    /// Compositor advertised this buffer's `(fourcc, drm_modifier)` pair via `zwp_linux_dmabuf_v1`.
    pub modifier_supported: bool,
    /// Subsurface creation or earlier commit failed cleanly (sticky off for this stream).
    pub subsurface_failed: bool,
    pub control_center_open: bool,
    pub stats_hud_visible: bool,
    pub shader_active: bool,
    pub frame_warp_active: bool,
    /// Stream HDR metadata cannot be represented by the subsurface color-management state.
    pub hdr_unmatched: bool,
}

/// Evaluates whether the current frame may bypass Vulkan composition onto the child `wl_subsurface`.
pub const fn select_route(c: DirectScanoutConditions) -> DirectRoute {
    if c.switch_enabled
        && c.wayland
        && !c.gamescope
        && c.syncobj.usable()
        && c.modifier_supported
        && !c.subsurface_failed
        && !c.control_center_open
        && !c.stats_hud_visible
        && !c.shader_active
        && !c.frame_warp_active
        && !c.hdr_unmatched
    {
        DirectRoute::WaylandSubsurface
    } else {
        DirectRoute::VulkanComposited
    }
}

/// Atomic `<= 1`-frame transition action between `WaylandSubsurface` and `VulkanComposited`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubsurfaceTransition {
    Unchanged(DirectRoute),
    EnterSubsurface,
    /// Detach the `wl_buffer` from the child subsurface (`wl_surface_attach(null)` + commit)
    /// before presenting the Vulkan swapchain frame.
    ExitSubsurface,
}

/// Tracks child-subsurface state, sticky failure latch, and explicit syncobj timeline.
#[derive(Clone, Debug)]
pub struct SubsurfaceController {
    active: DirectRoute,
    failed_reason: Option<&'static str>,
    transitions: u64,
    pub timeline: TimelinePair,
}

impl Default for SubsurfaceController {
    fn default() -> Self {
        Self {
            active: DirectRoute::VulkanComposited,
            failed_reason: None,
            transitions: 0,
            timeline: TimelinePair::default(),
        }
    }
}

impl SubsurfaceController {
    /// Steps the route selection for the current frame; once [`Self::latch_failure`] is called,
    /// stays permanently on `VulkanComposited` for the rest of the stream.
    pub fn step(&mut self, mut conditions: DirectScanoutConditions) -> SubsurfaceTransition {
        if self.failed_reason.is_some() {
            conditions.subsurface_failed = true;
        }
        let next = select_route(conditions);
        if next == self.active {
            return SubsurfaceTransition::Unchanged(next);
        }
        self.active = next;
        self.transitions = self.transitions.saturating_add(1);
        match next {
            DirectRoute::WaylandSubsurface => SubsurfaceTransition::EnterSubsurface,
            DirectRoute::VulkanComposited => SubsurfaceTransition::ExitSubsurface,
        }
    }

    /// Stickily disables direct subsurface commits (for example on modifier mismatch or missing
    /// syncobj protocol) without generating a Wayland protocol error on `wl_display`.
    pub fn latch_failure(&mut self, reason: &'static str) -> SubsurfaceTransition {
        self.failed_reason = Some(reason);
        if self.active == DirectRoute::WaylandSubsurface {
            self.active = DirectRoute::VulkanComposited;
            self.transitions = self.transitions.saturating_add(1);
            SubsurfaceTransition::ExitSubsurface
        } else {
            SubsurfaceTransition::Unchanged(DirectRoute::VulkanComposited)
        }
    }

    /// Currently active presentation route.
    pub const fn active(&self) -> DirectRoute {
        self.active
    }

    /// Sticky fallback reason, if any.
    pub const fn failed_reason(&self) -> Option<&'static str> {
        self.failed_reason
    }

    /// Total transitions recorded during this stream.
    pub const fn transitions(&self) -> u64 {
        self.transitions
    }
}

/// Gamescope 4K120 HDR VRR swapchain/present-queue parameters audited for Nightjar #139.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamescopeSwapchainConfig {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub image_count: u32,
    pub hdr10_pq: bool,
    pub vrr_enabled: bool,
    /// Vulkan present mode name ("FIFO", "MAILBOX", "IMMEDIATE").
    pub present_mode: &'static str,
}

/// Result of auditing a Gamescope swapchain configuration (#139).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamescopeAudit {
    /// Low-latency swapchain configuration: bounded image count and non-blocking present mode.
    Optimal,
    /// Swapchain has deeper queue than 3 images (`image_count > 3`), adding extra frame latency.
    ExcessiveQueueDepth(u32),
    /// VRR stream is pinned to FIFO instead of IMMEDIATE or MAILBOX under Gamescope.
    VrrPinnedToFifo,
}

/// Audits a Gamescope 4K120 HDR VRR swapchain for extra present-queue latency (#139).
pub fn audit_gamescope_swapchain(cfg: GamescopeSwapchainConfig) -> GamescopeAudit {
    if cfg.vrr_enabled && cfg.present_mode == "FIFO" {
        return GamescopeAudit::VrrPinnedToFifo;
    }
    if cfg.image_count > 3 {
        return GamescopeAudit::ExcessiveQueueDepth(cfg.image_count);
    }
    GamescopeAudit::Optimal
}
