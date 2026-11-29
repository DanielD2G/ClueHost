//! SDL virtual gamepad tests for USB forwarding arbitration: a forwarded controller is paused
//! here and comes back on every way the forwarding ends.

use nightjar_core::control::HostCapabilities;

use super::super::*;
use crate::usb_arbitration::{Forwarded, Registry};

const DUALSENSE: (u16, u16) = (0x054c, 0x0ce6);
const XBOX: (u16, u16) = (0x045e, 0x0b12);

/// A virtual gamepad SDL reports with `vid:pid` and no path (so no busid).
unsafe fn virtual_pad((vid, pid): (u16, u16)) -> SDL_JoystickID {
    // SAFETY: the caller holds the SDL test lock; the descriptor outlives the attach.
    unsafe {
        let mut desc: SDL_VirtualJoystickDesc = std::mem::zeroed();
        desc.version = std::mem::size_of::<SDL_VirtualJoystickDesc>() as u32;
        desc.r#type = SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16;
        desc.vendor_id = vid;
        desc.product_id = pid;
        desc.naxes = SDL_GAMEPAD_AXIS_COUNT.0 as u16;
        desc.nbuttons = SDL_GAMEPAD_BUTTON_COUNT.0 as u16;
        desc.button_mask = (1u32 << SDL_GAMEPAD_BUTTON_COUNT.0) - 1;
        desc.axis_mask = (1u32 << SDL_GAMEPAD_AXIS_COUNT.0) - 1;
        desc.name = c"Nightjar arbitration pad".as_ptr();
        let id = SDL_AttachVirtualJoystick(&desc);
        assert!(id.0 != 0, "{}", crate::sdl::error());
        id
    }
}

fn forwarded((vid, pid): (u16, u16)) -> Forwarded {
    Forwarded::new(vid, pid, "1-2")
}

fn open_ids(pads: &Gamepads) -> Vec<u32> {
    pads.pads.iter().map(|p| p.id.0).collect()
}

/// Paused while forwarded, closed for SDL's re-adds too, and reopened by the claim's release
/// (a detach), by the end of the stream's panel, and never left paused once unplugged.
#[test]
fn a_forwarded_controller_pauses_and_comes_back_whenever_forwarding_stops() {
    let _sdl = crate::sdl::TEST_LOCK.lock().unwrap();
    // SAFETY: SDL calls on this test's thread.
    unsafe {
        assert!(SDL_Init(SDL_INIT_GAMEPAD), "{}", crate::sdl::error());
        let registry = Registry::new();
        let mut pads = Gamepads { arbitration: registry.clone(), ..Default::default() };
        let dualsense = virtual_pad(DUALSENSE);
        let xbox = virtual_pad(XBOX);
        pads.added(dualsense).unwrap();
        pads.added(xbox).unwrap();
        assert!(!pads.arbitration_due());
        let mut queue = InputQueue::new(&HostCapabilities { app_version: [7, 1, 431, -1], feature_flags: 0x03, ..Default::default() });
        pads.announce_all(&mut queue);

        // Detach: the claim is released.
        let claim = registry.claim(registry.owner(), forwarded(DUALSENSE));
        assert!(pads.arbitration_due());
        assert!(pads.arbitrate(Some(&mut queue), true).is_empty());
        assert!(!pads.arbitration_due());
        assert_eq!(open_ids(&pads), vec![xbox.0], "only the forwarded controller pauses");
        assert_eq!(pads.paused_count(), 1);
        pads.added(dualsense).unwrap();
        assert_eq!(open_ids(&pads), vec![xbox.0], "SDL adding it again keeps it closed while forwarded");
        claim.release();
        assert!(pads.arbitrate(Some(&mut queue), true).is_empty());
        assert_eq!(pads.paused_count(), 0);
        let back = pads.pads.iter().find(|p| p.id == dualsense).expect("reopened once forwarding stopped");
        assert!(back.announced, "the PC is told it arrived again");

        // The stream ends: its panel releases everything it claimed, whatever holds the devices.
        let owner = registry.owner();
        let held = registry.claim(owner, forwarded(DUALSENSE));
        pads.arbitrate(None, false);
        assert_eq!(open_ids(&pads), vec![xbox.0]);
        registry.release_owner(owner);
        pads.arbitrate(None, false);
        assert!(open_ids(&pads).contains(&dualsense.0), "back after the stream's end");
        drop(held);

        // Unplugged while paused: nothing stays paused, and nothing fails to reopen.
        let claim = registry.claim(registry.owner(), forwarded(DUALSENSE));
        pads.arbitrate(None, false);
        assert_eq!(pads.paused_count(), 1);
        SDL_DetachVirtualJoystick(dualsense);
        assert_eq!(pads.removed(dualsense), None, "a paused controller has no slot to free");
        assert_eq!(pads.paused_count(), 0);
        drop(claim);
        assert!(pads.arbitrate(None, false).is_empty());
        assert_eq!(open_ids(&pads), vec![xbox.0]);

        // The forwarded controller leaves SDL (its driver went to the forwarding), and another
        // of the model arrives meanwhile: it is opened, and later claims don't guess it either.
        let other_dualsense = virtual_pad(DUALSENSE);
        let claim = registry.claim(registry.owner(), forwarded(DUALSENSE));
        pads.arbitrate(None, false);
        pads.added(other_dualsense).unwrap();
        assert!(open_ids(&pads).contains(&other_dualsense.0), "a newcomer is never paused on a guess");
        let _webcam = registry.claim(registry.owner(), forwarded((0x046d, 0x085e)));
        pads.arbitrate(None, false);
        assert!(open_ids(&pads).contains(&other_dualsense.0), "nor by the next claim's arbitration");
        drop(claim);
        pads.arbitrate(None, false);
        pads.removed(other_dualsense);
        SDL_DetachVirtualJoystick(other_dualsense);

        // A forwarded device of another model leaves every controller alone.
        pads.arbitrate(None, false);
        assert_eq!(open_ids(&pads), vec![xbox.0]);

        pads.close_all();
        SDL_DetachVirtualJoystick(xbox);
        SDL_QuitSubSystem(SDL_INIT_GAMEPAD);
    }
}

