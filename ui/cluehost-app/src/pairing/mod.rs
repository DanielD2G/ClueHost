//! The Pair page, a Steam game page: the 280 px library list on the left (THIS PC, a
//! PENDING request, the PAIRED devices) and the selection's page on the right.
//! - This PC: the hero (the PC and a tablet drawn from tokens, changing with the state), the
//!   play bar with "Pair a device" and the stat columns, the paired devices card (Rename,
//!   Unpair and ⋯ on every row, "Unpair all") and the "How to pair" and "This PC" cards.
//! - The request (selected by itself when it arrives): its hero, the 4 PIN boxes in the play
//!   bar with Pair and "Not now", and the device's name. It sends on the 4th digit.
//! - A paired device: its hero (the name, renamed in place), Rename and Unpair, its details.
//!
//! Right-click on a device opens the same menu as its "⋯". Unpairing ends in the coral
//! confirm popover.

pub mod model;

use crate::art::{self, Art, Tone};
use crate::keys::{self, DELETE_KEYS, ENTER_KEYS, ESC_KEYS, REFRESH_KEYS, RENAME_KEYS};
use crate::library::{
    self, add_button, at_point, below_left, below_right, body, btn, card, confirm, drow, drow_tile,
    eyebrow, filter_frame, group_header, hero, hero_sub, hero_title, ibtn, kbd, kv, list_column,
    menu, menu_head, menu_sep, mi, mono, note_card, notice, pair_popover, play, play_bar, row_meta,
    row_top, sel_pill, sh, stat, stats, status_chip, status_dot, steps, toast, tools, two_lines,
    BtnKind, ChipTone, HeroCopy, IbtnKind, Ink, Lead, ListRow, PlayTone, RowLook, GROUP_H, LIST_W,
    ROW_H,
};
use crate::motion::{menu_presence, rise};
use crate::selection::{Move, PairSel};
use crate::theme::Theme;
use crate::widgets::{icon, just_closed, Icon};
use cluehost_client::ClientHandle;
use cluehost_proto::{Client, ErrorBody};
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::*;
use gpui::{
    div, px, Animation, AnimationExt, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    Subscription, Window,
};
use model::*;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::{Duration, Instant};

fn test_var(name: &str) -> Option<String> {
    std::env::var_os("CLUEHOST_PIPE")
        .and_then(|_| std::env::var(name).ok())
        .filter(|v| !v.is_empty())
}

/// Test-only (with `CLUEHOST_PIPE` set): `1` closes the first request at once, as "Not
/// now" would, so the list shows it waiting under PENDING.
const TEST_DISMISS_ENV: &str = "CLUEHOST_TEST_DISMISS_REQUEST";
/// Test-only: select the device at this 1-based position once the list is in.
const TEST_SELECT_ENV: &str = "CLUEHOST_TEST_PAIR_SELECT";
/// Test-only: `1` opens the selection's context menu (at its list row).
pub const TEST_MENU_ENV: &str = "CLUEHOST_TEST_CONTEXT_MENU";
/// Test-only: `unpair` (the selected device), `unpairall` or `restart` opens that confirm.
const TEST_CONFIRM_ENV: &str = "CLUEHOST_TEST_CONFIRM";
/// Test-only: `1` renames the selected device in the hero.
const TEST_RENAME_ENV: &str = "CLUEHOST_TEST_RENAME";
/// Test-only: these digits are typed into the PIN.
const TEST_PIN_ENV: &str = "CLUEHOST_TEST_PIN";

/// How long a toast stays.
const TOAST_FOR: Duration = Duration::from_millis(2400);

pub const FILTER_PLACEHOLDER: &str = "Filter devices";
pub const THIS_PC: &str = "This PC";
pub const PENDING_GROUP: &str = "Pending";
pub const PAIRED_GROUP: &str = "Paired";
pub const REQUEST_ROW: &str = "Pairing request";
pub const WANTS_TO_PAIR: &str = "Wants to pair";
pub const PAIR_A_DEVICE: &str = "Pair a device";
pub const REVIEW_REQUEST: &str = "Review request";
pub const RETRY: &str = "Retry";
pub const NOT_CONNECTED: &str = "Not connected";
pub const NO_MATCH: &str = "No devices match";
pub const HOW_TO_PAIR: &str = "How to pair";
pub const RESTART_HOST: &str = "Restart host";
pub const VIEW_DETAILS: &str = "View details";

/// Where the request's PIN goes: the device's name for the host's list.
pub const REQUEST_DETAILS: &str = "Request details";

/// The page asks the window to come forward with the PIN focused, or to open Maintenance.
pub enum PairingEvent {
    WantsAttention,
    OpenMaintenance,
}

struct Rename {
    uuid: String,
    input: Entity<InputState>,
    _subscription: Subscription,
}

/// What a menu is about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MenuFor {
    Host,
    Request,
    Device(String),
}

