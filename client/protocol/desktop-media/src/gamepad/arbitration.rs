//! Gamepads and USB forwarding ([`crate::usb_arbitration`]): a controller forwarded over USB to
//! the host is closed here, so the host does not get it twice, and reopened as soon as the
//! forwarding stops.

use nightjar_core::input::InputQueue;
use nightjar_core::session::InputHandle;
use sdl3_sys::everything::*;

use super::{Gamepads, NotOpened};
use crate::usb_arbitration::{self, PadIdentity};

#[cfg(windows)]
pub(super) struct SuspendedPad {
    key: String,
    index: u8,
    sent_as: u8,
    announced: bool,
    refused: bool,
    bt_audio_failed: bool,
}

enum QueueSink<'a> {
    None,
    Direct(&'a mut InputQueue),
    Handle(&'a InputHandle),
}

impl QueueSink<'_> {
    fn with(&mut self, f: impl FnOnce(&mut InputQueue)) {
        match self {
            Self::None => {}
            Self::Direct(queue) => f(queue),
            Self::Handle(handle) => handle.input(f),
        }
    }
}

/// What SDL tells of a gamepad before it is opened: vendor, product and the busid behind its
/// path; `seen`, when it was opened here.
fn pad_identity(id: SDL_JoystickID, seen: u64) -> PadIdentity {
    // SAFETY: SDL queries by instance id on the main thread; the path is copied at once.
    unsafe {
        let path = SDL_GetGamepadPathForID(id);
        let path = (!path.is_null()).then(|| std::ffi::CStr::from_ptr(path).to_string_lossy().into_owned());
        PadIdentity {
            vid: SDL_GetGamepadVendorForID(id),
            pid: SDL_GetGamepadProductForID(id),
            busid: path.as_deref().and_then(usb_arbitration::busid_of_path),
            seen,
        }
    }
}

impl Gamepads {
    /// Records that `id` opened now.
    pub(super) fn note_opened(&mut self, id: SDL_JoystickID) {
        let now = self.arbitration.generation();
        self.opened_at.retain(|(opened, _)| *opened != id);
        self.opened_at.push((id, now));
    }

    pub(super) fn forget_opened(&mut self) {
        self.opened_at.clear();
    }

    /// The open pads with what SDL tells of them.
    fn open_identities(&self) -> Vec<(SDL_JoystickID, PadIdentity)> {
        let seen = |id| self.opened_at.iter().find(|(opened, _)| *opened == id).map_or(u64::MAX, |(_, at)| *at);
        self.pads.iter().map(|pad| (pad.id, pad_identity(pad.id, seen(pad.id)))).collect()
    }

    /// Whether `id`, being added, is a controller forwarded over USB: it is kept paused and
    /// left closed. One paused already keeps when it was opened; a newcomer counts as opened
    /// now, so no claim made before it pauses it on a guess.
    pub(super) fn forwarded_here(&mut self, id: SDL_JoystickID) -> bool {
        let forwarded = self.arbitration.forwarded();
        if forwarded.is_empty() { return false; }
        let seen = self.paused.iter().find(|(p, _)| *p == id).map_or_else(|| self.arbitration.generation(), |(_, identity)| identity.seen);
        let identity = pad_identity(id, seen);
        let mut open = self.open_identities();
        open.push((id, identity.clone()));
        let paused: Vec<_> = self.paused.iter().filter(|(p, _)| *p != id).cloned().collect();
        if !usb_arbitration::plan(&open, &paused, &forwarded).pause.contains(&id) { return false; }
        eprintln!("nightjar: controller {}: forwarded over USB to the PC; not read here until that stops", id.0);
        self.paused.retain(|(p, _)| *p != id);
        self.paused.push((id, identity));
        true
    }

    /// Whether USB forwarding changed since [`Self::arbitrate`] last ran: an atomic load or two.
    /// Calling it each loop tells claims that the gamepads look ([`usb_arbitration::Registry::watch`]).
    pub fn arbitration_due(&self) -> bool {
        self.arbitration.watch();
        self.arbitration.generation() != self.arbitrated
    }

    /// Pauses the open controllers that are now forwarded over USB and reopens the paused ones
    /// that no longer are. `queue`, during a stream that sends controllers, gets each paused
    /// one's release and removal and the reopened ones' arrival; with `audio` (a stream that
    /// plays controller audio) a reopened controller gets its audio back first, as one plugged
    /// in does. What could not be reopened, for the user.
    pub fn arbitrate(&mut self, queue: Option<&mut InputQueue>, audio: bool) -> Vec<NotOpened> {
        self.arbitrate_inner(queue.map_or(QueueSink::None, QueueSink::Direct), audio)
    }