#[test]
fn poll_sc26_never_locks_or_wakes_input_queue_when_empty_or_idle() {
    use std::sync::Arc;
    use crate::steam_controller_2026::{HidBackend, HidDevice, HidDeviceInfo, Sc26Manager};

    struct EmptyBackend;
    impl HidBackend for EmptyBackend {
        fn enumerate_sc26(&self) -> Vec<HidDeviceInfo> {
            Vec::new()
        }
        fn open(&self, _path: &str) -> Result<Box<dyn HidDevice>, String> {
            Err("no device".into())
        }
    }

    let mut pads = Gamepads {
        sc26: Sc26Manager::with_backend(Arc::new(EmptyBackend)),
        ..Default::default()
    };
    let mut queue_locks = 0usize;
    for _ in 0..5 {
        pads.poll_sc26_with(|_| {
            queue_locks += 1;
        });
    }
    assert_eq!(
        queue_locks, 0,
        "default path with no SC26 attached must never lock InputQueue or wake the control thread"
    );
}

#[cfg(windows)]
#[test]
fn windows_opening_claim_suspends_and_restores_sdl_gamepad_subsystem() {
    let _sdl = crate::sdl::TEST_LOCK.lock().unwrap();
    // SAFETY: SDL calls serialized under `TEST_LOCK` on the test thread.
    unsafe {
        assert!(SDL_Init(SDL_INIT_GAMEPAD | SDL_INIT_EVENTS), "{}", crate::sdl::error());
        assert_ne!(SDL_WasInit(SDL_INIT_GAMEPAD).0, 0);

        let registry = Registry::new();
        let mut pads = Gamepads { arbitration: registry.clone(), ..Default::default() };
        let mut queue = InputQueue::new(&HostCapabilities {
            app_version: [7, 1, 431, -1],
            feature_flags: 0x03 | nightjar_core::control::negotiation::feature::CONTROLLER_TOUCH_EVENTS,
            ..Default::default()
        });
        // Attach a bystander virtual pad with active touchpad contact and motion rates;
        // verify suspend releases touchpad contacts and captures motion_rates, `reset()` clears
        // suspended stream state, and dead paused IDs do not leak after resume.
        let bystander = virtual_pad(XBOX);
        pads.added(bystander).unwrap();
        pads.announce_all(&mut queue);
        pads.pads[0].motion_rates[0].set(125);
        pads.pads[0].motion_rates[1].set(250);
        pads.pads[0].touchpad_contacts.push((0, 7));
        let before_suspend_packets = queue.len();

        let claim = registry.claim_opening(registry.owner(), Forwarded::new(0x28de, 0x1304, "1-2.2"));
        assert!(pads.arbitrate(Some(&mut queue), false).is_empty());
        assert_eq!(SDL_WasInit(SDL_INIT_GAMEPAD).0, 0, "SDL HIDAPI/DirectInput released for usbipd-win");
        assert!(queue.len() > before_suspend_packets, "touchpad contact cancelled before closing bystander");
        assert_eq!(pads.suspended_pads.len(), 1);
        assert_eq!(pads.suspended_pads[0].motion_rates, [125, 250]);

        // Stream end while suspended clears announced & motion_rates inside `suspended_pads`.
        pads.reset();
        assert!(!pads.suspended_pads[0].announced);
        assert_eq!(pads.suspended_pads[0].motion_rates, [0, 0]);

        claim.finish_opening();
        assert!(pads.arbitrate(Some(&mut queue), false).is_empty());
        assert_ne!(SDL_WasInit(SDL_INIT_GAMEPAD).0, 0, "SDL gamepad subsystem restored after open");
        assert_eq!(pads.paused_count(), 0, "no stale pre-suspend SDL_JoystickIDs leaked");

        claim.release();
        assert!(pads.arbitrate(None, false).is_empty());
        pads.close_all();
        SDL_QuitSubSystem(SDL_INIT_GAMEPAD);
    }
}

