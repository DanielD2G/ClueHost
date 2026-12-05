//! Native full-screen couch-readable host pairing PIN prompt, navigable by
//! keyboard, touch/mouse, and connected XInput gamepads.
//!
//! Only opened for LAN requests when opt-in `pairing_pin_popup` is enabled and no
//! stream is active (enforced by [`butterpollo_session::pairing_popup::should_show_popup`]).

use butterpollo_session::pairing_popup::{
    Direction, PinPopupState, PopupFocus, PopupInput, PopupOutcome, decode_xinput,
};
use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

/// Timer polling connected XInput gamepads (~30 Hz) and auto-dismiss countdown.
const POLL_TIMER_ID: usize = 1;
const POLL_INTERVAL_MS: u32 = 33;
/// Posted externally when the request expires, is answered in the console, or a stream starts.
const WM_DISMISS_POPUP: u32 = WM_APP + 21;

// 7.0 dark media palette (GDI COLORREF is 0x00BBGGRR).
const BG_BACKDROP: u32 = 0x0012_0D0B; // #0b0d12
const BG_CARD: u32 = 0x0021_1814; // #141821
const BG_BUTTON: u32 = 0x002E_241F; // #1f242e
const BG_BUTTON_FOCUS: u32 = 0x0042_12C4; // #c41242 (Rubylight brand accent)
const BG_APPROVE: u32 = 0x0052_8C28; // #288c52
const BG_APPROVE_DISABLED: u32 = 0x0026_211D; // muted
const BG_DENY: u32 = 0x0033_2438; // subtle danger
const BORDER_SUBTLE: u32 = 0x0044_3932;
const BORDER_FOCUS: u32 = 0x0082_5DF4; // #f45d82
const TEXT_PRIMARY: u32 = 0x00F6_F1EE; // #eef1f6
const TEXT_MUTED: u32 = 0x00B8_AAB0;

/// Active popup handle so callers can dismiss it when a request ends or a stream starts.
struct ActiveWindow {
    request_id: String,
    hwnd: isize,
}

static ACTIVE: Mutex<Option<ActiveWindow>> = Mutex::new(None);

