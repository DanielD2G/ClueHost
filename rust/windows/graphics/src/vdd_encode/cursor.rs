//! CPU-only host hardware cursor channel for zero-copy in-driver VDD encoding.
//!
//! Attaches `rubylight-vdisplay`'s opt-in hardware cursor section (`IOCTL_SET_HARDWARE_CURSOR`)
//! without opening a host D3D11 capture device, decodes cursor shapes into CPU RGBA buffers for
//! `ClientCursor::note_with_position`, and enforces the no-invisible-cursor invariant:
//! [`VddCursorSync::active`] is `true` only when the shared header's atomic state is
//! [`rubylight_vdisplay_proto::cursor::State::Active`] both before and after reading.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;

use anyhow::{Context, Result};
use rubylight_vdisplay_proto::control::{CAP_HARDWARE_CURSOR, SetHardwareCursorRequest};
use rubylight_vdisplay_proto::cursor::{self, State as DriverState};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Threading::CreateEventW;
use windows::core::PCWSTR;

use crate::capture::idd_push::cursor::{CursorSection, map_shape_kind, next_generation};
use crate::capture::idd_push::{Remote, VddControl};
use crate::cursor::decode_raw;

/// CPU-decoded hardware pointer snapshot for `ClientCursor::note_with_position`.
#[derive(Clone)]
pub struct VddCursorSnapshot {
    pub width: u32,
    pub height: u32,
    pub position: [i32; 2],
    pub hotspot: [i32; 2],
    pub logic: bool,
    pub pixels: Arc<[u8]>,
}

/// Outcome of polling the driver's hardware cursor section.
#[derive(Default)]
pub struct VddCursorSync {
    /// True only while the driver confirmed `State::Active` across the read.
    pub active: bool,
    /// True when state, visibility, position, or shape changed since the previous sync.
    pub changed: bool,
    /// Visible cursor shape and position when `active && visible`.
    pub pointer: Option<VddCursorSnapshot>,
}

/// Decoded latest shape kept across position-only updates.
struct CachedShape {
    width: u32,
    height: u32,
    hotspot: [i32; 2],
    logic: bool,
    pixels: Arc<[u8]>,
}

/// Active hardware-cursor channel attached to a [`super::VddEncoderSession`].
pub(super) struct VddCursorChannel {
    section: CursorSection,
    wake_event: OwnedHandle,
    generation: u32,
    last_state: DriverState,
    last_pos_seq: u64,
    last_shape_seq: u64,
    warned_failed: bool,
    scratch: Vec<u8>,
    shape: Option<CachedShape>,
    visible: bool,
    position: [i32; 2],
}

impl VddCursorChannel {
    pub(super) fn attach(
        control: &dyn VddControl,
        remote: &Remote,
        session_id: u64,
        sa: &SECURITY_ATTRIBUTES,
    ) -> Result<Self> {
        anyhow::ensure!(
            control.caps() & CAP_HARDWARE_CURSOR != 0,
            "rubylight-vdisplay does not report CAP_HARDWARE_CURSOR"
        );
        let generation = next_generation();
        let section = CursorSection::create(Some(sa))?;
        section.header().init_host(generation);
        // SAFETY: `sa` is valid for this call; returned auto-reset event is owned here.
        let wake_event = unsafe {
            let handle = CreateEventW(Some(sa), false, false, PCWSTR::null())
                .context("CreateEventW(VDD hardware cursor)")?;
            OwnedHandle::from_raw_handle(handle.0)
        };
        let remote_section = remote.duplicate(HANDLE(section.handle.as_raw_handle()))?;
        let remote_event = match remote.duplicate(HANDLE(wake_event.as_raw_handle())) {
            Ok(h) => h,
            Err(err) => {
                remote.close(remote_section);
                return Err(err);
            }
        };
        let request = SetHardwareCursorRequest {
            session_id,
            generation,
            max_width: cursor::MAX_DIM,
            max_height: cursor::MAX_DIM,
            section_bytes: cursor::SECTION_BYTES as u32,
            section: remote_section,
            event: remote_event,
        };
        if let Err(err) = control.set_hardware_cursor(&request) {
            remote.close(remote_section);
            remote.close(remote_event);
            return Err(err).context("IOCTL_SET_HARDWARE_CURSOR failed for vdd_direct");
        }
        Ok(Self {
            section,
            wake_event,
            generation,
            last_state: DriverState::Inactive,
            last_pos_seq: 0,
            last_shape_seq: 0,
            warned_failed: false,
            scratch: Vec::new(),
            shape: None,
            visible: false,
            position: [0, 0],
        })
    }

    pub(super) const fn generation(&self) -> u32 {
        self.generation
    }

    pub(super) fn event_raw(&self) -> HANDLE {
        HANDLE(self.wake_event.as_raw_handle())
    }

    fn current_snapshot(&self) -> Option<VddCursorSnapshot> {
        if !self.visible {
            return None;
        }
        let shape = self.shape.as_ref()?;
        Some(VddCursorSnapshot {
            width: shape.width,
            height: shape.height,
            position: self.position,
            hotspot: shape.hotspot,
            logic: shape.logic,
            pixels: shape.pixels.clone(),
        })
    }

    pub(super) fn sync(&mut self) -> VddCursorSync {
        let header = self.section.header();
        let before = header.state();
        if !header.valid(self.generation) || before != DriverState::Active {
            if let DriverState::Failed(status) = before
                && !std::mem::replace(&mut self.warned_failed, true)
            {
                tracing::warn!(
                    status = format_args!("{status:#010x}"),
                    "Rubylight virtual display hardware cursor failed during in-driver encode; keeping OS cursor in video"
                );
            }
            let changed = self.last_state != before;
            self.last_state = before;
            self.visible = false;
            return VddCursorSync {
                active: false,
                changed,
                pointer: None,
            };
        }
        self.warned_failed = false;

        let Some(pos) = header.read_position() else {
            let still_active = header.state() == DriverState::Active;
            if !still_active {
                self.last_state = header.state();
                self.visible = false;
            }
            return VddCursorSync {
                active: still_active,
                changed: !still_active,
                pointer: still_active.then(|| self.current_snapshot()).flatten(),
            };
        };

        let mut shape_changed = false;
        if pos.shape_seq != 0
            && pos.shape_seq != self.last_shape_seq
            && let Some((loaded_seq, meta)) = self
                .section
                .read_latest_shape_into(self.last_shape_seq, &mut self.scratch)
            && let Ok(decoded) = decode_raw(
                map_shape_kind(meta.shape_type),
                meta.width,
                meta.height,
                meta.pitch,
                &self.scratch,
            )
        {
            self.shape = Some(CachedShape {
                width: decoded.width,
                height: decoded.height,
                hotspot: [meta.hotspot_x, meta.hotspot_y],
                logic: decoded.logic,
                pixels: Arc::from(decoded.pixels),
            });
            self.last_shape_seq = loaded_seq;
            shape_changed = true;
        }
        self.visible = pos.visible;
        if pos.position_valid {
            self.position = [pos.x, pos.y];
        }

        // Re-check Active after reading position and shape (no-invisible-cursor invariant).
        let after = header.state();
        if after != DriverState::Active {
            self.last_state = after;
            self.visible = false;
            return VddCursorSync {
                active: false,
                changed: true,
                pointer: None,
            };
        }

        let changed = self.last_state != DriverState::Active
            || pos.pos_seq != self.last_pos_seq
            || shape_changed;
        self.last_state = DriverState::Active;
        self.last_pos_seq = pos.pos_seq;
        VddCursorSync {
            active: true,
            changed,
            pointer: self.current_snapshot(),
        }
    }
}