/// Where a menu or a confirm opens: under a button of a card row, of the play bar, under
/// "Unpair all", or at the pointer.
#[derive(Debug, Clone, PartialEq)]
enum Spot {
    Row(String),
    PlayBar,
    UnpairAll,
    Point(Point<Pixels>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Ask {
    Unpair(String),
    UnpairAll,
    Restart,
}

/// Where the "Pair a device" popover opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PopAt {
    PlayBar,
    Foot,
}

pub struct PairingView {
    client: ClientHandle,
    model: PairingModel,
    pin: PinEntry,
    pin_focus: FocusHandle,
    /// Focus the PIN on the next render (the request's page wasn't mounted yet).
    focus_pin_on_render: bool,
    name: Entity<InputState>,
    /// The connected host's name and version; `None` offline.
    host: Option<SharedString>,
    version: Option<SharedString>,
    streaming: bool,
    filter: Entity<InputState>,
    collapsed: HashSet<&'static str>,
    rename: Option<Rename>,
    menu: Option<(MenuFor, Spot)>,
    menu_closed: Option<Instant>,
    ask: Option<(Ask, Spot)>,
    ask_closed: Option<Instant>,
    pair_pop: Option<PopAt>,
    pair_pop_closed: Option<Instant>,
    toast: Option<(SharedString, bool, u64)>,
    toast_seq: u64,
    selected: bool,
    test_dismiss: bool,
    test_select: Option<String>,
    /// The device `CLUEHOST_TEST_RENAME` renames, on the next render (it needs the window).
    test_rename: Option<String>,
    list_generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PairingEvent> for PairingView {}

impl PairingView {
    pub fn new(client: ClientHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(NAME_DEFAULT));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(FILTER_PLACEHOLDER));
        let subs = vec![
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change | InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }),
            cx.subscribe_in(&filter, window, |_, _, _: &InputEvent, _, cx| cx.notify()),
            // Animations start and stop with the window's activation.
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        ];
        let mut pin = PinEntry::default();
        if let Some(digits) = test_var(TEST_PIN_ENV) {
            pin.type_text(&digits);
        }
        PairingView {
            client,
            model: PairingModel::default(),
            pin,
            pin_focus: cx.focus_handle(),
            focus_pin_on_render: false,
            name,
            host: None,
            version: None,
            streaming: false,
            filter,
            collapsed: HashSet::new(),
            rename: None,
            menu: None,
            menu_closed: None,
            ask: None,
            ask_closed: None,
            pair_pop: None,
            pair_pop_closed: None,
            toast: None,
            toast_seq: 0,
            selected: false,
            test_dismiss: test_var(TEST_DISMISS_ENV).is_some_and(|v| v == "1"),
            test_select: test_var(TEST_SELECT_ENV),
            test_rename: None,
            list_generation: 0,
            _subscriptions: subs,
        }
    }

    /// A request is up (asking or waiting): the nav count, the host chip, the strip button.
    pub fn has_request(&self) -> bool {
        self.model.has_request()
    }

    /// Pipe connection changes: on connecting, ask for the pending request and the list.
    pub fn set_host(&mut self, host: Option<String>, version: Option<String>, cx: &mut Context<Self>) {
        let connected = host.is_some();
        self.host = host.map(SharedString::from);
        self.version = version.map(SharedString::from);
        self.model.set_connected(connected);
        if connected {
            self.refresh_pending(cx);
            self.refresh_clients(cx);
        } else {
            self.close_floating();
            self.rename = None;
            self.streaming = false;
        }
        cx.notify();
    }

    pub fn set_streaming(&mut self, streaming: bool, cx: &mut Context<Self>) {
        self.streaming = streaming;
        cx.notify();
    }

    pub fn on_host_event(&mut self, name: &str, _data: &Value, cx: &mut Context<Self>) {
        match name {
            "pairing.pin_required" => self.start_pending(cx),
            "clients.changed" => self.refresh_clients(cx),
            _ => {}
        }
    }

    /// Focuses the first PIN box. Called after the window shows.
    pub fn focus_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pin.set_active(0);
        self.focus_pin_on_render = true;
        window.focus(&self.pin_focus, cx);
        cx.notify();
    }

    pub fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.update(cx, |s, cx| s.focus(window, cx));
    }

    /// The strip's request button (or the request row): the PIN again.
    pub fn select_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select(PairSel::Request, window, cx);
    }

    /// The host chip: this PC.
    pub fn select_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select(PairSel::Host, window, cx);
    }

    fn select(&mut self, sel: PairSel, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.model.selection();
        self.model.select(sel.clone());
        if was != self.model.selection() {
            self.rename = None;
        }
        self.close_floating();
        if sel == PairSel::Request && self.model.selection() == PairSel::Request {
            self.pin.clear();
            self.focus_pin(window, cx);
        }
        cx.notify();
    }

    /// The arrows, Home and End move through the list.
    pub fn step(&mut self, mv: Move, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() || self.ask.is_some() || self.rename.is_some() {
            return;
        }
        let filter = self.filter_text(cx);
        let collapsed: Vec<&str> = self.collapsed.iter().copied().collect();
        if let Some(sel) = self.model.step(mv, &filter, &collapsed) {
            self.select(sel, window, cx);
        }
    }

    /// F5: ask the host again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.close_floating();
        if self.model.connected {
            self.refresh_pending(cx);
            self.refresh_clients(cx);
            self.show_toast("Refreshed", true, cx);
        } else {
            self.show_toast("Still not connected to the host", false, cx);
        }
    }

    /// F2: rename the device whose menu is open, else the selected one. A rename already open
    /// for it keeps its text.
    pub fn rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(uuid) = key_target(self.menu.as_ref().map(|(w, _)| w), &self.model.selection()) else {
            return;
        };
        if self.rename.as_ref().is_some_and(|r| r.uuid == uuid) {
            return;
        }
        self.start_rename(uuid, window, cx);
    }

    /// Del: unpair the device whose menu is open, else the selected one, after its confirm.
    pub fn remove_selected(&mut self, cx: &mut Context<Self>) {
        if !self.model.connected || self.rename.is_some() {
            return;
        }
        if let Some(uuid) = key_target(self.menu.as_ref().map(|(w, _)| w), &self.model.selection()) {
            if matches!(&self.ask, Some((Ask::Unpair(u), _)) if *u == uuid) {
                return;
            }
            self.close_floating();
            self.ask = Some((Ask::Unpair(uuid), Spot::PlayBar));
            cx.notify();
        }
    }

    /// Esc with nothing focused: a menu, a confirm, a popover, a rename, then the request.
    pub fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.menu.is_some() || self.ask.is_some() || self.pair_pop.is_some() {
            self.close_floating();
        } else if self.rename.is_some() {
            self.rename = None;
        } else if self.model.mode() == Mode::Stage {
            self.dismiss(cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn close_floating(&mut self) {
        self.menu = None;
        self.ask = None;
        self.pair_pop = None;
    }

    fn show_toast(&mut self, text: impl Into<SharedString>, ok: bool, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        let seq = self.toast_seq;
        self.toast = Some((text.into(), ok, seq));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_FOR).await;
            this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.2 == seq) {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// "Not now" or Esc: the protocol has no reject; the request waits under PENDING.
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        let success = self.model.is_success();
        self.model.dismiss();
        self.pin.clear();
        if !success {
            self.show_toast("Request dismissed", true, cx);
        }
        cx.notify();
    }

    fn start_pending(&mut self, cx: &mut Context<Self>) {
        if self.model.start_pending() {
            self.pin.clear();
            self.close_floating();
            self.rename = None;
            if std::mem::take(&mut self.test_dismiss) {
                self.model.dismiss();
                cx.notify();
                return;
            }
            cx.emit(PairingEvent::WantsAttention);
        }
        cx.notify();
    }

    fn refresh_pending(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("pairing.pending", json!({})).await;
            this.update(cx, |this, cx| match result {
                Ok(v) => match parse_pending(&v) {
                    Some(true) if !this.model.pending => this.start_pending(cx),
                    Some(false) => {
                        this.model.pending = false;
                        cx.notify();
                    }
                    _ => {}
                },
                Err(e) => log_error("pairing.pending", &e),
            })
            .ok();
        })
        .detach();
    }

    /// A menu, a confirm or a rename for a device that's no longer listed goes with it.
    fn drop_orphans(&mut self) {
        let ids: Vec<&str> = self.model.clients.iter().map(|c| c.uuid.as_str()).collect();
        if matches!(&self.menu, Some((MenuFor::Device(u), _)) if !ids.contains(&u.as_str())) {
            self.menu = None;
        }
        if matches!(&self.ask, Some((Ask::Unpair(u), _)) if !ids.contains(&u.as_str())) {
            self.ask = None;
        }
        if self.rename.as_ref().is_some_and(|r| !ids.contains(&r.uuid.as_str())) {
            self.rename = None;
        }
    }

    fn refresh_clients(&mut self, cx: &mut Context<Self>) {
        self.list_generation += 1;
        let generation = self.list_generation;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("clients.list", json!({})).await;
            this.update(cx, |this, cx| {
                if this.list_generation != generation {
                    return;
                }
                match result.map(|v| parse_clients(&v)) {
                    Ok(Some(clients)) => {
                        this.model.clients = clients;
                        this.drop_orphans();
                        this.apply_test_switches();
                        cx.notify();
                    }
                    Ok(None) => eprintln!("clients.list: unexpected response"),
                    Err(e) => log_error("clients.list", &e),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Test-only states that need a click, applied once the list is in.
    fn apply_test_switches(&mut self) {
        let Some(which) = self.test_select.take() else {
            return;
        };
        let index = which.parse::<usize>().unwrap_or(1).max(1) - 1;
        let Some(uuid) = self.model.clients.get(index).map(|c| c.uuid.clone()) else {
            return;
        };
        self.model.select(PairSel::Device(uuid.clone()));
        if test_var(TEST_RENAME_ENV).is_some_and(|v| v == "1") {
            self.test_rename = Some(uuid.clone());
        }
        if test_var(TEST_MENU_ENV).is_some() {
            let y = 88. + 50. + row_top(&self.row_heights(), self.row_index(&PairSel::Device(uuid.clone()))) + 30.;
            self.menu = Some((MenuFor::Device(uuid.clone()), Spot::Point(gpui::point(px(180.), px(y)))));
        }
        match test_var(TEST_CONFIRM_ENV).as_deref() {
            Some("unpair") => self.ask = Some((Ask::Unpair(uuid), Spot::PlayBar)),
            Some("unpairall") => self.ask = Some((Ask::UnpairAll, Spot::UnpairAll)),
            Some("restart") => self.ask = Some((Ask::Restart, Spot::PlayBar)),
            _ => {}
        }
    }

    fn name_value(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn can_submit(&self, cx: &App) -> bool {
        self.model.can_submit(&self.pin.value(), &self.name_value(cx))
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let name = self.name_value(cx);
        let args = json!({ "pin": self.pin.value(), "name": name });
        self.model.begin_submit();
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("pairing.submit_pin", args).await;
            this.update(cx, |this, cx| {
                // Success and failure both empty the boxes.
                this.pin.clear();
                if let Some(token) = this.model.on_submit_result(&result) {
                    this.refresh_clients(cx);
                    this.expire_success_later(token, cx);
                    this.show_toast(format!("{name} paired"), true, cx);
                }
                // A `pairing.pin_required` that came during the call was ignored: the host
                // says whether another request waits.
                this.refresh_pending(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn expire_success_later(&mut self, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SUCCESS_FLASH).await;
            this.update(cx, |this, cx| {
                if this.model.expire_success(token) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A list call (unpair, rename, unpair all): one at a time, never during a PIN submit.
    /// Returns whether it started.
    fn list_call(&mut self, cmd: &'static str, args: Value, done: Option<String>, cx: &mut Context<Self>) -> bool {
        if !self.model.begin_list_call() {
            return false;
        }
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call(cmd, args).await;
            this.update(cx, |this, cx| {
                if let Err(e) = &result {
                    log_error(cmd, e);
                }
                this.model.on_list_result(&result);
                match (&result, done) {
                    (Ok(_), Some(text)) => this.show_toast(text, true, cx),
                    (Err(e), _) => this.show_toast(error_text(&e.code), false, cx),
                    _ => {}
                }
                this.refresh_clients(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
        true
    }

    fn device(&self, uuid: &str) -> Option<&Client> {
        self.model.clients.iter().find(|c| c.uuid == uuid)
    }

    fn start_rename(&mut self, uuid: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.device(&uuid).map(|c| c.name.clone()) else {
            return;
        };
        if !self.model.connected {
            return;
        }
        self.close_floating();
        self.model.select(PairSel::Device(uuid.clone()));
        let input = cx.new(|cx| InputState::new(window, cx).default_value(current));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } => this.commit_rename(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.rename = Some(Rename {
            uuid,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// An invalid name keeps the field open.
    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        let name = rename.input.read(cx).value().trim().to_owned();
        if !rename_can_commit(&name) {
            return;
        }
        let uuid = rename.uuid.clone();
        if self.device(&uuid).is_some_and(|c| c.name == name) {
            self.rename = None;
            cx.notify();
            return;
        }
        let args = json!({ "uuid": uuid, "name": name });
        if !self.list_call("clients.rename", args, Some(format!("Renamed to {name}")), cx) {
            return; // another call is on its way: keep editing
        }
        self.rename = None;
        // Shown at once; if it fails, the list is asked for again.
        if let Some(client) = self.model.clients.iter_mut().find(|c| c.uuid == uuid) {
            client.name = name;
        }
        cx.notify();
    }

    fn open_menu(&mut self, what: MenuFor, at: Spot, cx: &mut Context<Self>) {
        if just_closed(&mut self.menu_closed) && !matches!(at, Spot::Point(_)) {
            return;
        }
        let same = self.menu.as_ref().is_some_and(|(w, a)| *w == what && *a == at);
        self.close_floating();
        if !same {
            self.menu = Some((what, at));
        }
        cx.notify();
    }

    fn ask(&mut self, ask: Ask, at: Spot, cx: &mut Context<Self>) {
        if just_closed(&mut self.ask_closed) {
            return;
        }
        self.close_floating();
        self.ask = Some((ask, at));
        cx.notify();
    }

    fn confirm_ask(&mut self, cx: &mut Context<Self>) {
        let Some((ask, _)) = self.ask.clone() else { return };
        let started = match &ask {
            Ask::Unpair(uuid) => {
                let name = self.device(uuid).map(|c| c.name.clone()).unwrap_or_default();
                self.list_call("clients.unpair", json!({ "uuid": uuid }), Some(format!("{name} unpaired")), cx)
            }
            Ask::UnpairAll => {
                let n = self.model.clients.len();
                let text = if n == 1 { "1 device unpaired".to_owned() } else { format!("{n} devices unpaired") };
                self.list_call("clients.unpair_all", json!({}), Some(text), cx)
            }
            Ask::Restart => {
                let client = self.client.clone();
                cx.spawn(async move |_, _| {
                    if let Err(e) = client.call("host.restart", json!({})).await {
                        log_error("host.restart", &e);
                    }
                })
                .detach();
                self.show_toast("Host restarting", true, cx);
                true
            }
        };
        if started {
            self.ask = None;
        }
        cx.notify();
    }

    fn on_pin_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.model.busy || self.model.is_success() {
            return;
        }
        let ks = &event.keystroke;
        let m = &ks.modifiers;
        let mut complete = false;
        if (m.control || m.platform) && ks.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                self.pin.paste(&text);
                complete = self.pin.is_complete();
            }
        } else {
            match ks.key.as_str() {
                "backspace" => {
                    self.pin.backspace();
                    self.model.on_typing();
                }
                "left" => self.pin.move_left(),
                "right" => self.pin.move_right(),
                "enter" => self.submit(cx),
                "escape" => self.dismiss(cx),
                _ if !(m.control || m.alt || m.platform) => {
                    // `key_char` is what was typed; without it, `key` counts only if it's one
                    // character.
                    let typed = match &ks.key_char {
                        Some(c) => c.as_str(),
                        None if ks.key.chars().count() == 1 => ks.key.as_str(),
                        None => return,
                    };
                    let mut chars = typed.chars();
                    let (Some(c), None) = (chars.next(), chars.next()) else {
                        return;
                    };
                    if !c.is_ascii_digit() {
                        return; // not Tab, not letters: they go on their way
                    }
                    complete = self.pin.push(c);
                    self.model.on_typing();
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        if complete && self.model.should_auto_submit(&self.pin.value(), &self.name_value(cx)) {
            self.submit(cx);
        }
        cx.notify();
    }

    /// Leaving the page closes its menus and popovers (a request can switch pages without a
    /// click).
    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        self.selected = selected;
        if !selected && (self.menu.is_some() || self.ask.is_some() || self.pair_pop.is_some()) {
            self.close_floating();
            cx.notify();
        }
    }

    // ---------- List ----------

    fn filter_text(&self, cx: &App) -> String {
        self.filter.read(cx).value().trim().to_lowercase()
    }

    fn shown_devices(&self, cx: &App) -> Vec<&Client> {
        let f = self.filter_text(cx);
        self.model.shown_clients(&f)
    }

    /// Heights of the list's items in order (group headers and rows), for the pill.
    fn row_heights(&self) -> Vec<f32> {
        let mut h = vec![GROUP_H];
        if !self.collapsed.contains("pc") {
            h.push(ROW_H);
        }
        if self.model.has_request() {
            h.push(GROUP_H);
            if !self.collapsed.contains("pend") {
                h.push(ROW_H);
            }
        }
        h.push(GROUP_H);
        h
    }

    /// The item index of a row (counting group headers), for the pill.
    fn row_index(&self, sel: &PairSel) -> usize {
        let mut i = 1;
        match sel {
            PairSel::Host => 1,
            PairSel::Request => 3,
            PairSel::Device(uuid) => {
                if !self.collapsed.contains("pc") {
                    i += 1;
                }
                if self.model.has_request() {
                    i += 1;
                    if !self.collapsed.contains("pend") {
                        i += 1;
                    }
                }
                i += 1; // the PAIRED header
                i + self.model.clients.iter().position(|c| c.uuid == *uuid).unwrap_or(0)
            }
        }
    }

    fn toggle_group(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(id) {
            self.collapsed.insert(id);
        }
        cx.notify();
    }

    fn render_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sel = self.model.selection();
        let connected = self.model.connected;
        let offline = !connected;
        let mut items: Vec<AnyElement> = Vec::new();
        let mut heights: Vec<f32> = Vec::new();
        let mut pill: Option<f32> = None;
        let mark = |heights: &Vec<f32>, pill: &mut Option<f32>| *pill = Some(row_top(heights, heights.len()));

        let pc_open = !self.collapsed.contains("pc");
        items.push(
            group_header("grp-pc", THIS_PC, 1, pc_open, false, cx.listener(|t, _, _, cx| t.toggle_group("pc", cx)), window, cx)
                .into_any_element(),
        );
        heights.push(GROUP_H);
        if pc_open {
            if sel == PairSel::Host {
                mark(&heights, &mut pill);
            }
            let (meta, meta_color, dot) = if offline {
                ("Offline", Theme::ERROR, Theme::ERROR)
            } else if self.streaming {
                ("Streaming", Theme::GOOD, Theme::GOOD)
            } else {
                ("Ready", Theme::GOOD, Theme::GOOD)
            };
            let name = self.host.clone().unwrap_or_else(|| THIS_PC.into());
            items.push(
                ListRow {
                    id: "row-pc".into(),
                    lead: Lead::Tile { glyph: Icon::Monitor, dot: Some(dot) },
                    name,
                    meta: Some(row_meta(meta, meta_color)),
                    selected: sel == PairSel::Host,
                    dim: false,
                    look: RowLook::Normal,
                }
                .render(window, cx)
                .on_click(cx.listener(|t, _, w, cx| t.select(PairSel::Host, w, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(|t, e: &MouseDownEvent, _, cx| {
                    t.open_menu(MenuFor::Host, Spot::Point(e.position), cx)
                }))
                .into_any_element(),
            );
            heights.push(ROW_H);
        }
        if self.model.has_request() {
            let open = !self.collapsed.contains("pend");
            items.push(
                group_header("grp-pend", PENDING_GROUP, 1, open, true, cx.listener(|t, _, _, cx| t.toggle_group("pend", cx)), window, cx)
                    .into_any_element(),
            );
            heights.push(GROUP_H);
            if open {
                if sel == PairSel::Request {
                    mark(&heights, &mut pill);
                }
                items.push(
                    ListRow {
                        id: "row-req".into(),
                        lead: Lead::Tile { glyph: Icon::Tablet, dot: None },
                        name: REQUEST_ROW.into(),
                        meta: Some(row_meta(WANTS_TO_PAIR, Theme::WARNING)),
                        selected: sel == PairSel::Request,
                        dim: false,
                        look: RowLook::Pending,
                    }
                    .render(window, cx)
                    .on_click(cx.listener(|t, _, w, cx| t.select(PairSel::Request, w, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(|t, e: &MouseDownEvent, _, cx| {
                        t.open_menu(MenuFor::Request, Spot::Point(e.position), cx)
                    }))
                    .into_any_element(),
                );
                heights.push(ROW_H);
            }
        }
        let shown: Vec<Client> = self.shown_devices(cx).into_iter().cloned().collect();
        let open = !self.collapsed.contains("paired");
        items.push(
            group_header("grp-paired", PAIRED_GROUP, self.model.clients.len(), open, false, cx.listener(|t, _, _, cx| t.toggle_group("paired", cx)), window, cx)
                .into_any_element(),
        );
        heights.push(GROUP_H);
        if open {
            for c in &shown {
                let this = PairSel::Device(c.uuid.clone());
                if sel == this {
                    mark(&heights, &mut pill);
                }
                let on = c.connected && connected;
                let (uuid, menu_uuid) = (c.uuid.clone(), c.uuid.clone());
                items.push(
                    ListRow {
                        id: SharedString::from(format!("row-{}", c.uuid)).into(),
                        lead: Lead::Tile { glyph: Icon::Tablet, dot: on.then_some(Theme::GOOD) },
                        name: c.name.clone().into(),
                        meta: Some(if on {
                            row_meta("Now", Theme::GOOD)
                        } else {
                            row_meta(if offline { "—" } else { "Offline" }, Theme::TEXT_DIM)
                        }),
                        selected: sel == this,
                        dim: offline,
                        look: RowLook::Normal,
                    }
                    .render(window, cx)
                    .on_click(cx.listener(move |t, _, w, cx| t.select(PairSel::Device(uuid.clone()), w, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, w, cx| {
                        // As in Explorer: the row under the pointer is selected before its menu opens.
                        t.select(PairSel::Device(menu_uuid.clone()), w, cx);
                        t.open_menu(MenuFor::Device(menu_uuid.clone()), Spot::Point(e.position), cx)
                    }))
                    .into_any_element(),
                );
                heights.push(ROW_H);
            }
            if shown.is_empty() && !self.model.clients.is_empty() {
                items.push(
                    div()
                        .px(px(12.))
                        .py(px(10.))
                        .text_size(px(12.5))
                        .text_color(Theme::TEXT_DIM)
                        .child(format!("{NO_MATCH} \u{201c}{}\u{201d}", self.filter.read(cx).value().trim()))
                        .into_any_element(),
                );
            }
        }
        let focused = self.filter.read(cx).focus_handle(cx).is_focused(window);
        let head = filter_frame(focused)
            .id("dev-filter")
            .cursor_text()
            .on_click(cx.listener(|t, _, w, cx| t.focus_filter(w, cx)))
            .child(div().flex_1().min_w_0().child(Input::new(&self.filter).appearance(false)));
        let pill = sel_pill("dev-pill", pill, window, cx);
        let body = div()
            .id("dev-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .pt(px(4.))
                    .px(px(8.))
                    .pb(px(12.))
                    .children(pill)
                    .children(items),
            );
        let pop = self.render_pair_pop(PopAt::Foot, window, cx);
        let foot = div()
            .relative()
            .child(add_button("dev-add", PAIR_A_DEVICE, cx.listener(|t, _, _, cx| t.toggle_pair_pop(PopAt::Foot, cx)), window, cx))
            .children(pop.map(|el| {
                div().absolute().left(px(12.)).top_0().child(gpui::deferred(
                    gpui::anchored()
                        .anchor(gpui::Anchor::BottomLeft)
                        .snap_to_window_with_margin(px(8.))
                        .child(el),
                ))
            }));
        list_column(head, body, Some(foot.into_any_element()))
    }

    fn toggle_pair_pop(&mut self, at: PopAt, cx: &mut Context<Self>) {
        if just_closed(&mut self.pair_pop_closed) {
            return;
        }
        if !self.model.connected {
            self.show_toast("Not connected to the host", false, cx);
            return;
        }
        let open = self.pair_pop == Some(at);
        self.close_floating();
        if !open {
            self.pair_pop = Some(at);
        }
        cx.notify();
    }

    fn render_pair_pop(&self, at: PopAt, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = match at {
            PopAt::PlayBar => "pair-pop-play",
            PopAt::Foot => "pair-pop-foot",
        };
        let m = menu_presence(id, self.pair_pop == Some(at), window, cx);
        m.shown.then(|| {
            pair_popover(
                SharedString::from(format!("{id}-panel")),
                self.host.clone().unwrap_or_default(),
                m,
                {
                    let me = cx.weak_entity();
                    move |_, cx| {
                        me.update(cx, |t, cx| {
                            t.pair_pop = None;
                            cx.notify();
                        })
                        .ok();
                    }
                },
                cx.listener(|t, _, _, cx| {
                    t.pair_pop = None;
                    t.pair_pop_closed = Some(Instant::now());
                    cx.notify();
                }),
            )
            .into_any_element()
        })
    }

    // ---------- Menus and confirms ----------

    fn render_menu(&self, what: &MenuFor, window: &mut Window, cx: &mut Context<Self>, key: &str) -> Option<AnyElement> {
        let open = self.menu.as_ref().is_some_and(|(w, _)| w == what);
        let id = SharedString::from(format!("menu-{key}"));
        let m = menu_presence(id.clone(), open, window, cx);
        if !m.shown {
            return None;
        }
        let live = !m.closing;
        let connected = self.model.connected;
        let panel = menu(SharedString::from(format!("{id}-panel")), m).when(live, |d| {
            d.on_mouse_down_out(cx.listener(|t, _, _, cx| {
                t.menu = None;
                t.menu_closed = Some(Instant::now());
                cx.notify();
            }))
        });
        let panel = match what {
            MenuFor::Host => panel
                .child(menu_head(self.host.as_deref().unwrap_or(THIS_PC)))
                .child(mi("mh-refresh", Icon::Refresh, "Refresh", Some(REFRESH_KEYS), cx.listener(|t, _, _, cx| t.refresh(cx))).enabled(live))
                .child(menu_sep())
                .child(
                    mi("mh-restart", Icon::Power, RESTART_HOST, None, cx.listener(|t, _, _, cx| {
                        let at = match &t.menu {
                            Some((_, Spot::Point(p))) => Spot::Point(*p),
                            _ => Spot::PlayBar,
                        };
                        t.menu = None;
                        t.ask(Ask::Restart, at, cx);
                    }))
                    .danger()
                    .enabled(live && connected),
                ),
            MenuFor::Request => panel
                .child(menu_head(REQUEST_ROW))
                .child(mi("mr-pin", Icon::Link, "Enter PIN", Some(ENTER_KEYS), cx.listener(|t, _, w, cx| t.select(PairSel::Request, w, cx))).enabled(live))
                .child(menu_sep())
                .child(mi("mr-later", Icon::Close, LATER_BUTTON, Some(ESC_KEYS), cx.listener(|t, _, _, cx| {
                    t.menu = None;
                    if t.model.mode() == Mode::Stage {
                        t.dismiss(cx);
                    }
                    cx.notify();
                })).enabled(live)),
            MenuFor::Device(uuid) => {
                let name = self.device(uuid).map(|c| c.name.clone()).unwrap_or_default();
                let (u1, u2, u3) = (uuid.clone(), uuid.clone(), uuid.clone());
                panel
                    .child(menu_head(&name))
                    .child(mi("md-view", Icon::Info, VIEW_DETAILS, Some(ENTER_KEYS), cx.listener(move |t, _, w, cx| t.select(PairSel::Device(u1.clone()), w, cx))).enabled(live))
                    .child(mi("md-rename", Icon::Edit, RENAME, Some(RENAME_KEYS), cx.listener(move |t, _, w, cx| t.start_rename(u2.clone(), w, cx))).enabled(live && connected))
                    .child(menu_sep())
                    .child(
                        mi("md-unpair", Icon::LinkOff, UNPAIR, Some(DELETE_KEYS), cx.listener(move |t, _, _, cx| {
                            let at = match &t.menu {
                                Some((_, Spot::Point(p))) => Spot::Point(*p),
                                Some((_, s)) => s.clone(),
                                None => Spot::PlayBar,
                            };
                            t.menu = None;
                            t.ask(Ask::Unpair(u3.clone()), at, cx);
                        }))
                        .danger()
                        .enabled(live && connected),
                    )
            }
        };
        Some(panel.into_any_element())
    }

    fn render_ask(&self, window: &mut Window, cx: &mut Context<Self>, key: &str) -> Option<AnyElement> {
        let id = SharedString::from(format!("ask-{key}"));
        let open = self.ask.is_some();
        let m = menu_presence(id.clone(), open, window, cx);
        if !m.shown {
            return None;
        }
        let (ask, _) = self.ask.clone()?;
        let (title, body, action) = match &ask {
            Ask::Unpair(uuid) => {
                let name = self.device(uuid).map(|c| c.name.clone()).unwrap_or_default();
                (unpair_confirm(&name), UNPAIR_BODY.to_owned(), UNPAIR)
            }
            Ask::UnpairAll => (UNPAIR_ALL_TITLE.to_owned(), unpair_all_body(self.model.clients.len()), UNPAIR_ALL),
            Ask::Restart => ("Restart the host?".to_owned(), "Any stream will end.".to_owned(), "Restart"),
        };
        let enabled = self.model.connected && self.model.can_list_call();
        Some(
            confirm(
                SharedString::from(format!("{id}-panel")),
                title,
                body,
                action,
                enabled,
                m,
                {
                    let me = cx.weak_entity();
                    move |_, cx| {
                        me.update(cx, |t, cx| {
                            t.ask = None;
                            cx.notify();
                        })
                        .ok();
                    }
                },
                {
                    let me = cx.weak_entity();
                    move |_, cx| {
                        me.update(cx, |t, cx| t.confirm_ask(cx)).ok();
                    }
                },
                cx.listener(|t, _, _, cx| {
                    t.ask = None;
                    t.ask_closed = Some(Instant::now());
                    cx.notify();
                }),
                window,
                cx,
            )
            .into_any_element(),
        )
    }

    /// The menu and confirm that open at `spot`, anchored under its trigger.
    fn floating_at(&self, spot: &Spot, right: bool, window: &mut Window, cx: &mut Context<Self>, key: &str) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let place = |el: AnyElement| if right { below_right(el) } else { below_left(el) }.into_any_element();
        if let Some((what, at)) = self.menu.clone() {
            if at == *spot {
                if let Some(el) = self.render_menu(&what, window, cx, key) {
                    out.push(place(el));
                }
            }
        }
        if self.ask.as_ref().is_some_and(|(_, at)| at == spot) {
            if let Some(el) = self.render_ask(window, cx, key) {
                out.push(place(el));
            }
        }
        out
    }

    /// Menus and confirms at the pointer (right-click).
    fn floating_at_point(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if let Some((what, Spot::Point(p))) = self.menu.clone() {
            if let Some(el) = self.render_menu(&what, window, cx, "point") {
                out.push(at_point(p, el));
            }
        }
        if let Some((_, Spot::Point(p))) = self.ask.clone() {
            if let Some(el) = self.render_ask(window, cx, "point") {
                out.push(at_point(p, el));
            }
        }
        out
    }

    // ---------- Detail ----------

    fn detail_width(window: &Window) -> f32 {
        (f32::from(window.viewport_size().width) - LIST_W).max(320.)
    }

    fn render_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if std::mem::take(&mut self.focus_pin_on_render) {
            window.focus(&self.pin_focus, cx);
        }
        let width = Self::detail_width(window);
        let sel = self.model.selection();
        let content = match &sel {
            PairSel::Host => self.render_host(width, window, cx),
            PairSel::Request => self.render_request(width, window, cx),
            PairSel::Device(uuid) => match self.device(uuid).cloned() {
                Some(c) => self.render_device(&c, width, window, cx),
                None => self.render_host(width, window, cx),
            },
        };
        let key = match &sel {
            PairSel::Host => "host".to_owned(),
            PairSel::Request => "request".to_owned(),
            PairSel::Device(u) => format!("dev-{u}"),
        };
        div()
            .id(SharedString::from(format!("detail-{key}")))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(content)
            .into_any_element()
    }

    fn render_host(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let connected = self.model.connected;
        let waiting = self.model.has_waiting_request();
        let host = self.host.clone().unwrap_or_else(|| THIS_PC.into());
        let (tone, art, eb) = if !connected {
            (
                Tone::Err,
                Art::Offline,
                eyebrow(Some(icon(Icon::CloudOff, px(16.), Theme::ERROR).into_any_element()), "This PC · Offline", Ink::Err),
            )
        } else if waiting {
            (
                Tone::Warn,
                Art::Pending,
                eyebrow(Some(status_dot(Theme::WARNING, false).into_any_element()), "This PC · 1 pairing request", Ink::Warn),
            )
        } else if self.streaming {
            (
                Tone::Good,
                Art::Streaming,
                eyebrow(Some(status_dot(Theme::GOOD, true).into_any_element()), "This PC · Streaming", Ink::Good),
            )
        } else {
            (
                Tone::Accent,
                Art::Ready,
                eyebrow(Some(status_dot(Theme::GOOD, false).into_any_element()), "This PC · Ready", Ink::Acc),
            )
        };
        let title: SharedString = if connected { host.clone() } else { OFFLINE_TITLE.into() };
        let sub = if !connected {
            hero_sub(vec![(OFFLINE_BODY.into(), false)])
        } else if waiting {
            hero_sub(vec![("A device".into(), true), (" wants to pair. Select it to enter the PIN.".into(), false)])
        } else if self.streaming {
            hero_sub(vec![("Streaming to a paired device.".into(), false)])
        } else {
            div()
                .mt(px(10.))
                .max_w(px(560.))
                .text_size(px(14.5))
                .line_height(px(21.))
                .text_color(Theme::TEXT_DIM)
                .child(div().child(WAITING_TITLE))
                .child(div().child(WAITING_BODY))
        };
        let hero_el = hero(
            tone,
            Some(art::hero_art(art)),
            width,
            HeroCopy { eyebrow: eb, title: hero_title(title).into_any_element(), sub: Some(sub.into_any_element()) },
            if waiting { vec![request_pulse(window.is_window_active())] } else { Vec::new() },
        );

        // Play bar.
        let play_btn = if !connected {
            play("play-retry", RETRY, Icon::Refresh, cx.listener(|t, _, _, cx| t.refresh(cx)))
                .tip("Try to reach the host", Some(REFRESH_KEYS))
                .into_any_element()
        } else if waiting {
            play("play-review", REVIEW_REQUEST, Icon::Tablet, cx.listener(|t, _, w, cx| t.select(PairSel::Request, w, cx)))
                .tone(PlayTone::Warn)
                .into_any_element()
        } else {
            play("play-pair", PAIR_A_DEVICE, Icon::Link, cx.listener(|t, _, _, cx| t.toggle_pair_pop(PopAt::PlayBar, cx)))
                .tip("Show how to pair a tablet", None)
                .into_any_element()
        };
        let pop = self.render_pair_pop(PopAt::PlayBar, window, cx);
        let n = self.model.clients.len();
        let live = self.model.clients.iter().filter(|c| c.connected).count();
        let stream_value: AnyElement = if self.streaming && connected {
            div().flex().items_center().gap(px(7.)).child(status_dot(Theme::GOOD, true)).child("Streaming").into_any_element()
        } else {
            div().child(if connected { "Not streaming" } else { "Unknown" }).into_any_element()
        };
        let dash = |s: String| if connected { s } else { "—".to_owned() };
        let stat_items = vec![
            stat("Paired devices", dash(n.to_string()), !connected),
            stat("Connected", dash(live.to_string()), !connected),
            stat("Stream", stream_value, !(self.streaming && connected)),
            stat("Version", self.version.clone().map(|v| v.to_string()).unwrap_or_else(|| "—".into()), !connected),
        ];
        let more_spot = Spot::PlayBar;
        let more_open = matches!(&self.menu, Some((MenuFor::Host, Spot::PlayBar)));
        let floating = self.floating_at(&more_spot, false, window, cx, "host-tools");
        let bar = play_bar()
            .child(div().relative().child(play_btn).children(pop.map(|el| below_left(el).into_any_element())))
            .child(stats(stat_items))
            .child(
                tools()
                    .child(ibtn("host-refresh", Icon::Refresh, "Refresh", cx.listener(|t, _, _, cx| t.refresh(cx))).keys(REFRESH_KEYS))
                    .child(
                        div()
                            .relative()
                            .child(
                                ibtn("host-more", Icon::More, MORE, cx.listener(|t, _, _, cx| t.open_menu(MenuFor::Host, Spot::PlayBar, cx)))
                                    .pressed(more_open),
                            )
                            .children(floating),
                    ),
            );

        // Body.
        let mut main: Vec<AnyElement> = Vec::new();
        if !connected {
            main.push(
                notice(
                    "The ClueHost service is not responding",
                    "Paired devices are kept. They will show up again once the service is back. Open Maintenance to restart the host or read the logs.",
                    Some(
                        btn("open-maintenance", "Maintenance", cx.listener(|_, _, _, cx| cx.emit(PairingEvent::OpenMaintenance)))
                            .icon(Icon::Build)
                            .into_any_element(),
                    ),
                )
                .into_any_element(),
            );
        }
        // Offline, what's under the notice is out of date: it fades, as the mockup's.
        let faded = |el: AnyElement| -> AnyElement {
            if connected { el } else { div().opacity(Theme::DISABLED).child(el).into_any_element() }
        };
        main.push(faded(self.render_devices_card(window, cx)));
        let side: Vec<AnyElement> = vec![
            library::section(
                sh(HOW_TO_PAIR, None, None),
                steps(
                    vec![
                        (vec![("Install ".into(), false), ("Clue".into(), true), (" on the tablet and join the same network.".into(), false)], None),
                        (vec![("Open Clue and pick ".into(), false), (host.clone(), true), (".".into(), false)], None),
                        (vec![("Type the 4-digit PIN it shows here, then press".into(), false)], Some(ENTER_KEYS)),
                    ],
                    1,
                ),
            ),
            library::section(
                sh(THIS_PC, None, None),
                card()
                    .py(px(4.))
                    .child(kv(true, "Name", div().child(host.clone())))
                    .child(kv(false, "Version", div().child(self.version.clone().unwrap_or_else(|| "—".into()))))
                    .child(kv(
                        false,
                        "Stream",
                        div().child(if !connected { "Unknown" } else if self.streaming { "Streaming" } else { "Not streaming" }),
                    ))
                    .child(kv(
                        false,
                        "Pairing",
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(status_dot(
                                if !connected { Theme::ERROR } else if waiting { Theme::WARNING } else { Theme::GOOD },
                                false,
                            ))
                            .child(if !connected { "Unavailable" } else if waiting { "Request waiting" } else { "Open" }),
                    )),
            ),
        ];
        let side = side.into_iter().map(faded).collect();
        div()
            .flex()
            .flex_col()
            .child(hero_el)
            .child(bar)
            .child(rise("pair-body-host", 0, body(width, main, side)))
            .into_any_element()
    }

    fn render_devices_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let connected = self.model.connected;
        let n = self.model.clients.len();
        let ask_all = self.floating_at(&Spot::UnpairAll, true, window, cx, "unpair-all");
        let unpair_all = (n > 0).then(|| {
            div()
                .relative()
                .child(
                    btn("unpair-all", UNPAIR_ALL, cx.listener(|t, _, _, cx| t.ask(Ask::UnpairAll, Spot::UnpairAll, cx)))
                        .icon(Icon::LinkOff)
                        .kind(BtnKind::Danger)
                        .enabled(connected)
                        .into_any_element(),
                )
                .children(ask_all)
                .into_any_element()
        });
        let header = sh(PAIRED_LABEL, Some(n), unpair_all);
        if n == 0 {
            return library::section(
                header,
                card().items_center().py(px(28.)).gap(px(6.)).child(icon(Icon::Tablet, px(28.), Theme::TEXT_DIM)).child(
                    div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(EMPTY_LIST),
                ).child(div().text_size(px(13.)).text_color(Theme::TEXT_DIM).child(WAITING_BODY)),
            );
        }
        let sel = self.model.selection();
        let clients = self.model.clients.clone();
        let rows: Vec<AnyElement> = clients
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let on = c.connected && connected;
                let spot = Spot::Row(c.uuid.clone());
                let floating = self.floating_at(&spot, true, window, cx, &format!("row-{}", c.uuid));
                let more_open = matches!(&self.menu, Some((MenuFor::Device(u), Spot::Row(r))) if *u == c.uuid && *r == c.uuid);
                let (u_open, u_menu, u_ctx, u_ren, u_del) = (c.uuid.clone(), c.uuid.clone(), c.uuid.clone(), c.uuid.clone(), c.uuid.clone());
                let selected = sel == PairSel::Device(c.uuid.clone());
                drow(SharedString::from(format!("drow-{}", c.uuid)), i == 0, selected, window, cx)
                    .cursor_pointer()
                    .on_click(cx.listener(move |t, _, w, cx| t.select(PairSel::Device(u_open.clone()), w, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                        t.open_menu(MenuFor::Device(u_ctx.clone()), Spot::Point(e.position), cx)
                    }))
                    .child(drow_tile(Icon::Tablet, on))
                    .child(two_lines(c.name.clone(), Some(device_line(c).into())))
                    .child(if on {
                        status_chip(ChipTone::Good, true, CONNECTED_BADGE)
                    } else {
                        status_chip(ChipTone::Dim, false, if connected { NOT_CONNECTED } else { "Unknown" })
                    })
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(4.))
                            .when(!connected, |d| d.opacity(Theme::DISABLED))
                            .child(ibtn(SharedString::from(format!("ren-{}", c.uuid)), Icon::Edit, RENAME, cx.listener(move |t, _, w, cx| {
                                cx.stop_propagation();
                                t.start_rename(u_ren.clone(), w, cx)
                            })).keys(RENAME_KEYS).enabled(connected))
                            .child(ibtn(SharedString::from(format!("unp-{}", c.uuid)), Icon::LinkOff, UNPAIR, cx.listener(move |t, _, _, cx| {
                                cx.stop_propagation();
                                t.ask(Ask::Unpair(u_del.clone()), Spot::Row(u_del.clone()), cx)
                            })).keys(DELETE_KEYS).kind(IbtnKind::Danger).enabled(connected))
                            .child(ibtn(SharedString::from(format!("more-{}", c.uuid)), Icon::More, MORE, cx.listener(move |t, _, _, cx| {
                                cx.stop_propagation();
                                t.open_menu(MenuFor::Device(u_menu.clone()), Spot::Row(u_menu.clone()), cx)
                            })).pressed(more_open).enabled(connected))
                            .children(floating),
                    )
                    .into_any_element()
            })
            .collect();
        library::section(header, card().children(rows))
    }

    fn render_request(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let success = self.model.is_success();
        let host = self.host.clone().unwrap_or_default();
        let name = self.name_value(cx);
        let shown_name: SharedString = if name.is_empty() { NAME_DEFAULT.into() } else { name.clone().into() };
        let animate = self.model.should_animate(window.is_window_active());
        let (tone, eb, sub) = if success {
            (
                Tone::Good,
                eyebrow(Some(icon(Icon::Check, px(16.), Theme::GOOD).into_any_element()), "Paired", Ink::Good),
                hero_sub(vec![(PAIRED_OK.into(), false)]),
            )
        } else {
            (
                Tone::Warn,
                eyebrow(Some(status_dot(Theme::WARNING, false).into_any_element()), "Pairing request", Ink::Warn),
                hero_sub(vec![
                    ("wants to pair with ".into(), false),
                    (host.clone(), true),
                    (". Enter the PIN shown on the tablet.".into(), false),
                ]),
            )
        };
        let mut overlay = Vec::new();
        if !success {
            overlay.push(request_pulse(animate));
            overlay.extend(art_digits(&self.pin));
        }
        let hero_el = hero(
            tone,
            Some(art::hero_art(if success { Art::DeviceOn } else { Art::Pending })),
            width,
            HeroCopy { eyebrow: eb, title: hero_title(shown_name.clone()).into_any_element(), sub: Some(sub.into_any_element()) },
            overlay,
        );

        let can_submit = self.can_submit(cx);
        let line = self.model.stage_line(self.pin.is_complete(), name_is_valid(&name));
        let hint: AnyElement = match line {
            StageLine::Hint(_) => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child("Enter the PIN shown on the tablet")
                .child(div().flex().items_center().gap(px(6.)).child("Sends after the 4th digit, or press").child(kbd(ENTER_KEYS)))
                .into_any_element(),
            StageLine::Busy(t) => div().child(t).into_any_element(),
            StageLine::Alert(t) => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(Theme::ERROR)
                .child(icon(Icon::Warning, px(16.), Theme::ERROR))
                .child(div().max_w(px(320.)).child(t))
                .into_any_element(),
        };
        let bar = play_bar().min_h(px(88.)).when(!success, |d| {
            d.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(18.))
                    .child(self.render_pin(window, cx))
                    .child(
                        play("pair-submit", PAIR_BUTTON, Icon::Link, cx.listener(|t, _, _, cx| t.submit(cx)))
                            .enabled(can_submit),
                    )
                    .child(
                        btn("not-now", LATER_BUTTON, cx.listener(|t, _, _, cx| t.dismiss(cx)))
                            .kind(BtnKind::Ghost)
                            .large()
                            .key(ESC_KEYS),
                    ),
            )
            .child(
                div()
                    .ml(px(24.))
                    .pl(px(22.))
                    .border_l_1()
                    .border_color(Theme::LINE)
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(Theme::TEXT_DIM)
                    .child(hint),
            )
        })
        .when(success, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(14.))
                    .child(icon(Icon::Check, px(20.), Theme::GOOD))
                    .child(PAIRED_OK),
            )
        });
        let focused = self.name.read(cx).focus_handle(cx).is_focused(window);
        let main = vec![library::section(
            sh(REQUEST_DETAILS, None, None),
            card()
                .py(px(4.))
                .child(
                    kv(true, NAME_LABEL, div())
                        .child(
                            library::field(focused, !name_is_valid(&name))
                                .id("request-name")
                                .w(px(260.))
                                .h(px(32.))
                                .cursor_text()
                                .on_click(cx.listener(|t, _, w, cx| t.name.update(cx, |s, cx| s.focus(w, cx))))
                                .child(div().flex_1().min_w_0().child(Input::new(&self.name).appearance(false))),
                        ),
                )
                .child(kv(false, "Pairs with", div().child(host.clone())))
                .child(kv(false, "PIN", div().child("4 digits, shown on the tablet"))),
        )];
        let side = vec![library::section(
            sh("Not you?", None, None),
            note_card(vec![
                ("If you did not start this on a tablet, choose ".into(), false),
                (LATER_BUTTON.into(), true),
                (". Nothing is paired until the PIN matches.".into(), false),
            ]),
        )];
        div()
            .flex()
            .flex_col()
            .child(hero_el)
            .child(bar)
            .child(rise("pair-body-request", 0, body(width, main, side)))
            .into_any_element()
    }

    /// The 4 PIN boxes (`.pin input`): 44×48, Cascadia Mono 700 22; the active one signal blue
    /// with a ring, the filled ones blue-edged. They shake on a rejected PIN.
    fn render_pin(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.pin_focus.is_focused(window);
        let busy = self.model.busy;
        let animate = self.model.should_animate(window.is_window_active());
        let row = div()
            .id("pin")
            .key_context(keys::PIN_CONTEXT)
            .track_focus(&self.pin_focus)
            .relative()
            .flex()
            .gap(px(8.))
            .on_key_down(cx.listener(Self::on_pin_key))
            .children((0..PIN_LEN).map(|i| {
                let digit = self.pin.digits[i];
                let active = focused && !busy && self.pin.active == i;
                let filled = digit.is_some();
                div()
                    .id(("pin-box", i))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(44.))
                    .h(px(48.))
                    .rounded(Theme::CTL_RADIUS)
                    .bg(Theme::SURFACE_VARIANT)
                    .border_1()
                    .border_color(if active || filled { Theme::ACCENT } else { Theme::LINE2 })
                    .when(active, |d| {
                        d.shadow(vec![library::ring(Theme::ACCENT, 1.), library::ring(Theme::HIGHLIGHT, 4.)])
                    })
                    .cursor_text()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pin.set_active(i);
                        window.focus(&this.pin_focus, cx);
                        cx.notify();
                    }))
                    .font_family(Theme::FONT_MONO)
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if busy { Theme::TEXT_DIM } else { Theme::TEXT })
                    .map(|d| match digit {
                        Some(c) => d.child(c.to_string()),
                        None if active => d.child(text_caret(animate)),
                        None => d,
                    })
            }));
        let shake = self.model.shake;
        if shake == 0 {
            return row.into_any_element();
        }
        // A horizontal shake of ~0.4 s, restarted with each rejected PIN.
        row.with_animation(("shake", shake), Animation::new(Duration::from_millis(420)), |d, t| {
            d.left(px(shake_offset(t)))
        })
        .into_any_element()
    }

    fn render_device(&mut self, c: &Client, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let connected = self.model.connected;
        let on = c.connected && connected;
        let status = if on { CONNECTED_BADGE } else if connected { NOT_CONNECTED } else { "Unknown" };
        let renaming = self.rename.as_ref().filter(|r| r.uuid == c.uuid);
        let tone = if !connected { Tone::Err } else if on { Tone::Good } else { Tone::Accent };
        let eb = eyebrow(
            on.then(|| status_dot(Theme::GOOD, true).into_any_element()),
            &format!("Paired device · {status}"),
            if on { Ink::Good } else if !connected { Ink::Err } else { Ink::Dim },
        );
        let (title, sub): (AnyElement, Option<AnyElement>) = match renaming {
            Some(r) => {
                let valid = rename_can_commit(r.input.read(cx).value().as_ref());
                (
                    div()
                        .id("rename-wrap")
                        .mt(px(8.))
                        .w_full()
                        .max_w(px(640.))
                        .h(px(42.))
                        .flex()
                        .items_center()
                        .px(px(10.))
                        .rounded(Theme::CTL_RADIUS)
                        .bg(Theme::SURFACE_VARIANT)
                        .border_1()
                        .border_color(if valid { Theme::ACCENT } else { Theme::ERROR })
                        .shadow(vec![library::ring(if valid { Theme::ACCENT } else { Theme::ERROR }, 1.)])
                        .font_family(Theme::FONT_DISPLAY)
                        .text_size(px(30.))
                        .font_weight(FontWeight::BOLD)
                        .capture_key_down(cx.listener(|t, e: &KeyDownEvent, _, cx| {
                            if e.keystroke.key == "escape" {
                                t.rename = None;
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .child(div().flex_1().min_w_0().child(Input::new(&r.input).appearance(false)))
                        .into_any_element(),
                    Some(
                        div()
                            .mt(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(Theme::TEXT_DIM)
                            .child(kbd(ENTER_KEYS))
                            .child("save")
                            .child(kbd(ESC_KEYS))
                            .child("cancel")
                            .into_any_element(),
                    ),
                )
            }
            None => (
                hero_title(c.name.clone()).into_any_element(),
                Some(hero_sub(vec![(device_sub(c, connected).into(), false)]).into_any_element()),
            ),
        };
        let hero_el = hero(
            tone,
            Some(art::hero_art(if on { Art::DeviceOn } else { Art::DeviceOff })),
            width,
            HeroCopy { eyebrow: eb, title, sub },
            Vec::new(),
        );
        let (u_ren, u_del, u_more) = (c.uuid.clone(), c.uuid.clone(), c.uuid.clone());
        let floating = self.floating_at(&Spot::PlayBar, true, window, cx, "dev-bar");
        let more_open = matches!(&self.menu, Some((MenuFor::Device(_), Spot::PlayBar)));
        let status_value: AnyElement = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .when(on, |d| d.child(status_dot(Theme::GOOD, true)))
            .child(status)
            .into_any_element();
        let bar = play_bar()
            .child(
                btn("dev-rename", RENAME, cx.listener(move |t, _, w, cx| t.start_rename(u_ren.clone(), w, cx)))
                    .icon(Icon::Edit)
                    .large()
                    .tip(RENAME, Some(RENAME_KEYS))
                    .enabled(connected),
            )
            .child(div().w(px(8.)))
            .child(
                btn("dev-unpair", UNPAIR, cx.listener(move |t, _, _, cx| t.ask(Ask::Unpair(u_del.clone()), Spot::PlayBar, cx)))
                    .icon(Icon::LinkOff)
                    .kind(BtnKind::Danger)
                    .large()
                    .tip(UNPAIR, Some(DELETE_KEYS))
                    .enabled(connected),
            )
            .child(stats(vec![
                stat("Status", status_value, !on),
                stat("Pairs with", self.host.clone().map(|h| h.to_string()).unwrap_or_else(|| "—".into()), !connected),
                stat("Device ID", mono(short_id(&c.uuid)), false),
            ]))
            .child(
                tools().child(
                    div()
                        .relative()
                        .child(ibtn("dev-more", Icon::More, MORE, cx.listener(move |t, _, _, cx| {
                            t.open_menu(MenuFor::Device(u_more.clone()), Spot::PlayBar, cx)
                        })).pressed(more_open))
                        .children(floating),
                ),
            );
        let main = vec![library::section(
            sh("Device", None, None),
            card()
                .py(px(4.))
                .child(kv(true, "Name", div().child(c.name.clone())))
                .child(kv(
                    false,
                    "Status",
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(status_dot(if on { Theme::GOOD } else { Theme::LINE2 }, false))
                        .child(status),
                ))
                .child(kv(false, "Pairs with", div().child(self.host.clone().unwrap_or_else(|| "—".into()))))
                .child(kv(false, "Device ID", mono(c.uuid.clone()))),
        )];
        let side = vec![library::section(
            sh("Unpairing", None, None),
            note_card(vec![
                ("Unpairing removes this device's certificate. It has to pair again with a ".into(), false),
                ("new PIN".into(), true),
                (" before it can stream.".into(), false),
            ]),
        )];
        div()
            .flex()
            .flex_col()
            .child(hero_el)
            .child(bar)
            .child(rise(SharedString::from(format!("pair-body-{}", c.uuid)), 0, body(width, main, side)))
            .into_any_element()
    }
}

impl Render for PairingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(uuid) = self.test_rename.take() {
            self.start_rename(uuid, window, cx);
        }
        let list = self.render_list(window, cx);
        let detail = self.render_detail(window, cx);
        let at_point = self.floating_at_point(window, cx);
        div()
            .id("pair-page")
            .relative()
            .flex()
            .size_full()
            .child(list)
            .child(detail)
            .children(at_point)
            .children(self.toast.as_ref().map(|(t, ok, _)| toast(t.clone(), *ok).bottom(px(12.))))
    }
}

fn log_error(cmd: &str, e: &ErrorBody) {
    eprintln!("{cmd}: {}: {}", e.code, e.message);
}

/// The first 8 characters of a device's id, as the play bar shows it.
/// The device F2 and Del act on: the one whose menu is open, else the selected one.
fn key_target(menu: Option<&MenuFor>, sel: &PairSel) -> Option<String> {
    match (menu, sel) {
        (Some(MenuFor::Device(u)), _) => Some(u.clone()),
        (Some(_), _) => None,
        (None, PairSel::Device(u)) => Some(u.clone()),
        (None, _) => None,
    }
}

pub fn short_id(uuid: &str) -> String {
    uuid.chars().filter(|c| *c != '-').take(8).collect::<String>().to_uppercase()
}

/// A paired device's second line in the card.
fn device_line(c: &Client) -> String {
    format!("ID {}", short_id(&c.uuid))
}

/// A device hero's subtitle.
fn device_sub(c: &Client, host_connected: bool) -> &'static str {
    if !host_connected {
        "The host is offline, so its connection is unknown."
    } else if c.connected {
        "Connected now. It can stream from this PC."
    } else {
        "Not connected right now. It can stream once Clue opens on it."
    }
}

/// The request's pulse around the tablet in the art: an amber rounded rect that grows and
/// fades every 2.2 s (still while the window is inactive).
fn request_pulse(animate: bool) -> AnyElement {
    let (tx, ty) = art::TABLET;
    let base = move |s: f32, o: f32| {
        let (w, h) = (160. * s, 116. * s);
        div()
            .absolute()
            .left(px(tx - 8. + (160. - w) / 2.))
            .top(px(ty - 8. + (116. - h) / 2.))
            .w(px(w))
            .h(px(h))
            .rounded(px(18. * s))
            .border(px(1.5))
            .border_color(Theme::WARNING)
            .opacity(o)
    };
    if !animate {
        return base(1., 0.5).into_any_element();
    }
    div()
        .absolute()
        .size_full()
        .with_animation(
            "request-pulse",
            Animation::new(Duration::from_millis(2200)).repeat().with_max_fps(30.),
            move |d, t| {
                let e = 1. - (1. - t) * (1. - t);
                d.child(base(0.85 + 0.5 * e, 0.7 * (1. - t)))
            },
        )
        .into_any_element()
}

/// The typed PIN digits drawn into the art's boxes on the tablet.
fn art_digits(pin: &PinEntry) -> Vec<AnyElement> {
    pin.digits
        .iter()
        .enumerate()
        .filter_map(|(k, d)| {
            d.map(|c| {
                div()
                    .absolute()
                    .left(px(art::PIN_X + k as f32 * art::PIN_STEP))
                    .top(px(art::PIN_Y))
                    .w(px(art::PIN_BOX.0))
                    .h(px(art::PIN_BOX.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(Theme::FONT_MONO)
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(Theme::TEXT)
                    .child(c.to_string())
                    .into_any_element()
            })
        })
        .collect()
}

/// The shake's offset at `t` (0..=1), with the mockup's keyframes.
fn shake_offset(t: f32) -> f32 {
    const KEYS: [(f32, f32); 11] = [
        (0.0, 0.),
        (0.1, -2.),
        (0.2, 5.),
        (0.3, -9.),
        (0.4, 9.),
        (0.5, -9.),
        (0.6, 9.),
        (0.7, -9.),
        (0.8, 5.),
        (0.9, -2.),
        (1.0, 0.),
    ];
    let t = t.clamp(0., 1.);
    KEYS.windows(2)
        .find(|w| t <= w[1].0)
        .map(|w| {
            let ((t0, a), (t1, b)) = (w[0], w[1]);
            a + (b - a) * (t - t0) / (t1 - t0)
        })
        .unwrap_or(0.)
}

/// The caret of the active PIN box: a signal-blue bar that blinks; still with the window
/// inactive.
fn text_caret(animate: bool) -> AnyElement {
    let bar = div().w(px(2.)).h(px(24.)).rounded(px(1.)).bg(Theme::ACCENT);
    if !animate {
        return bar.into_any_element();
    }
    bar.with_animation("caret", Animation::new(Duration::from_millis(1050)).repeat().with_steps(2), |d, t| {
        d.opacity(if t < 0.5 { 1. } else { 0. })
    })
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shake_starts_and_ends_still() {
        assert_eq!(shake_offset(0.), 0.);
        assert_eq!(shake_offset(1.), 0.);
        assert_eq!(shake_offset(0.3), -9.);
    }

    #[test]
    fn short_ids_drop_dashes_and_shout() {
        assert_eq!(short_id("3f2a9c1b-0000-4000"), "3F2A9C1B");
        assert_eq!(short_id("ab"), "AB");
    }

    #[test]
    fn keys_act_on_the_menus_device_first() {
        let sel = PairSel::Device("a".into());
        assert_eq!(key_target(None, &sel), Some("a".into()));
        assert_eq!(key_target(Some(&MenuFor::Device("b".into())), &sel), Some("b".into()));
        // The host's or the request's menu is open: nothing to rename or unpair.
        assert_eq!(key_target(Some(&MenuFor::Host), &sel), None);
        assert_eq!(key_target(None, &PairSel::Host), None);
    }
}