    /// Same as [`Self::arbitrate`], locking `input` only around queue writes so closing a pad or
    /// joining its Steam Deck IMU worker never runs while the session's `InputQueue` mutex is held.
    pub fn arbitrate_handle(&mut self, input: Option<&InputHandle>, audio: bool) -> Vec<NotOpened> {
        self.arbitrate_inner(input.map_or(QueueSink::None, QueueSink::Handle), audio)
    }

    fn arbitrate_inner(&mut self, mut sink: QueueSink<'_>, audio: bool) -> Vec<NotOpened> {
        let generation = self.arbitration.generation();
        if generation == self.arbitrated { return Vec::new(); }
        self.arbitrated = generation;
        let forwarded = self.arbitration.forwarded();
        let open = self.open_identities();
        let plan = usb_arbitration::plan(&open, &self.paused, &forwarded);
        for id in plan.pause {
            let Some((_, identity)) = open.iter().find(|(p, _)| *p == id).cloned() else { continue };
            eprintln!("nightjar: controller {}: forwarded over USB to the PC; paused here", id.0);
            sink.with(|q| self.release_mouse(id, q));
            let slot = self.removed(id);
            if let Some(slot) = slot {
                sink.with(|q| self.send_removed(slot, q));
            }
            self.paused.push((id, identity));
        }
        let mut failed = Vec::new();
        let mut resumed = false;
        let opening = cfg!(windows) && self.arbitration.any_opening();

        if !opening {
            #[cfg(windows)]
            if self.sdl_suspended {
                self.resume_after_usb_open(&forwarded, &mut sink, audio, &mut failed);
            } else {
                resumed = self.resume_paused_pads(&plan.resume, &mut failed);
            }
            #[cfg(not(windows))]
            {
                resumed = self.resume_paused_pads(&plan.resume, &mut failed);
            }
            // Pausing dropped its USB audio (`removed`): it comes back before the arrival goes.
            if resumed && audio { self.auto_audio(); }
        }

        let sdl_used: Vec<u8> = self.pads.iter().map(|p| p.index).collect();
        let one_player = self.one_player;
        let limit = self.controller_limit();
        // Close yielded SC26 handles and rescan resumed ones completely outside InputQueue locks.
        let (sc26_cancelled, sc26_removed) =
            self.sc26
                .arbitrate_hid(&self.arbitration, &sdl_used, one_player, limit);
        if !opening {
            self.sc26.probe_needed();
        }
        self.assign_slots();
        if !sc26_cancelled.is_empty() || !sc26_removed.is_empty() || (!opening && self.has_unannounced()) {
            sink.with(|q| {
                for (slot, ev) in &sc26_cancelled {
                    let _ = q.send_controller_touch(
                        *slot,
                        ev.event,
                        ev.touchpad,
                        ev.pointer_id,
                        0.0,
                        0.0,
                        0.0,
                    );
                }
                for &slot in &sc26_removed {
                    self.send_removed(slot, q);
                }
                if !opening && self.has_unannounced() {
                    self.announce_new(q);
                }
            });
        }
        #[cfg(windows)]
        if opening && !self.sdl_suspended {
            self.suspend_for_usb_open();
        }
        self.arbitration.applied(generation);
        failed
    }

    fn resume_paused_pads(&mut self, resume: &[SDL_JoystickID], failed: &mut Vec<NotOpened>) -> bool {
        let mut resumed = false;
        for &id in resume {
            self.paused.retain(|(p, _)| *p != id);
            // SAFETY: an SDL query by instance id. One unplugged meanwhile has nothing to reopen.
            if !unsafe { SDL_IsGamepad(id) } { continue; }
            eprintln!("nightjar: controller {}: no longer forwarded over USB; reading it here again", id.0);
            resumed = true;
            if let Err(why) = self.added(id) { failed.push(why); }
        }
        resumed
    }

