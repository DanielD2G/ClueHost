//! The window frame, as the "Library" mockup lays it out: the 40 px title bar, a 48 px row of
//! UPPERCASE sections under it (outside the drag area) with a gliding accent underline, the
//! search of settings and the host chip; the page (a 280 px list and its detail) in the middle;
//! and a 32 px status strip at the bottom (the connection, the host, its version and whether
//! it streams, the pending request and "Pair a device").
//!
//! The window's shortcuts (`keys.rs`) land here and go to the page on screen.

use crate::apps::AppsView;
use crate::keys::{self, Nav, NAV};
use crate::library::{self, kbds, pair_popover, status_dot, tip};
use crate::logs::LogsView;
use crate::maintenance::MaintenanceView;
use crate::motion::{self, child_id, ease_to, fade, hovered, menu_presence, mix, track_hover, tween_to};
use crate::pairing::{PairingEvent, PairingView};
use crate::selection::Move;
use crate::settings::page::{SettingsEvent, SettingsPage};
use crate::theme::Theme;
use crate::titlebar::title_bar;
use crate::widgets::{icon, just_closed, tracked, Icon};
use cluehost_client::{ClientEvent, ClientHandle, ConnectionState};
use cluehost_proto::{Hello, PROTOCOL_VERSION};
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::*;
use gpui::{
    div, px, AnyWindowHandle, App, Context, Entity, FocusHandle, Focusable, FontWeight, Image,
    ImageFormat, KeyDownEvent, Rgba, SharedString, Subscription, Window,
};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The ClueHost mark in the title bar (the launcher icon).
const MARK_PNG: &[u8] = include_bytes!("../assets/clue.png");

/// How often `host.status` is asked while connected and on screen (the stream state).
const STATUS_POLL: Duration = Duration::from_secs(3);

pub const SEARCH_PLACEHOLDER: &str = "Search settings and actions";
pub const PAIR_A_DEVICE: &str = "Pair a device";
pub const REQUEST_BUTTON: &str = "1 pairing request";

/// The section the window opens on, and a settings category if the id names one. Test-only:
/// with `CLUEHOST_PIPE` set, `CLUEHOST_TEST_SECTION=apps|settings|logs|maintenance` or a
/// settings category id (`video`, `display`, …).
fn initial_section() -> (Nav, Option<String>) {
    let wanted =
        std::env::var_os("CLUEHOST_PIPE").and_then(|_| std::env::var("CLUEHOST_TEST_SECTION").ok());
    section_for_id(wanted.as_deref())
}

/// The page a `CLUEHOST_TEST_SECTION` value opens.
fn section_for_id(wanted: Option<&str>) -> (Nav, Option<String>) {
    match wanted {
        None | Some("") | Some("pair") => (Nav::Pair, None),
        Some("apps") => (Nav::Apps, None),
        Some("settings") => (Nav::Settings, None),
        Some("logs") => (Nav::Logs, None),
        Some("maintenance") => (Nav::Maintenance, None),
        Some(id) => (Nav::Settings, Some(id.to_owned())),
    }
}

/// The connection's short line (the strip's first segment) and its dot.
pub fn connection_line(state: &ConnectionState) -> (&'static str, Rgba) {
    match state {
        ConnectionState::Connecting => ("Connecting…", Theme::WARNING),
        ConnectionState::Disconnected => ("Not connected", Theme::ERROR),
        ConnectionState::Connected(_) => ("Connected", Theme::GOOD),
    }
}

/// The version warning, if the app and the host speak different protocols.
pub fn protocol_warning(hello: &Hello) -> Option<&'static str> {
    use std::cmp::Ordering;
    match hello.protocol.cmp(&PROTOCOL_VERSION) {
        Ordering::Less => Some("This app is newer than the host"),
        Ordering::Greater => Some("This app is older than the host"),
        Ordering::Equal => None,
    }
}

/// The host chip's dot and text: the host, amber with a request waiting; "Offline".
pub fn host_chip(state: &ConnectionState, pending: bool) -> (Rgba, SharedString) {
    match state {
        ConnectionState::Connected(h) if pending => (Theme::WARNING, h.host_name.clone().into()),
        ConnectionState::Connected(h) => (Theme::GOOD, h.host_name.clone().into()),
        ConnectionState::Connecting => (Theme::WARNING, "Connecting…".into()),
        ConnectionState::Disconnected => (Theme::ERROR, "Offline".into()),
    }
}

