//! Fast-path Linux KMS/DRM atomic commit helpers: DMA-BUF inode + modifier LRU framebuffer cache
//! (`drmModeAddFB2WithModifiers` / deterministic `drmModeRmFB`), non-blocking atomic commits
//! (`DRM_MODE_ATOMIC_NONBLOCK`), explicit `IN_FENCE_FD`, and `DRM_MODE_PAGE_FLIP_ASYNC` when
//! tearing is permitted.
//!
//! Kept separate from `kms_scanout.rs` so the existing scanout driver remains ungrown.

use std::collections::VecDeque;

/// `DRM_MODE_PAGE_FLIP_EVENT` (`<drm/drm_mode.h>`).
pub const DRM_MODE_PAGE_FLIP_EVENT: u32 = 0x0001;
/// `DRM_MODE_PAGE_FLIP_ASYNC` (`<drm/drm_mode.h>`).
pub const DRM_MODE_PAGE_FLIP_ASYNC: u32 = 0x0002;
/// `DRM_MODE_ATOMIC_NONBLOCK` (`<drm/drm_mode.h>`).
pub const DRM_MODE_ATOMIC_NONBLOCK: u32 = 0x0200;
/// `DRM_MODE_ATOMIC_ALLOW_MODESET` (`<drm/drm_mode.h>`).
pub const DRM_MODE_ATOMIC_ALLOW_MODESET: u32 = 0x0400;

/// Default maximum cached DRM framebuffer IDs keyed by DMA-BUF inode + modifier.
pub const DEFAULT_FB_CACHE_CAP: usize = 16;

/// Stable cache key identifying one DMA-BUF backing object and its scanout layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FbCacheKey {
    /// `stat::st_ino` of the DMA-BUF fd (stable across `dup`s of the same kernel `dma_buf`).
    pub dmabuf_inode: u64,
    /// `DRM_FORMAT_MOD_*` tiling/compression modifier.
    pub modifier: u64,
    pub width: u32,
    pub height: u32,
    /// `DRM_FORMAT_*` fourcc.
    pub fourcc: u32,
}

/// Bounded LRU cache mapping [`FbCacheKey`] -> DRM `fb_id`.
///
/// Every eviction and [`Self::drain_all`] returns the retired `fb_id` values so callers
/// deterministically invoke `drmModeRmFB` with zero framebuffer handle leaks.
#[derive(Clone, Debug)]
pub struct FbIdCache {
    cap: usize,
    entries: VecDeque<(FbCacheKey, u32)>,
    hits: u64,
    misses: u64,
}

impl Default for FbIdCache {
    fn default() -> Self {
        Self::new(DEFAULT_FB_CACHE_CAP)
    }
}

impl FbIdCache {
    /// Creates an LRU cache retaining at most `cap.max(1)` DRM framebuffer IDs.
    pub fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            cap,
            entries: VecDeque::with_capacity(cap),
            hits: 0,
            misses: 0,
        }
    }

    /// Looks up `key`, promoting it to most-recently-used on a hit.
    pub fn get(&mut self, key: FbCacheKey) -> Option<u32> {
        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            let entry = self.entries.remove(pos).expect("valid index");
            let fb_id = entry.1;
            self.entries.push_back(entry);
            self.hits = self.hits.saturating_add(1);
            Some(fb_id)
        } else {
            self.misses = self.misses.saturating_add(1);
            None
        }
    }

    /// Inserts `(key, fb_id)` as most-recently-used. Returns any displaced or LRU-evicted `fb_id`
    /// that the caller must release via `drmModeRmFB`.
    pub fn insert(&mut self, key: FbCacheKey, fb_id: u32) -> Option<u32> {
        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            let (_, old_fb) = self.entries.remove(pos).expect("valid index");
            self.entries.push_back((key, fb_id));
            return (old_fb != fb_id).then_some(old_fb);
        }
        let evicted = if self.entries.len() >= self.cap {
            self.entries.pop_front().map(|(_, id)| id)
        } else {
            None
        };
        self.entries.push_back((key, fb_id));
        evicted
    }

    /// Removes and returns all cached `fb_id`s so `Drop` releases every framebuffer cleanly.
    pub fn drain_all(&mut self) -> Vec<u32> {
        self.entries.drain(..).map(|(_, id)| id).collect()
    }

    /// Number of currently cached framebuffer IDs.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Cumulative `(hits, misses)` counters for diagnostics.
    pub const fn stats(&self) -> (u64, u64) {
        (self.hits, self.misses)
    }
}

/// Inputs deciding the `drmModeAtomicCommit` flags and `IN_FENCE_FD` attachment for one flip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtomicCommitPlan {
    /// Stream pacing allows tearing (`plan::may_tear`).
    pub may_tear: bool,
    /// Kernel / driver advertises `DRM_CAP_ATOMIC_ASYNC_PAGE_FLIP`.
    pub async_flip_supported: bool,
    /// Modeset / CRTC enable change is required on this commit (cannot combine with async flip).
    pub allow_modeset: bool,
    /// Optional explicit DMA-BUF `sync_file` fd (`>= 0`) for the plane's `IN_FENCE_FD` property.
    pub in_fence_fd: Option<i32>,
}

/// Resolved KMS atomic commit flags and optional validated `IN_FENCE_FD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedAtomicCommit {
    pub flags: u32,
    pub in_fence_fd: Option<i32>,
    pub async_flip: bool,
}

/// Computes the exact `drmModeAtomicCommit` flags:
/// - Always requests `DRM_MODE_ATOMIC_NONBLOCK | DRM_MODE_PAGE_FLIP_EVENT` for steady flips so
///   the presenting thread never blocks inside the kernel.
/// - Enables `DRM_MODE_PAGE_FLIP_ASYNC` only when `may_tear && async_flip_supported && !allow_modeset`.
/// - Preserves `IN_FENCE_FD` only when `fd >= 0`.
pub const fn resolve_atomic_commit(plan: AtomicCommitPlan) -> ResolvedAtomicCommit {
    let async_flip = plan.may_tear && plan.async_flip_supported && !plan.allow_modeset;
    let mut flags = DRM_MODE_ATOMIC_NONBLOCK | DRM_MODE_PAGE_FLIP_EVENT;
    if plan.allow_modeset {
        flags |= DRM_MODE_ATOMIC_ALLOW_MODESET;
    }
    if async_flip {
        flags |= DRM_MODE_PAGE_FLIP_ASYNC;
    }
    let in_fence_fd = match plan.in_fence_fd {
        Some(fd) if fd >= 0 => Some(fd),
        _ => None,
    };
    ResolvedAtomicCommit {
        flags,
        in_fence_fd,
        async_flip,
    }
}

/// Linux helper querying the stable `st_ino` of an open DMA-BUF fd for [`FbCacheKey`].
#[cfg(target_os = "linux")]
pub fn dmabuf_inode(dmabuf_fd: std::os::fd::RawFd) -> Option<u64> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fstat` writes to a valid `libc::stat` struct for `dmabuf_fd`.
    if unsafe { libc::fstat(dmabuf_fd, &mut st) } == 0 && st.st_ino != 0 {
        Some(st.st_ino)
    } else {
        None
    }
}