/// Pixel rectangle for one interactive control on the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlRect {
    pub focus: PopupFocus,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ControlRect {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
    fn as_win_rect(self) -> RECT {
        RECT {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }
}

/// Pure centered card + keypad layout computed for any screen resolution.
#[derive(Clone, Debug)]
pub struct PromptLayout {
    pub card: RECT,
    pub pin_slots: [RECT; 4],
    pub controls: Vec<ControlRect>,
    pub title_rect: RECT,
    pub subtitle_rect: RECT,
    pub hint_rect: RECT,
}

impl PromptLayout {
    pub fn compute(screen_w: i32, screen_h: i32) -> Self {
        let card_w = (screen_w * 42 / 100)
            .clamp(440, 620)
            .min(screen_w - 32)
            .max(320);
        let card_h = (screen_h * 76 / 100)
            .clamp(540, 680)
            .min(screen_h - 32)
            .max(460);
        let cx = (screen_w - card_w) / 2;
        let cy = (screen_h - card_h) / 2;
        let pad = 32;
        let inner_w = card_w - pad * 2;

        let title_rect = RECT {
            left: cx + pad,
            top: cy + 28,
            right: cx + card_w - pad,
            bottom: cy + 72,
        };
        let subtitle_rect = RECT {
            left: cx + pad,
            top: cy + 74,
            right: cx + card_w - pad,
            bottom: cy + 124,
        };

        // 4 large PIN digit boxes centered horizontally
        let slot_gap = 16;
        let slot_w = ((inner_w - slot_gap * 3) / 4).clamp(56, 96);
        let slot_h = 74;
        let slots_total_w = slot_w * 4 + slot_gap * 3;
        let slots_x = cx + (card_w - slots_total_w) / 2;
        let slots_y = cy + 136;
        let pin_slots = std::array::from_fn(|i| {
            let x = slots_x + (i as i32) * (slot_w + slot_gap);
            RECT {
                left: x,
                top: slots_y,
                right: x + slot_w,
                bottom: slots_y + slot_h,
            }
        });

        // 4x3 touch-friendly keypad (>= 56 px tall) + 2-column action row
        let grid_top = slots_y + slot_h + 24;
        let gap = 12;
        let cols = 3;
        let btn_w = (inner_w - gap * (cols - 1)) / cols;
        let btn_h = ((card_h - (grid_top - cy) - 72 - gap * 4) / 5).clamp(48, 66);

        let rows: [[PopupFocus; 3]; 4] = [
            [
                PopupFocus::Keypad(1),
                PopupFocus::Keypad(2),
                PopupFocus::Keypad(3),
            ],
            [
                PopupFocus::Keypad(4),
                PopupFocus::Keypad(5),
                PopupFocus::Keypad(6),
            ],
            [
                PopupFocus::Keypad(7),
                PopupFocus::Keypad(8),
                PopupFocus::Keypad(9),
            ],
            [
                PopupFocus::Clear,
                PopupFocus::Keypad(0),
                PopupFocus::Backspace,
            ],
        ];
        let mut controls = Vec::with_capacity(14);
        for (r, row) in rows.iter().enumerate() {
            let top = grid_top + (r as i32) * (btn_h + gap);
            for (c, &focus) in row.iter().enumerate() {
                let left = cx + pad + (c as i32) * (btn_w + gap);
                controls.push(ControlRect {
                    focus,
                    left,
                    top,
                    right: left + btn_w,
                    bottom: top + btn_h,
                });
            }
        }
        let action_top = grid_top + 4 * (btn_h + gap) + 4;
        let action_w = (inner_w - gap) / 2;
        controls.push(ControlRect {
            focus: PopupFocus::Deny,
            left: cx + pad,
            top: action_top,
            right: cx + pad + action_w,
            bottom: action_top + btn_h,
        });
        controls.push(ControlRect {
            focus: PopupFocus::Approve,
            left: cx + pad + action_w + gap,
            top: action_top,
            right: cx + card_w - pad,
            bottom: action_top + btn_h,
        });

        let hint_rect = RECT {
            left: cx + pad,
            top: action_top + btn_h + 12,
            right: cx + card_w - pad,
            bottom: cy + card_h - 12,
        };

        Self {
            card: RECT {
                left: cx,
                top: cy,
                right: cx + card_w,
                bottom: cy + card_h,
            },
            pin_slots,
            controls,
            title_rect,
            subtitle_rect,
            hint_rect,
        }
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<PopupFocus> {
        self.controls
            .iter()
            .find(|c| c.contains(x, y))
            .map(|c| c.focus)
    }
}

/// Label rendered inside each control button.
pub fn control_label(focus: PopupFocus) -> &'static str {
    match focus {
        PopupFocus::Keypad(0) => "0",
        PopupFocus::Keypad(1) => "1",
        PopupFocus::Keypad(2) => "2",
        PopupFocus::Keypad(3) => "3",
        PopupFocus::Keypad(4) => "4",
        PopupFocus::Keypad(5) => "5",
        PopupFocus::Keypad(6) => "6",
        PopupFocus::Keypad(7) => "7",
        PopupFocus::Keypad(8) => "8",
        PopupFocus::Keypad(9) => "9",
        PopupFocus::Keypad(_) => "",
        PopupFocus::Clear => "Clear",
        PopupFocus::Backspace => "Back",
        PopupFocus::Deny => "Deny",
        PopupFocus::Approve => "Approve",
    }
}

/// Dynamically loaded XInput poller (loaded only while the popup is open).
#[repr(C)]
#[derive(Default)]
struct XInputGamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
}

#[repr(C)]
#[derive(Default)]
struct XInputState {
    packet_number: u32,
    gamepad: XInputGamepad,
}

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

struct GamepadPoller {
    _lib: libloading::Library,
    get_state: XInputGetStateFn,
    prev_buttons: [u16; 4],
    prev_stick: [Option<Direction>; 4],
}

impl GamepadPoller {
    fn try_load() -> Option<Self> {
        let mut system = std::path::PathBuf::from(
            std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
        );
        system.push("System32");
        let lib = ["xinput1_4.dll", "xinput9_1_0.dll"]
            .into_iter()
            .find_map(|dll| {
                let path = system.join(dll);
                // SAFETY: Loading a standard System32 XInput DLL by full path.
                unsafe { libloading::Library::new(path).ok() }
            })?;
        // SAFETY: `XInputGetState` has the exact C ABI signature `(u32, *mut XInputState) -> u32`.
        let get_state: XInputGetStateFn = unsafe {
            let sym: libloading::Symbol<'_, XInputGetStateFn> =
                lib.get(b"XInputGetState\0").ok()?;
            *sym
        };
        let mut poller = Self {
            _lib: lib,
            get_state,
            prev_buttons: [0; 4],
            prev_stick: [None; 4],
        };
        // Seed initial button state so buttons held before popup opened don't fire immediately.
        for slot in 0..4u32 {
            let mut st = XInputState::default();
            // SAFETY: `slot < 4` and `st` is valid initialized storage for `XInputGetState`.
            if unsafe { (poller.get_state)(slot, &mut st) } == 0 {
                poller.prev_buttons[slot as usize] = st.gamepad.buttons;
            }
        }
        Some(poller)
    }