/// Reads `host.status`: whether the host is streaming.
pub fn parse_streaming(v: &Value) -> Option<bool> {
    v.get("streaming").and_then(Value::as_bool)
}

/// Horizontal padding of a nav item, each side.
const NAV_PAD: f32 = 16.;
/// The nav row's left padding.
const NAV_LEFT: f32 = 8.;
/// The pending count on PAIR: 8 px after the label, 18 px wide.
const NAV_COUNT: f32 = 8. + 18.;

/// Left edge and width of the underline under item `index`, from the items' content widths
/// (the label, and PAIR's count while there is one).
pub fn underline_span(widths: &[f32], index: usize) -> (f32, f32) {
    let left = NAV_LEFT
        + widths
            .iter()
            .take(index)
            .map(|w| w + 2. * NAV_PAD)
            .sum::<f32>()
        + NAV_PAD;
    (left, widths.get(index).copied().unwrap_or(0.))
}

pub struct Shell {
    client: ClientHandle,
    connection: ConnectionState,
    nav: Nav,
    window: AnyWindowHandle,
    pairing: Entity<PairingView>,
    apps: Entity<AppsView>,
    settings: Entity<SettingsPage>,
    logs: Entity<LogsView>,
    maintenance: Entity<MaintenanceView>,
    /// The nav row's search: it searches the settings (and opens Settings).
    search: Entity<InputState>,
    streaming: bool,
    status_generation: u64,
    /// What the frame shows of Pair: whether a request waits.
    seen: bool,
    /// The strip's "Pair a device" popover.
    pair_pop: bool,
    pair_pop_closed: Option<Instant>,
    mark: Arc<Image>,
    focus: FocusHandle,
    focus_on_render: bool,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    /// Builds the frame and starts listening to the pipe client's events.
    pub fn new(
        client: ClientHandle,
        events: async_channel::Receiver<ClientEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (nav, category) = initial_section();
        let pairing = cx.new(|cx| PairingView::new(client.clone(), window, cx));
        let apps = cx.new(|cx| AppsView::new(client.clone(), window, cx));
        let logs = cx.new(|cx| LogsView::new(client.clone(), window, cx));
        let maintenance =
            cx.new(|cx| MaintenanceView::new(client.clone(), window.window_handle(), cx));
        let settings = cx.new(|cx| SettingsPage::new(client.clone(), category, window, cx));
        // A query the page starts with (`CLUEHOST_TEST_SETTINGS_QUERY`) shows in the search
        // and opens Settings, as typing it there would.
        let initial_query = settings.read(cx).query_text(cx);
        let nav = if initial_query.is_empty() { nav } else { Nav::Settings };
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(SEARCH_PLACEHOLDER)
                .default_value(initial_query)
        });
        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(&search, window, |shell, state, event: &InputEvent, window, cx| {
            if let InputEvent::Change = event {
                let query = state.read(cx).value().to_string();
                if shell.settings.read(cx).query_text(cx) != query {
                    if !query.trim().is_empty() {
                        shell.set_nav(Nav::Settings, cx);
                    }
                    shell
                        .settings
                        .update(cx, |s, cx| s.set_query_text(query, window, cx));
                }
                cx.notify();
            }
            if matches!(event, InputEvent::Focus | InputEvent::Blur) {
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&settings, window, |shell, _, event: &SettingsEvent, window, cx| {
            let SettingsEvent::Query(q) = event;
            if shell.search.read(cx).value().as_ref() != q.as_str() {
                let q = q.clone();
                shell.search.update(cx, |s, cx| s.set_value(q, window, cx));
            }
        }));
        subs.push(cx.subscribe(&pairing, |shell, _, event: &PairingEvent, cx| match event {
            PairingEvent::WantsAttention => shell.bring_pairing_forward(cx),
            PairingEvent::OpenMaintenance => shell.set_nav(Nav::Maintenance, cx),
        }));
        // The nav count, the host chip and the strip follow Pair's request; the frame
        // redraws only when that changes, not on every frame of a Pair animation.
        subs.push(cx.observe(&pairing, |shell, pairing, cx| {
            let seen = pairing.read(cx).has_request();
            if seen != shell.seen {
                shell.seen = seen;
                cx.notify();
            }
        }));
        subs.push(cx.observe_window_activation(window, |_, _, cx| cx.notify()));
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update(cx, |shell, cx| shell.on_client_event(event, cx))
                    .is_err()
                {
                    break; // the view is gone
                }
            }
        })
        .detach();
        let mut shell = Shell {
            client,
            connection: ConnectionState::Connecting,
            nav: Nav::Pair,
            window: window.window_handle(),
            seen: false,
            pairing,
            apps,
            settings,
            logs,
            maintenance,
            search,
            streaming: false,
            status_generation: 0,
            pair_pop: false,
            pair_pop_closed: None,
            mark: Arc::new(Image::from_bytes(ImageFormat::Png, MARK_PNG.to_vec())),
            focus: cx.focus_handle(),
            focus_on_render: true,
            _subscriptions: subs,
        };
        shell.apply_selection(nav, cx);
        shell
    }

    /// Switches the section; Logs and Maintenance poll only while they're shown.
    fn set_nav(&mut self, nav: Nav, cx: &mut Context<Self>) {
        if self.nav == nav {
            return;
        }
        self.pair_pop = false;
        self.apply_selection(nav, cx);
        cx.notify();
    }

    fn apply_selection(&mut self, nav: Nav, cx: &mut Context<Self>) {
        self.nav = nav;
        self.pairing
            .update(cx, |p, cx| p.set_selected(nav == Nav::Pair, cx));
        self.apps
            .update(cx, |a, cx| a.set_selected(nav == Nav::Apps, cx));
        self.settings
            .update(cx, |s, cx| s.set_selected(nav == Nav::Settings, cx));
        self.logs
            .update(cx, |l, cx| l.set_selected(nav == Nav::Logs, cx));
        self.maintenance
            .update(cx, |m, cx| m.set_selected(nav == Nav::Maintenance, cx));
    }

    /// Shows the window on Pair with the request selected and the PIN focused. The focus goes
    /// after `SW_SHOW` (gpui doesn't know the window was hidden) and outside this update.
    fn bring_pairing_forward(&mut self, cx: &mut Context<Self>) {
        self.set_nav(Nav::Pair, cx);
        cx.notify();
        let (window, pairing) = (self.window, self.pairing.clone());
        cx.defer(move |cx| {
            crate::show_window(window, cx);
            let _ = window.update(cx, |_, window, cx| {
                pairing.update(cx, |p, cx| p.focus_pin(window, cx))
            });
        });
    }

    fn on_client_event(&mut self, event: ClientEvent, cx: &mut Context<Self>) {
        match event {
            ClientEvent::State(state) => {
                if self.connection != state {
                    let host = match &state {
                        ConnectionState::Connected(hello) => Some(hello.host_name.clone()),
                        _ => None,
                    };
                    let version = match &state {
                        ConnectionState::Connected(hello) => Some(hello.version.clone()),
                        _ => None,
                    };
                    self.connection = state;
                    let connected = host.is_some();
                    self.maintenance
                        .update(cx, |m, cx| m.set_host(host.clone(), version.clone(), cx));
                    self.pairing.update(cx, |p, cx| p.set_host(host, version, cx));
                    self.apps.update(cx, |a, cx| a.set_connected(connected, cx));
                    self.logs.update(cx, |l, cx| l.set_connected(connected, cx));
                    self.maintenance
                        .update(cx, |m, cx| m.set_connected(connected, cx));
                    self.settings
                        .update(cx, |s, cx| s.set_connected(connected, cx));
                    self.status_generation += 1;
                    if connected {
                        self.poll_status(cx);
                    } else {
                        self.set_streaming(false, cx);
                        self.pair_pop = false;
                    }
                    cx.notify();
                }
            }
            ClientEvent::HostEvent { name, data } => {
                self.pairing
                    .update(cx, |p, cx| p.on_host_event(&name, &data, cx));
                self.apps.update(cx, |a, cx| a.on_host_event(&name, cx));
                self.settings
                    .update(cx, |s, cx| s.on_host_event(&name, &data, cx));
            }
        }
    }

    /// `host.status` every few seconds while connected and on screen: the stream state.
    fn poll_status(&mut self, cx: &mut Context<Self>) {
        let generation = self.status_generation;
        let (client, window) = (self.client.clone(), self.window);
        cx.spawn(async move |this, cx| loop {
            let live = this
                .update(cx, |shell, _| shell.status_generation == generation)
                .unwrap_or(false);
            if !live {
                break;
            }
            if crate::window_handle_shown(window, cx) {
                let result = client.call("host.status", serde_json::json!({})).await;
                let ok = this.update(cx, |shell, cx| {
                    if shell.status_generation != generation {
                        return;
                    }
                    match result {
                        Ok(v) => {
                            if let Some(streaming) = parse_streaming(&v) {
                                shell.set_streaming(streaming, cx);
                            }
                        }
                        // An older host without `host.status`: no stream state to show.
                        Err(e) if e.code == "unknown_command" => {
                            shell.status_generation += 1;
                        }
                        Err(e) => eprintln!("host.status: {}: {}", e.code, e.message),
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
            cx.background_executor().timer(STATUS_POLL).await;
        })
        .detach();
    }

    fn set_streaming(&mut self, streaming: bool, cx: &mut Context<Self>) {
        if self.streaming != streaming {
            self.streaming = streaming;
            self.pairing
                .update(cx, |p, cx| p.set_streaming(streaming, cx));
            cx.notify();
        }
    }

    // ---------- Keys ----------

    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.nav {
            Nav::Pair => self.pairing.update(cx, |p, cx| p.focus_filter(window, cx)),
            Nav::Apps => self.apps.update(cx, |a, cx| a.focus_filter(window, cx)),
            Nav::Settings => self.settings.update(cx, |s, cx| s.focus_filter(window, cx)),
            Nav::Logs => self.logs.update(cx, |l, cx| l.focus_filter(window, cx)),
            Nav::Maintenance => self.focus_search(window, cx),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        match self.nav {
            Nav::Pair => self.pairing.update(cx, |p, cx| p.refresh(cx)),
            Nav::Apps => self.apps.update(cx, |a, cx| a.refresh(cx)),
            Nav::Settings => self.settings.update(cx, |s, cx| s.refresh(cx)),
            Nav::Logs => self.logs.update(cx, |l, cx| l.refresh(cx)),
            Nav::Maintenance => self.maintenance.update(cx, |m, cx| m.refresh(cx)),
        }
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if keys::typing_in(&window.context_stack()) {
            return;
        }
        match self.nav {
            Nav::Pair => self.pairing.update(cx, |p, cx| p.rename_selected(window, cx)),
            Nav::Apps => self.apps.update(cx, |a, cx| a.edit_selected(window, cx)),
            _ => {}
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if keys::typing_in(&window.context_stack()) {
            return;
        }
        match self.nav {
            Nav::Pair => self.pairing.update(cx, |p, cx| p.remove_selected(cx)),
            Nav::Apps => self.apps.update(cx, |a, cx| a.remove_selected(cx)),
            _ => {}
        }
    }

    fn step(&mut self, mv: Move, window: &mut Window, cx: &mut Context<Self>) {
        if keys::typing_in(&window.context_stack()) {
            return;
        }
        match self.nav {
            Nav::Pair => self.pairing.update(cx, |p, cx| p.step(mv, window, cx)),
            Nav::Apps => self.apps.update(cx, |a, cx| a.step(mv, cx)),
            Nav::Settings => self.settings.update(cx, |s, cx| s.step(mv, cx)),
            Nav::Logs => self.logs.update(cx, |l, cx| l.step(mv, cx)),
            Nav::Maintenance => self.maintenance.update(cx, |m, cx| m.step(mv, cx)),
        }
    }

    /// Esc with the focus on nothing in particular: the strip's popover, the nav search while
    /// it has the focus, then the innermost thing the page has open. On Settings that's an
    /// open select, then a focused field (the focus leaves it), and only then the search.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.pair_pop {
            self.pair_pop = false;
            cx.notify();
            return true;
        }
        let searching = !self.search.read(cx).value().is_empty();
        let in_search = self.search.read(cx).focus_handle(cx).is_focused(window);
        if in_search {
            self.clear_search(window, cx);
            return true;
        }
        match self.nav {
            Nav::Pair => self.pairing.update(cx, |p, cx| p.escape(cx)),
            Nav::Apps => self.apps.update(cx, |a, cx| a.escape(cx)),
            Nav::Settings => {
                if self.settings.update(cx, |s, cx| s.escape(window, cx)) {
                    return true;
                }
                let in_filter = self.settings.read(cx).filter_focused(window, cx);
                if keys::typing_in(&window.context_stack()) && !in_filter {
                    window.focus(&self.focus, cx);
                    cx.notify();
                    return true;
                }
                if searching {
                    self.clear_search(window, cx);
                    return true;
                }
                false
            }
            Nav::Logs => self.logs.update(cx, |l, cx| l.escape(window, cx)),
            Nav::Maintenance => self.maintenance.update(cx, |m, cx| m.escape(cx)),
        }
    }

    /// Empties the nav search (and the Settings query it drives) and leaves it.
    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.settings
            .update(cx, |s, cx| s.set_query_text(String::new(), window, cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    // ---------- Nav row ----------

    /// Content widths of the nav items: the tracked label (and PAIR's count).
    fn nav_widths(&self, pending: bool, window: &mut Window) -> [f32; 5] {
        let mut font = gpui::font(Theme::FONT_DISPLAY);
        font.weight = FontWeight::SEMIBOLD;
        NAV.map(|n| {
            let text: SharedString = tracked(n.title()).into();
            let run = gpui::TextRun {
                len: text.len(),
                font: font.clone(),
                color: gpui::Hsla::from(Theme::TEXT),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let w = f32::from(window.text_system().shape_line(text, px(13.), &[run], None).width);
            if n == Nav::Pair && pending {
                w + NAV_COUNT
            } else {
                w
            }
        })
    }

    fn render_nav(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pending = self.pairing.read(cx).has_request();
        let widths = self.nav_widths(pending, window);
        let (left, width) = underline_span(&widths, self.nav.index());
        let left = tween_to("nav-line-left", left, motion::NAV_GLIDE_MS, window, cx);
        let width = tween_to("nav-line-width", width, motion::NAV_GLIDE_MS, window, cx);
        let shell = cx.weak_entity();
        let items: Vec<_> = NAV
            .iter()
            .map(|&n| {
                let shell = shell.clone();
                nav_item(n, n == self.nav, n == Nav::Pair && pending, move |_, _, cx| {
                    shell.update(cx, |s, cx| s.set_nav(n, cx)).ok();
                }, window, cx)
            })
            .collect();
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let hover = hovered("gsearch", window, cx);
        let t = ease_to(child_id("gsearch", "hot"), hover.on, motion::HOVER_MS, window, cx);
        let border = if focused { Theme::ACCENT } else { mix(Theme::LINE2, Theme::TEXT_DIM, t) };
        let search = div()
            .id("gsearch")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .w(px(300.))
            .h(px(32.))
            .pl(px(10.))
            .pr(px(6.))
            .rounded(Theme::CTL_RADIUS)
            .bg(Theme::SURFACE_VARIANT)
            .border_1()
            .border_color(border)
            .when(focused, |d| d.shadow(vec![library::ring(Theme::ACCENT, 1.)]))
            .cursor_text()
            .tooltip(tip(SEARCH_PLACEHOLDER, Some(keys::SEARCH_KEYS)))
            .on_click(cx.listener(|s, _, window, cx| s.focus_search(window, cx)))
            .child(icon(Icon::Search, px(18.), Theme::TEXT_DIM))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .child(Input::new(&self.search).appearance(false)),
            )
            .child(kbds(keys::SEARCH_KEYS));
        let search = track_hover(search, &hover);
        let (dot, host) = host_chip(&self.connection, pending);
        let hover = hovered("hostchip", window, cx);
        let t = ease_to(child_id("hostchip", "hot"), hover.on, motion::HOVER_MS, window, cx);
        let chip = div()
            .id("hostchip")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            .pl(px(10.))
            .pr(px(12.))
            .rounded(Theme::CTL_RADIUS)
            .border_1()
            .border_color(Theme::LINE2)
            .bg(fade(Theme::HOVER, t))
            .cursor_pointer()
            .tooltip(tip("Host status", None))
            .on_click(cx.listener(|s, _, window, cx| {
                s.set_nav(Nav::Pair, cx);
                s.pairing.update(cx, |p, cx| p.select_host(window, cx));
            }))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(status_dot(dot, false))
            .child(host);
        let chip = track_hover(chip, &hover);
        div()
            .relative()
            .flex()
            .flex_none()
            .items_stretch()
            .h(px(48.))
            .pl(px(NAV_LEFT))
            .pr(px(14.))
            .border_b_1()
            .border_color(Theme::LINE)
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(Theme::BG, 0.),
                gpui::linear_color_stop(Theme::SURFACE, 1.),
            ))
            .children(items)
            .child(
                div()
                    .absolute()
                    .bottom(px(-1.))
                    .left(px(left))
                    .w(px(width))
                    .h(px(2.))
                    .rounded(px(2.))
                    .bg(Theme::ACCENT),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .ml_auto()
                    .pl(px(12.))
                    .child(search)
                    .child(chip),
            )
    }

    // ---------- Status strip ----------

    fn render_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pending = self.pairing.read(cx).has_request();
        let (line, dot) = connection_line(&self.connection);
        let connected = matches!(self.connection, ConnectionState::Connected(_));
        let offline = matches!(self.connection, ConnectionState::Disconnected);
        let seg = |first: bool| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .h(px(20.))
                .when(!first, |d| d.px(px(14.)).border_l_1().border_color(Theme::LINE))
                .when(first, |d| d.pr(px(14.)))
                .whitespace_nowrap()
        };
        let mut segs = vec![seg(true)
            .child(status_dot(dot, false))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if offline { Theme::ERROR } else { Theme::TEXT })
                    .child(line),
            )
            .into_any_element()];
        let mut warning = None;
        if let ConnectionState::Connected(hello) = &self.connection {
            segs.push(seg(false).child(hello.host_name.clone()).into_any_element());
            segs.push(seg(false).child(hello.version.clone()).into_any_element());
            warning = protocol_warning(hello);
        }
        let live_text: SharedString = if offline {
            "Check that the ClueHost service is running on this PC.".into()
        } else if self.streaming {
            "Streaming".into()
        } else if connected {
            "Not streaming".into()
        } else {
            "".into()
        };
        segs.push(
            seg(false)
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .when(self.streaming && connected, |d| {
                    d.child(library::caps_label("Live", 10.5, FontWeight::BOLD, Theme::GOOD))
                })
                .when_some(warning, |d, w| {
                    d.text_color(Theme::WARNING)
                        .child(icon(Icon::Warning, px(15.), Theme::WARNING))
                        .child(w)
                        .child(div().text_color(Theme::TEXT_DIM).child("·"))
                })
                .child(div().min_w_0().truncate().child(live_text))
                .into_any_element(),
        );
        let pop = menu_presence("strip-pair-pop", self.pair_pop && connected, window, cx);
        let host: SharedString = match &self.connection {
            ConnectionState::Connected(h) => h.host_name.clone().into(),
            _ => "".into(),
        };
        let popover = pop.shown.then(|| {
            pair_popover(
                "strip-pair-popover",
                host,
                pop,
                {
                    let s = cx.weak_entity();
                    move |_, cx| {
                        s.update(cx, |s, cx| {
                            s.pair_pop = false;
                            cx.notify();
                        })
                        .ok();
                    }
                },
                cx.listener(|s, _, _, cx| {
                    s.pair_pop = false;
                    s.pair_pop_closed = Some(Instant::now());
                    cx.notify();
                }),
            )
            .mb(px(8.))
            .into_any_element()
        });
        let right = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .ml_auto()
            .when(pending, |d| {
                d.child(strip_button("strip-request", Icon::Tablet, REQUEST_BUTTON, StripTone::Warn, true, cx.listener(|s, _, window, cx| {
                    s.set_nav(Nav::Pair, cx);
                    s.pairing.update(cx, |p, cx| p.select_request(window, cx));
                }), window, cx))
            })
            .child(
                div()
                    .relative()
                    .child(strip_button("strip-pair", Icon::Add, PAIR_A_DEVICE, StripTone::Accent, connected, cx.listener(|s, _, _, cx| {
                        if just_closed(&mut s.pair_pop_closed) {
                            return;
                        }
                        s.pair_pop = !s.pair_pop;
                        cx.notify();
                    }), window, cx))
                    .children(popover.map(|el| {
                        div().absolute().right_0().bottom_full().child(gpui::deferred(
                            gpui::anchored()
                                .anchor(gpui::Anchor::BottomRight)
                                .snap_to_window_with_margin(px(8.))
                                .child(el),
                        ))
                    })),
            );
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(32.))
            .pl(px(14.))
            .pr(px(8.))
            .bg(Theme::SURFACE)
            .border_t_1()
            .border_color(Theme::LINE)
            .text_size(px(12.))
            .text_color(Theme::TEXT_DIM)
            .min_w_0()
            .children(segs)
            .child(right)
    }
}

