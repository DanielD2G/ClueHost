//! Linux explicit DRM syncobj timeline coordination (`wp_linux_drm_syncobj_manager_v1` /
//! `wp_linux_drm_syncobj_surface_v1` and `DMA_BUF_IOCTL_EXPORT_SYNC_FILE`) for dedicated child
//! Wayland subsurfaces.
//!
//! Never attaches a `wp_linux_drm_syncobj_surface_v1` to SDL's main window `wl_surface`, where
//! Mesa Vulkan WSI already owns the single allowed syncobj surface object.

/// One monotonic explicit-synchronization timeline point (`hi32`, `lo32` wire split for Wayland).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimelinePoint(pub u64);

impl TimelinePoint {
    /// Splits a 64-bit timeline point into `(hi, lo)` 32-bit arguments for
    /// `wp_linux_drm_syncobj_surface_v1.{set_acquire_point,set_release_point}`.
    pub const fn split_u32(self) -> (u32, u32) {
        ((self.0 >> 32) as u32, self.0 as u32)
    }

    /// Reconstructs a timeline point from `(hi, lo)`.
    pub const fn from_u32(hi: u32, lo: u32) -> Self {
        Self(((hi as u64) << 32) | (lo as u64))
    }
}

/// Acquire and release timeline points paired with one Wayland child-subsurface commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameSyncPoints {
    /// Point on the acquire timeline signaled once the decoder/GPU finishes writing the DMA-BUF.
    pub acquire: TimelinePoint,
    /// Point on the release timeline signaled by the compositor once the buffer is no longer read.
    pub release: TimelinePoint,
}

/// Capabilities required to commit DMA-BUF frames with explicit Wayland syncobj synchronization.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncobjCapability {
    /// Compositor advertised `wp_linux_drm_syncobj_manager_v1`.
    pub wayland_syncobj_manager: bool,
    /// Kernel supports `DMA_BUF_IOCTL_EXPORT_SYNC_FILE` (Linux 5.20+).
    pub dmabuf_export_sync_file: bool,
    /// DRM render node supports `DRM_CAP_SYNCOBJ_TIMELINE`.
    pub drm_syncobj_timeline: bool,
}

impl SyncobjCapability {
    /// Whether explicit syncobj commits are fully supported without implicit-sync stalls.
    pub const fn usable(self) -> bool {
        self.wayland_syncobj_manager && self.dmabuf_export_sync_file && self.drm_syncobj_timeline
    }
}

/// Monotonic acquire/release timeline allocator for a dedicated Wayland video subsurface.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimelinePair {
    next_acquire: u64,
    next_release: u64,
    last_released: u64,
    in_flight: u32,
}

impl TimelinePair {
    /// Allocates strictly increasing acquire and release timeline points for the next commit.
    /// Returns `None` if either counter would saturate `u64::MAX` (triggering timeline recreation).
    pub fn next_commit(&mut self) -> Option<FrameSyncPoints> {
        let acquire = self.next_acquire.checked_add(1)?;
        let release = self.next_release.checked_add(1)?;
        self.next_acquire = acquire;
        self.next_release = release;
        self.in_flight = self.in_flight.saturating_add(1);
        Some(FrameSyncPoints {
            acquire: TimelinePoint(acquire),
            release: TimelinePoint(release),
        })
    }

    /// Marks compositor release timeline progress up to `point`, freeing earlier buffers.
    /// Rejects non-monotonic or future points beyond `next_release`.
    pub fn note_released(&mut self, point: TimelinePoint) -> bool {
        if point.0 <= self.last_released || point.0 > self.next_release {
            return false;
        }
        let completed = (point.0 - self.last_released).min(u64::from(self.in_flight)) as u32;
        self.last_released = point.0;
        self.in_flight = self.in_flight.saturating_sub(completed);
        true
    }

    /// Number of committed buffers awaiting compositor release.
    pub const fn in_flight(&self) -> u32 {
        self.in_flight
    }

    /// Last allocated acquire point (`0` before the first commit).
    pub const fn last_acquire(&self) -> TimelinePoint {
        TimelinePoint(self.next_acquire)
    }

    /// Last acknowledged compositor release point (`0` before the first release).
    pub const fn last_released(&self) -> TimelinePoint {
        TimelinePoint(self.last_released)
    }
}

/// Linux kernel `DMA_BUF_IOCTL_EXPORT_SYNC_FILE` and DRM syncobj ioctl helpers.
#[cfg(target_os = "linux")]
pub mod linux {
    use std::os::fd::{FromRawFd, OwnedFd, RawFd};

    /// `DMA_BUF_SYNC_READ` (`<linux/dma-buf.h>`).
    pub const DMA_BUF_SYNC_READ: u32 = 1 << 0;
    /// `DMA_BUF_SYNC_WRITE` (`<linux/dma-buf.h>`).
    pub const DMA_BUF_SYNC_WRITE: u32 = 1 << 1;

    /// `_IOWR('b', 2, struct dma_buf_export_sync_file)` (size 8 bytes).
    pub const DMA_BUF_IOCTL_EXPORT_SYNC_FILE: libc::c_ulong = 0xC008_6202;

    /// `DRM_CAP_SYNCOBJ_TIMELINE` (`<drm/drm.h>`).
    pub const DRM_CAP_SYNCOBJ_TIMELINE: u64 = 0x14;

    /// `struct dma_buf_export_sync_file` (`<linux/dma-buf.h>`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct DmaBufExportSyncFile {
        pub flags: u32,
        pub fd: i32,
    }

    /// Exports a `sync_file` fd representing the current read or write fence attached to `dmabuf_fd`.
    /// Returns `Err(errno)` (for example `ENOTTY` on kernels older than 5.20).
    pub fn export_dmabuf_sync_file(dmabuf_fd: RawFd, write: bool) -> Result<OwnedFd, i32> {
        let mut arg = DmaBufExportSyncFile {
            flags: if write {
                DMA_BUF_SYNC_WRITE
            } else {
                DMA_BUF_SYNC_READ
            },
            fd: -1,
        };
        // SAFETY: `ioctl` takes a valid pointer to `DmaBufExportSyncFile` matching the kernel ABI.
        let rc = unsafe {
            libc::ioctl(
                dmabuf_fd,
                DMA_BUF_IOCTL_EXPORT_SYNC_FILE as _,
                &mut arg as *mut DmaBufExportSyncFile,
            )
        };
        if rc < 0 || arg.fd < 0 {
            let err = std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::EINVAL);
            return Err(err);
        }
        // SAFETY: kernel returned a newly created owned `sync_file` fd.
        Ok(unsafe { OwnedFd::from_raw_fd(arg.fd) })
    }
}