    fn poll(&mut self, has_digits: bool) -> Vec<PopupInput> {
        let mut out = Vec::new();
        for slot in 0..4u32 {
            let mut st = XInputState::default();
            // SAFETY: `slot < 4` and `st` is valid initialized storage for `XInputGetState`.
            let rc = unsafe { (self.get_state)(slot, &mut st) };
            let idx = slot as usize;
            if rc != 0 {
                self.prev_buttons[idx] = 0;
                self.prev_stick[idx] = None;
                continue;
            }
            let (events, next_stick) = decode_xinput(
                self.prev_buttons[idx],
                st.gamepad.buttons,
                st.gamepad.thumb_lx,
                st.gamepad.thumb_ly,
                self.prev_stick[idx],
                has_digits,
            );
            self.prev_buttons[idx] = st.gamepad.buttons;
            self.prev_stick[idx] = next_stick;
            out.extend(events);
        }
        out
    }
}

struct WindowState {
    model: PinPopupState,
    layout: PromptLayout,
    gamepad: Option<GamepadPoller>,
    on_done: Option<Box<dyn FnOnce(PopupOutcome) + Send>>,
}

impl WindowState {
    fn dispatch(&mut self, hwnd: HWND, input: PopupInput) {
        if let Some(outcome) = self.model.handle(input) {
            if let Some(cb) = self.on_done.take() {
                cb(outcome);
            }
            // SAFETY: `hwnd` is this popup's own window handle on the popup thread.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        } else {
            // SAFETY: `hwnd` is valid; requests repaint of the updated focus/digits.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }
}

/// Whether this process runs in an interactive user desktop session (not Session 0 SYSTEM).
pub fn interactive_session() -> bool {
    !crate::process::is_system()
}

/// Dismiss the active pairing PIN popup if it matches `request_id` (or unconditionally when `None`).
pub fn dismiss(request_id: Option<&str>) {
    let hwnd = {
        let active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        active.as_ref().and_then(|a| {
            if request_id.is_none_or(|id| id == a.request_id) {
                Some(a.hwnd)
            } else {
                None
            }
        })
    };
    if let Some(hwnd) = hwnd {
        // SAFETY: `WM_DISMISS_POPUP` carries no pointers; if the window already closed, PostMessageW returns an error we ignore.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd as *mut _)),
                WM_DISMISS_POPUP,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// Spawn a non-blocking full-screen couch-readable pairing PIN prompt on its own UI thread.
/// Any existing popup is dismissed first so only one prompt is ever active.
pub fn show(
    request_id: String,
    device_name: String,
    source: String,
    timeout: Duration,
    on_done: impl FnOnce(PopupOutcome) + Send + 'static,
) {
    if !interactive_session() {
        return;
    }
    dismiss(None);
    let cb: Box<dyn FnOnce(PopupOutcome) + Send> = Box::new(on_done);
    let spawn = thread::Builder::new()
        .name("pairing-popup".into())
        .spawn(move || {
            run_popup_window(request_id, device_name, source, timeout, cb);
        });
    if let Err(error) = spawn {
        tracing::warn!(%error, "could not start pairing PIN popup thread");
    }
}

fn run_popup_window(
    request_id: String,
    device_name: String,
    source: String,
    timeout: Duration,
    on_done: Box<dyn FnOnce(PopupOutcome) + Send>,
) {
    let class_name = w!("RubylightPairingPinPopup");
    // SAFETY: All Win32 handles, class registration, and boxed `WindowState` live on this
    // dedicated thread until `DestroyWindow` and `WM_NCDESTROY` complete.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(module.0),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(640);
        let screen_h = GetSystemMetrics(SM_CYSCREEN).max(480);
        let layout = PromptLayout::compute(screen_w, screen_h);
        let mut state = Box::new(WindowState {
            model: PinPopupState::new(
                request_id.clone(),
                device_name,
                source,
                Instant::now(),
                timeout,
            ),
            layout,
            gamepad: GamepadPoller::try_load(),
            on_done: Some(on_done),
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("Rubylight Pairing PIN"),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            screen_w,
            screen_h,
            None,
            None,
            Some(HINSTANCE(module.0)),
            Some((&mut *state as *mut WindowState).cast()),
        ) else {
            return;
        };

        {
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            *active = Some(ActiveWindow {
                request_id: request_id.clone(),
                hwnd: hwnd.0 as isize,
            });
        }

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), POLL_TIMER_ID, POLL_INTERVAL_MS, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        {
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            if active.as_ref().is_some_and(|a| a.hwnd == hwnd.0 as isize) {
                *active = None;
            }
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if let Some(cb) = state.on_done.take() {
            cb(PopupOutcome::Cancelled);
        }
        drop(state);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: `WindowState` pointer is installed during `WM_NCCREATE`, stays valid until
    // `WM_DESTROY` exits the message loop, and is cleared before `state` drops.
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return LRESULT(1);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;
        match msg {
            WM_DISMISS_POPUP => {
                state.dispatch(hwnd, PopupInput::ExternalCancel);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == POLL_TIMER_ID => {
                let has_digits = !state.model.is_empty();
                let events = state
                    .gamepad
                    .as_mut()
                    .map(|g| g.poll(has_digits))
                    .unwrap_or_default();
                for ev in events {
                    state.dispatch(hwnd, ev);
                    if state.model.outcome.is_some() {
                        return LRESULT(0);
                    }
                }
                state.dispatch(hwnd, PopupInput::Tick(Instant::now()));
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let input = match vk {
                    0x30..=0x39 => Some(PopupInput::Digit((vk - 0x30) as u8)),
                    0x60..=0x69 => Some(PopupInput::Digit((vk - 0x60) as u8)),
                    0x08 => Some(PopupInput::Backspace), // VK_BACK
                    0x2E => Some(PopupInput::Clear),     // VK_DELETE
                    0x1B => Some(PopupInput::Cancel),    // VK_ESCAPE
                    0x0D => Some(
                        if state.model.pin_string().is_some()
                            && state.model.focus != PopupFocus::Deny
                        {
                            PopupInput::Submit
                        } else {
                            PopupInput::Activate
                        },
                    ), // VK_RETURN
                    0x20 => Some(PopupInput::Activate),  // VK_SPACE
                    0x25 => Some(PopupInput::Move(Direction::Left)),
                    0x26 => Some(PopupInput::Move(Direction::Up)),
                    0x27 => Some(PopupInput::Move(Direction::Right)),
                    0x28 => Some(PopupInput::Move(Direction::Down)),
                    _ => None,
                };
                if let Some(input) = input {
                    state.dispatch(hwnd, input);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(target) = state.layout.hit_test(x, y) {
                    state.dispatch(hwnd, PopupInput::Tap(target));
                }
                LRESULT(0)
            }
            WM_PAINT => {
                paint(hwnd, state);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = KillTimer(Some(hwnd), POLL_TIMER_ID);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe fn draw_centered_text(hdc: HDC, text: &str, mut rect: RECT, color: u32, font: HFONT) {
    // SAFETY: Caller provides a live paint `HDC` and `HFONT`.
    unsafe {
        let prev = SelectObject(hdc, HGDIOBJ(font.0));
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(color));
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let _ = DrawTextW(
            hdc,
            &mut wide,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        SelectObject(hdc, prev);
    }
}

unsafe fn make_font(height: i32, weight: i32) -> HFONT {
    // SAFETY: Standard GDI font creation with static face name.
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    }
}

unsafe fn fill_box(hdc: HDC, rect: RECT, fill: u32, border: u32, thick_border: bool) {
    // SAFETY: Caller provides a live paint `HDC`; created brushes are deleted before returning.
    unsafe {
        let fill_brush = CreateSolidBrush(COLORREF(fill));
        FillRect(hdc, &rect, fill_brush);
        let _ = DeleteObject(HGDIOBJ(fill_brush.0));

        let border_brush = CreateSolidBrush(COLORREF(border));
        FrameRect(hdc, &rect, border_brush);
        if thick_border {
            let inner = RECT {
                left: rect.left + 1,
                top: rect.top + 1,
                right: rect.right - 1,
                bottom: rect.bottom - 1,
            };
            FrameRect(hdc, &inner, border_brush);
        }
        let _ = DeleteObject(HGDIOBJ(border_brush.0));
    }
}

unsafe fn paint(hwnd: HWND, state: &WindowState) {
    // SAFETY: Standard `BeginPaint`/`EndPaint` pair on the popup window; all GDI objects are freed before returning.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);

        let bg = CreateSolidBrush(COLORREF(BG_BACKDROP));
        FillRect(hdc, &client, bg);
        let _ = DeleteObject(HGDIOBJ(bg.0));

        fill_box(hdc, state.layout.card, BG_CARD, BORDER_SUBTLE, false);

        let title_font = make_font(-30, 700);
        let sub_font = make_font(-18, 400);
        let digit_font = make_font(-38, 700);
        let btn_font = make_font(-22, 600);
        let hint_font = make_font(-15, 400);

        draw_centered_text(
            hdc,
            "Pairing PIN Request",
            state.layout.title_rect,
            TEXT_PRIMARY,
            title_font,
        );
        let sub = format!(
            "{} ({}) — {}s",
            state.model.device_name,
            state.model.source,
            state.model.remaining_seconds(Instant::now())
        );
        draw_centered_text(hdc, &sub, state.layout.subtitle_rect, TEXT_MUTED, sub_font);

        for (i, &slot) in state.layout.pin_slots.iter().enumerate() {
            let filled = state.model.digits[i].is_some();
            fill_box(
                hdc,
                slot,
                BG_BUTTON,
                if filled { BORDER_FOCUS } else { BORDER_SUBTLE },
                filled,
            );
            let ch = state.model.digits[i]
                .map(|d| d.to_string())
                .unwrap_or_else(|| "•".into());
            draw_centered_text(
                hdc,
                &ch,
                slot,
                if filled { TEXT_PRIMARY } else { TEXT_MUTED },
                digit_font,
            );
        }

        let ready = state.model.pin_string().is_some();
        for ctrl in &state.layout.controls {
            let focused = ctrl.focus == state.model.focus;
            let fill = match ctrl.focus {
                PopupFocus::Approve if !ready => BG_APPROVE_DISABLED,
                PopupFocus::Approve if focused => BG_BUTTON_FOCUS,
                PopupFocus::Approve => BG_APPROVE,
                PopupFocus::Deny if focused => BG_BUTTON_FOCUS,
                PopupFocus::Deny => BG_DENY,
                _ if focused => BG_BUTTON_FOCUS,
                _ => BG_BUTTON,
            };
            let border = if focused { BORDER_FOCUS } else { BORDER_SUBTLE };
            let text_color = if ctrl.focus == PopupFocus::Approve && !ready {
                TEXT_MUTED
            } else {
                TEXT_PRIMARY
            };
            fill_box(hdc, ctrl.as_win_rect(), fill, border, focused);
            draw_centered_text(
                hdc,
                control_label(ctrl.focus),
                ctrl.as_win_rect(),
                text_color,
                btn_font,
            );
        }

        draw_centered_text(
            hdc,
            "Type 4 digits or use D-Pad / Arrows + A / Enter · B / Esc to cancel",
            state.layout.hint_rect,
            TEXT_MUTED,
            hint_font,
        );

        for font in [title_font, sub_font, digit_font, btn_font, hint_font] {
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_layout_produces_non_overlapping_touch_sized_controls() {
        for (w, h) in [(1920, 1080), (1280, 720), (3840, 2160), (800, 600)] {
            let layout = PromptLayout::compute(w, h);
            assert_eq!(layout.controls.len(), 14);
            for ctrl in &layout.controls {
                assert!(ctrl.right - ctrl.left >= 60, "{w}x{h} width too small");
                assert!(ctrl.bottom - ctrl.top >= 48, "{w}x{h} touch height < 48px");
                let cx = (ctrl.left + ctrl.right) / 2;
                let cy = (ctrl.top + ctrl.bottom) / 2;
                assert_eq!(layout.hit_test(cx, cy), Some(ctrl.focus));
            }
            for i in 0..layout.controls.len() {
                for j in (i + 1)..layout.controls.len() {
                    let a = layout.controls[i];
                    let b = layout.controls[j];
                    let overlap = a.left < b.right
                        && a.right > b.left
                        && a.top < b.bottom
                        && a.bottom > b.top;
                    assert!(!overlap, "{w}x{h}: {:?} overlaps {:?}", a.focus, b.focus);
                }
            }
        }
    }
}