/// A nav item: tracked UPPERCASE 600 13 display, dim → white under the pointer and while
/// current; PAIR carries the amber count while a request waits.
fn nav_item(
    n: Nav,
    current: bool,
    count: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let id = SharedString::from(format!("nav-{}", n.title()));
    let hover = hovered(id.clone(), window, cx);
    let t = ease_to(child_id(id.clone(), "hot"), hover.on || current, motion::HOVER_MS, window, cx);
    let el = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(NAV_PAD))
        .cursor_pointer()
        .tooltip(tip(n.title(), Some(n.keys())))
        .on_click(on_click)
        .font_family(Theme::FONT_DISPLAY)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(mix(Theme::TEXT_DIM, Theme::TEXT, t))
        .child(tracked(n.title()))
        .when(count, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_w(px(18.))
                    .h(px(18.))
                    .px(px(5.))
                    .rounded(px(9.))
                    .bg(Theme::WARNING)
                    .font_family(Theme::FONT_TEXT)
                    .text_size(px(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(Theme::ON_ACCENT)
                    .child("1"),
            )
        });
    track_hover(el, &hover)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StripTone {
    Accent,
    Warn,
}

/// A strip button (`.sbtn`): 24 px, 600 12, a 15 px glyph; amber on its soft fill for the
/// request, signal blue for "Pair a device".
#[allow(clippy::too_many_arguments)]
fn strip_button(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    tone: StripTone,
    enabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let hover = hovered(id, window, cx);
    let t = ease_to(child_id(id, "hot"), hover.on && enabled, motion::HOVER_MS, window, cx);
    let (ink, bg) = match tone {
        StripTone::Warn => (Theme::WARNING, Theme::WARNING_SOFT),
        StripTone::Accent => (Theme::ACCENT, motion::clear(Theme::HOVER_STRONG)),
    };
    let el = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(24.))
        .px(px(10.))
        .rounded(px(6.))
        .bg(mix(bg, Theme::HOVER_STRONG, t))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink)
        .child(icon(glyph, px(15.), ink))
        .child(label)
        .when(!enabled, |d| d.opacity(Theme::DISABLED))
        .when(enabled, |d| d.cursor_pointer().on_click(on_click));
    track_hover(el, &hover)
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_on_render) {
            window.focus(&self.focus, cx);
        }
        let version = match &self.connection {
            ConnectionState::Connected(h) => Some(SharedString::from(format!("Host {}", h.version))),
            _ => None,
        };
        let page: gpui::AnyView = match self.nav {
            Nav::Pair => self.pairing.clone().into(),
            Nav::Apps => self.apps.clone().into(),
            Nav::Settings => self.settings.clone().into(),
            Nav::Logs => self.logs.clone().into(),
            Nav::Maintenance => self.maintenance.clone().into(),
        };
        div()
            .id("root")
            .track_focus(&self.focus)
            .on_action(cx.listener(|s, _: &keys::GoPair, _, cx| s.set_nav(Nav::Pair, cx)))
            .on_action(cx.listener(|s, _: &keys::GoApps, _, cx| s.set_nav(Nav::Apps, cx)))
            .on_action(cx.listener(|s, _: &keys::GoSettings, _, cx| s.set_nav(Nav::Settings, cx)))
            .on_action(cx.listener(|s, _: &keys::GoLogs, _, cx| s.set_nav(Nav::Logs, cx)))
            .on_action(cx.listener(|s, _: &keys::GoMaintenance, _, cx| s.set_nav(Nav::Maintenance, cx)))
            .on_action(cx.listener(|s, _: &keys::FocusSearch, w, cx| s.focus_search(w, cx)))
            .on_action(cx.listener(|s, _: &keys::FocusFilter, w, cx| s.focus_filter(w, cx)))
            .on_action(cx.listener(|s, _: &keys::Refresh, _, cx| s.refresh(cx)))
            .on_action(cx.listener(|s, _: &keys::Rename, w, cx| s.rename(w, cx)))
            .on_action(cx.listener(|s, _: &keys::Remove, w, cx| s.remove(w, cx)))
            .on_action(cx.listener(|s, _: &keys::SelectPrev, w, cx| s.step(Move::Prev, w, cx)))
            .on_action(cx.listener(|s, _: &keys::SelectNext, w, cx| s.step(Move::Next, w, cx)))
            .on_action(cx.listener(|s, _: &keys::SelectFirst, w, cx| s.step(Move::First, w, cx)))
            .on_action(cx.listener(|s, _: &keys::SelectLast, w, cx| s.step(Move::Last, w, cx)))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && s.escape(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(Theme::BG)
            .font_family(Theme::FONT_TEXT)
            .text_color(Theme::TEXT)
            .child(title_bar(self.mark.clone(), version, window.is_maximized(), window, cx))
            .child(self.render_nav(window, cx))
            .child(div().flex().flex_1().min_h_0().child(page))
            .child(self.render_strip(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(protocol: u32) -> ConnectionState {
        ConnectionState::Connected(Hello {
            protocol,
            version: "2026.12.1".into(),
            host_name: "ESCRITORIO".into(),
        })
    }

    #[test]
    fn the_strip_says_how_the_connection_is() {
        assert_eq!(connection_line(&ConnectionState::Connecting), ("Connecting…", Theme::WARNING));
        assert_eq!(connection_line(&ConnectionState::Disconnected), ("Not connected", Theme::ERROR));
        assert_eq!(connection_line(&hello(PROTOCOL_VERSION)), ("Connected", Theme::GOOD));
    }

    #[test]
    fn the_host_chip_turns_amber_with_a_request_and_says_offline() {
        let ok = hello(PROTOCOL_VERSION);
        assert_eq!(host_chip(&ok, false), (Theme::GOOD, "ESCRITORIO".into()));
        assert_eq!(host_chip(&ok, true), (Theme::WARNING, "ESCRITORIO".into()));
        assert_eq!(
            host_chip(&ConnectionState::Disconnected, false),
            (Theme::ERROR, "Offline".into())
        );
    }

    #[test]
    fn test_section_ids_open_each_page_and_settings_category() {
        assert_eq!(section_for_id(None), (Nav::Pair, None));
        assert_eq!(section_for_id(Some("apps")), (Nav::Apps, None));
        assert_eq!(section_for_id(Some("settings")), (Nav::Settings, None));
        assert_eq!(section_for_id(Some("logs")), (Nav::Logs, None));
        assert_eq!(section_for_id(Some("maintenance")), (Nav::Maintenance, None));
        assert_eq!(
            section_for_id(Some("display")),
            (Nav::Settings, Some("display".into()))
        );
    }

    #[test]
    fn the_underline_spans_the_current_items_label() {
        let w = [40., 44., 90., 46., 130.];
        assert_eq!(underline_span(&w, 0), (NAV_LEFT + NAV_PAD, 40.));
        let (left, width) = underline_span(&w, 2);
        assert_eq!(left, NAV_LEFT + (40. + 32.) + (44. + 32.) + NAV_PAD);
        assert_eq!(width, 90.);
    }

    #[test]
    fn host_status_reads_the_stream_flag() {
        assert_eq!(parse_streaming(&serde_json::json!({"streaming": true})), Some(true));
        assert_eq!(parse_streaming(&serde_json::json!({"streaming": false, "pairing_pending": true})), Some(false));
        assert_eq!(parse_streaming(&serde_json::json!({})), None);
    }

    #[test]
    fn protocol_mismatch_warns() {
        let ConnectionState::Connected(older) = hello(PROTOCOL_VERSION - 1) else { unreachable!() };
        assert_eq!(protocol_warning(&older), Some("This app is newer than the host"));
        let ConnectionState::Connected(newer) = hello(PROTOCOL_VERSION + 1) else { unreachable!() };
        assert_eq!(protocol_warning(&newer), Some("This app is older than the host"));
    }
}