#[cfg(windows)]
#[test]
fn windows_resume_preserves_seen_for_fallback_busid_none_and_distinguishes_newcomers() {
    use super::{SuspendedPad, resolve_resume_identities};
    use crate::usb_arbitration::PadIdentity;

    let prior_paused = [PadIdentity {
        vid: DUALSENSE.0,
        pid: DUALSENSE.1,
        busid: None,
        seen: 0,
    }];
    let suspended = [SuspendedPad {
        key: "usb:045e:0b12".into(),
        usb_id: XBOX,
        index: 1,
        sent_as: 1,
        announced: true,
        refused: false,
        bt_audio_failed: false,
        motion_rates: [125, 250],
        seen: 0,
    }];
    let forwarded = [Forwarded { since: 1, ..Forwarded::new(DUALSENSE.0, DUALSENSE.1, "1-2") }];

    // Pre-suspend paused pad re-enumerated with a fresh SDL_JoystickID keeps `seen = 0`, so
    // `busid == None` fallback still pauses it rather than reopening a duplicate.
    let resumed_same = resolve_resume_identities(
        &[(SDL_JoystickID(99), DUALSENSE.0, DUALSENSE.1, None), (SDL_JoystickID(100), XBOX.0, XBOX.1, None)],
        &prior_paused,
        &suspended,
        2,
    );
    let ids: Vec<PadIdentity> = resumed_same.iter().map(|(_, id)| id.clone()).collect();
    assert_eq!(ids[0].seen, 0);
    assert_eq!(ids[1].seen, 0);
    assert_eq!(crate::usb_arbitration::paused(&ids, &forwarded), vec![true, false]);

    // A brand-new controller of the same model arriving during open (no prior paused entry) gets
    // `seen = generation` (`2 >= 1`), so fallback arbitration never guesses it.
    let newcomer = resolve_resume_identities(
        &[(SDL_JoystickID(101), DUALSENSE.0, DUALSENSE.1, None)],
        &[],
        &[],
        2,
    );
    assert_eq!(newcomer[0].1.seen, 2);
    assert_eq!(crate::usb_arbitration::paused(&[newcomer[0].1.clone()], &forwarded), vec![false]);
}

#[cfg(windows)]
#[test]
fn windows_resume_restores_bystander_slots_without_collision_or_silent_rebind() {
    use super::{RestoredPadSlot, SuspendedPad, assign_restored_slots};

    let make_suspended = |key: &str, index: u8, rates: [u16; 2]| SuspendedPad {
        key: key.into(),
        usb_id: XBOX,
        index,
        sent_as: index,
        announced: true,
        refused: false,
        bt_audio_failed: false,
        motion_rates: rates,
        seen: 0,
    };

    // Case 1: Newcomer enumerates before bystander — bystander keeps slot 0 & motion rates,
    // newcomer takes free slot 1 with `announced = false`.
    let mut suspended = vec![make_suspended("usb:045e:0b12", 0, [125, 250])];
    let slots = assign_restored_slots(
        &["usb:054c:0ce6", "usb:045e:0b12"],
        &mut suspended,
        &[],
        false,
    );
    assert_eq!(
        slots,
        vec![
            RestoredPadSlot { index: 1, announced: false, bt_audio_failed: false, motion_rates: [0, 0] },
            RestoredPadSlot { index: 0, announced: true, bt_audio_failed: false, motion_rates: [125, 250] },
        ]
    );
    assert!(suspended.is_empty());

    // Case 2: SC26 took slot 0 during suspend — in multi-controller mode bystander moves to slot 1
    // with `announced = false` (so `announce_new` notifies the host instead of silently dropping it).
    let mut suspended = vec![
        make_suspended("usb:045e:0b12", 0, [125, 250]),
        make_suspended("usb:9999:0001", 2, [0, 0]),
    ];
    let slots = assign_restored_slots(&["usb:045e:0b12"], &mut suspended, &[0], false);
    assert_eq!(
        slots,
        vec![RestoredPadSlot { index: 1, announced: false, bt_audio_failed: false, motion_rates: [0, 0] }]
    );
    // Truly unplugged bystander remains in `suspended` for removal reporting.
    assert_eq!(suspended.len(), 1);
    assert_eq!(suspended[0].index, 2);

    // Case 3: Same slot conflict in `one_player` mode keeps `announced = true` and motion rates
    // because every controller maps to host slot 0.
    let mut suspended = vec![make_suspended("usb:045e:0b12", 0, [125, 250])];
    let slots = assign_restored_slots(&["usb:045e:0b12"], &mut suspended, &[0], true);
    assert_eq!(
        slots,
        vec![RestoredPadSlot { index: 1, announced: true, bt_audio_failed: false, motion_rates: [125, 250] }]
    );
}