    /// Windows SDL3 HIDAPI/DirectInput backends can hold HID collections and calibration keys
    /// open even after `SDL_CloseGamepad` (and when Controllers is off), causing `usbipd-win`
    /// to fail with `ST_DEV_BUSY` (`#213`). Tearing down `SDL_INIT_GAMEPAD` while `opening`
    /// releases every handle cleanly without sending spurious disconnects for bystander pads.
    #[cfg(windows)]
    fn suspend_for_usb_open(&mut self) {
        // SAFETY: SDL subsystem state check on the main thread.
        if unsafe { SDL_WasInit(SDL_INIT_GAMEPAD).0 == 0 } {
            return;
        }
        for mut pad in self.pads.drain(..) {
            if let Some(audio) = &pad.audio {
                audio.reset(pad.handle);
            }
            drop(pad.audio);
            pad.bt_audio = None;
            pad.deck_imu = None;
            let bt_audio_failed = self.bt_audio_failed.contains(&pad.id);
            // SAFETY: `pad.handle` is an open gamepad owned by `Pad`.
            unsafe { SDL_CloseGamepad(pad.handle) };
            self.suspended_pads.push(SuspendedPad {
                key: pad.key,
                index: pad.index,
                sent_as: pad.sent_as,
                announced: pad.announced,
                refused: pad.refused,
                bt_audio_failed,
            });
        }
        self.bt_audio_failed.clear();
        self.opened_at.clear();
        // SAFETY: quitting `SDL_INIT_GAMEPAD` on the main thread after closing every `SDL_Gamepad`
        // handle releases SDL's Windows HIDAPI/DirectInput backends cleanly.
        unsafe {
            SDL_QuitSubSystem(SDL_INIT_GAMEPAD);
            SDL_FlushEvents(
                SDL_EVENT_JOYSTICK_AXIS_MOTION.0,
                SDL_EVENT_GAMEPAD_STEAM_HANDLE_UPDATED.0,
            );
        }
        self.sdl_suspended = true;
    }

    #[cfg(windows)]
    fn resume_after_usb_open(
        &mut self,
        forwarded: &[usb_arbitration::Forwarded],
        sink: &mut QueueSink<'_>,
        audio: bool,
        failed: &mut Vec<NotOpened>,
    ) {
        self.sdl_suspended = false;
        let paused_ids: Vec<PadIdentity> = self.paused.iter().map(|(_, id)| id.clone()).collect();
        let still_paused = usb_arbitration::paused(&paused_ids, forwarded);
        let mut iter = still_paused.into_iter();
        self.paused.retain(|_| iter.next().unwrap_or(false));

        // SAFETY: re-initializing `SDL_INIT_GAMEPAD` on the main thread after `open` / `open_usbipd`
        // has finished lets SDL re-enumerate only local non-forwarded gamepads.
        let ids: Vec<SDL_JoystickID> = unsafe {
            if !SDL_InitSubSystem(SDL_INIT_GAMEPAD) {
                eprintln!("nightjar: SDL gamepad re-init failed: {}", crate::sdl::error());
                return;
            }
            SDL_PumpEvents();
            let mut count = 0i32;
            let list = SDL_GetGamepads(&mut count);
            if list.is_null() {
                Vec::new()
            } else {
                let slice = std::slice::from_raw_parts(list, count.max(0) as usize).to_vec();
                SDL_free(list.cast());
                slice
            }
        };

        for id in ids {
            if self.forwarded_here(id) {
                continue;
            }
            let before = self.pads.len();
            if let Err(why) = self.added(id) {
                failed.push(why);
                continue;
            }
            if self.pads.len() > before {
                let new_key = self.pads[before].key.clone();
                if let Some(pos) = self.suspended_pads.iter().position(|sp| sp.key == new_key) {
                    let sp = self.suspended_pads.remove(pos);
                    let index_taken = self.pads[..before].iter().any(|p| p.index == sp.index);
                    let pad = &mut self.pads[before];
                    pad.announced = sp.announced;
                    if !index_taken {
                        pad.index = sp.index;
                    }
                    if sp.bt_audio_failed && !self.bt_audio_failed.contains(&id) {
                        self.bt_audio_failed.push(id);
                    }
                }
            }
        }
        self.assign_slots();
        for sp in std::mem::take(&mut self.suspended_pads) {
            if sp.announced && !sp.refused {
                sink.with(|q| self.send_removed(sp.sent_as, q));
            }
        }
        // SAFETY: draining initial enumeration events already processed synchronously above.
        unsafe {
            SDL_FlushEvents(
                SDL_EVENT_JOYSTICK_AXIS_MOTION.0,
                SDL_EVENT_GAMEPAD_STEAM_HANDLE_UPDATED.0,
            );
        }
        if audio {
            self.auto_audio();
        }
    }

    /// The controllers paused while forwarded over USB.
    pub fn paused_count(&self) -> usize {
        self.paused.len() + self.sc26.paused_count()
    }
}

#[cfg(test)]
mod tests;
