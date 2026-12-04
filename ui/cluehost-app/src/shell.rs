//! The window frame (DroidDeck's Graphite). At rest: a narrow icon rail on the left (the
//! ClueHost mark, the sections, the connection dot at the bottom) and the page on the flat
//! background. Settings is one page with pill tabs and a search that reaches every tab.
//! During a pairing request the Pair section fills the whole window (the PIN scene).

use crate::apps::AppsView;
use crate::logs::LogsView;
use crate::maintenance::MaintenanceView;
use crate::motion::{self, ease_to, fade, hovered, mix, spring_to, track_hover};
use crate::pairing::model::{Mode, REQUEST_CHIP};
use crate::pairing::{PairingEvent, PairingView};
use crate::settings::{
    empty_search_state, SchemaLoad, SettingsView, NO_MATCHES, SEARCH_PLACEHOLDER,
};
use crate::theme::Theme;
use crate::titlebar::{self, title_bar};
use crate::widgets::{
    centered_state, field_frame, header_actions, icon, icon_button, page_header, page_title,
    pill_tabs, shadow, tab, tooltip, Dot, Icon, StateLead,
};
use cluehost_client::{ClientEvent, ClientHandle, ConnectionState};
use cluehost_proto::{Hello, PROTOCOL_VERSION};
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::*;
use gpui::{
    div, img, px, Animation, AnimationExt, AnyWindowHandle, Context, Entity, Focusable, Image,
    ImageFormat, KeyDownEvent, Pixels, SharedString, Subscription, Window,
};
use std::sync::Arc;
use std::time::Duration;

/// The ClueHost mark at the top of the rail (the launcher icon).
const MARK_PNG: &[u8] = include_bytes!("../assets/clue.png");

/// The app's sections. The five settings sections are the tabs of one Settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Pairing,
    Apps,
    Video,
    Display,
    Input,
    Audio,
    Advanced,
    Logs,
    Maintenance,
}

/// The settings tabs, each rendered from its schema section.
pub const SETTINGS: [Section; 5] = [
    Section::Video,
    Section::Display,
    Section::Input,
    Section::Audio,
    Section::Advanced,
];

/// The Settings page's title.
pub const SETTINGS_TITLE: &str = "Settings";

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Section::Pairing => "Pair",
            Section::Apps => "Apps",
            Section::Video => "Video",
            Section::Display => "Display",
            Section::Input => "Input",
            Section::Audio => "Audio",
            Section::Advanced => "Advanced",
            Section::Logs => "Logs",
            Section::Maintenance => "Maintenance",
        }
    }

    /// The schema section a settings tab shows.
    pub fn settings_id(self) -> Option<&'static str> {
        match self {
            Section::Video => Some("video"),
            Section::Display => Some("display"),
            Section::Input => Some("input"),
            Section::Audio => Some("audio"),
            Section::Advanced => Some("advanced"),
            _ => None,
        }
    }

    /// The rail item that shows this section.
    pub fn rail(self) -> Rail {
        match self {
            Section::Pairing => Rail::Pair,
            Section::Apps => Rail::Apps,
            Section::Logs => Rail::Logs,
            Section::Maintenance => Rail::Maintenance,
            _ => Rail::Settings,
        }
    }
}

/// The items of the icon rail, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rail {
    Pair,
    Apps,
    Settings,
    Logs,
    Maintenance,
}

pub const RAIL: [Rail; 5] = [
    Rail::Pair,
    Rail::Apps,
    Rail::Settings,
    Rail::Logs,
    Rail::Maintenance,
];

impl Rail {
    /// Its tooltip.
    pub fn title(self) -> &'static str {
        match self {
            Rail::Pair => "Pair",
            Rail::Apps => "Apps",
            Rail::Settings => SETTINGS_TITLE,
            Rail::Logs => "Logs",
            Rail::Maintenance => "Maintenance",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Rail::Pair => Icon::Link,
            Rail::Apps => Icon::Apps,
            Rail::Settings => Icon::Settings,
            Rail::Logs => Icon::Description,
            Rail::Maintenance => Icon::Build,
        }
    }

    fn index(self) -> usize {
        RAIL.iter().position(|r| *r == self).unwrap_or(0)
    }
}

/// The section the window opens on. Test-only: with `CLUEHOST_PIPE` set,
/// `CLUEHOST_TEST_SECTION=apps|video|display|input|audio|advanced|logs|maintenance` opens
/// on that section (a settings id opens Settings on that tab).
fn initial_section() -> Section {
    let wanted =
        std::env::var_os("CLUEHOST_PIPE").and_then(|_| std::env::var("CLUEHOST_TEST_SECTION").ok());
    section_for_id(wanted.as_deref())
}

/// The page a `CLUEHOST_TEST_SECTION` value opens: a page id, or a settings tab's schema id.
fn section_for_id(wanted: Option<&str>) -> Section {
    match wanted {
        Some("apps") => Section::Apps,
        Some("logs") => Section::Logs,
        Some("maintenance") => Section::Maintenance,
        Some(id) => SETTINGS
            .into_iter()
            .find(|s| s.settings_id() == Some(id))
            .unwrap_or(Section::Pairing),
        None => Section::Pairing,
    }
}

/// Test-only (with `CLUEHOST_PIPE` set): open the settings search with this query.
const TEST_QUERY_ENV: &str = "CLUEHOST_TEST_SETTINGS_QUERY";

/// The connection line (the rail dot's tooltip), and the version warning if there is one.
pub fn status_text(state: &ConnectionState) -> (String, Option<&'static str>) {
    match state {
        ConnectionState::Connecting => ("Connecting…".to_owned(), None),
        ConnectionState::Disconnected => ("ClueHost isn't running".to_owned(), None),
        ConnectionState::Connected(hello) => (
            format!("Connected to {} · {}", hello.host_name, hello.version),
            protocol_warning(hello),
        ),
    }
}

fn protocol_warning(hello: &Hello) -> Option<&'static str> {
    use std::cmp::Ordering;
    match hello.protocol.cmp(&PROTOCOL_VERSION) {
        Ordering::Less => Some("This app is newer than the host"),
        Ordering::Greater => Some("This app is older than the host"),
        Ordering::Equal => None,
    }
}

/// The rail dot for a connection state.
pub fn status_dot(state: &ConnectionState) -> Dot {
    match (state, status_text(state).1) {
        (ConnectionState::Connected(_), None) => Dot::Ok,
        (ConnectionState::Connected(_), Some(_)) | (ConnectionState::Connecting, _) => Dot::Warn,
        (ConnectionState::Disconnected, _) => Dot::Off,
    }
}

pub struct Shell {
    client: ClientHandle,
    connection: ConnectionState,
    section: Section,
    /// The settings tab the rail's Settings item opens.
    settings_tab: Section,
    window: AnyWindowHandle,
    pairing: Entity<PairingView>,
    apps: Entity<AppsView>,
    logs: Entity<LogsView>,
    maintenance: Entity<MaintenanceView>,
    /// One tab per entry of [`SETTINGS`], in that order.
    settings: Vec<Entity<SettingsView>>,
    /// The settings search: open, its field, and the query every tab filters by.
    search_open: bool,
    search: Entity<InputState>,
    query: String,
    /// Drops a `settings.schema` answer from an earlier connection.
    schema_generation: u64,
    /// What the frame shows of Pair: the mode and whether there is a waiting request.
    seen: (Mode, bool),
    /// The last section change went down the rail: the pill's bottom edge leads.
    glide_down: bool,
    mark: Arc<Image>,
    _search_subscription: Subscription,
}

fn frame_state(p: &PairingView) -> (Mode, bool) {
    (p.mode(), p.has_waiting_request())
}

impl Shell {
    /// Builds the frame and starts listening to the pipe client's events.
    pub fn new(
        client: ClientHandle,
        events: async_channel::Receiver<ClientEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pairing = cx.new(|cx| PairingView::new(client.clone(), window, cx));
        let apps = cx.new(|_| AppsView::new(client.clone()));
        let logs = cx.new(|cx| LogsView::new(client.clone(), window, cx));
        let maintenance = cx.new(|_| MaintenanceView::new(client.clone(), window.window_handle()));
        let settings: Vec<Entity<SettingsView>> = SETTINGS
            .iter()
            .map(|s| {
                let id = s.settings_id().expect("a settings section");
                let title = s.title();
                cx.new(|cx| SettingsView::new(client.clone(), id, title, cx))
            })
            .collect();
        let section = initial_section();
        let settings_tab = if section.settings_id().is_some() {
            section
        } else {
            Section::Video
        };
        for (s, view) in SETTINGS.iter().zip(&settings) {
            view.update(cx, |v, cx| v.set_selected(section == *s, cx));
        }
        logs.update(cx, |l, cx| l.set_selected(section == Section::Logs, cx));
        maintenance.update(cx, |m, cx| {
            m.set_selected(section == Section::Maintenance, cx)
        });
        let test_query = std::env::var_os("CLUEHOST_PIPE")
            .and_then(|_| std::env::var(TEST_QUERY_ENV).ok())
            .filter(|q| !q.is_empty());
        let search = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder(SEARCH_PLACEHOLDER);
            match &test_query {
                Some(q) => state.default_value(q.clone()),
                None => state,
            }
        });
        let search_subscription = cx.subscribe_in(
            &search,
            window,
            |shell, state, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    let query = state.read(cx).value().trim().to_string();
                    shell.set_query(query, cx);
                }
            },
        );
        cx.subscribe(&pairing, |shell, _, event: &PairingEvent, cx| match event {
            PairingEvent::WantsAttention => shell.bring_pairing_forward(cx),
        })
        .detach();
        // The mode (rest or scene) and the rail's request item depend on Pair's state. The
        // frame redraws only when they change, not on every frame of a Pair animation.
        cx.observe(&pairing, |shell, pairing, cx| {
            let seen = frame_state(pairing.read(cx));
            if seen != shell.seen {
                shell.seen = seen;
                cx.notify();
            }
        })
        .detach();
        // The request item pulses only while the window is active.
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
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
            section,
            settings_tab,
            window: window.window_handle(),
            seen: frame_state(pairing.read(cx)),
            pairing,
            apps,
            logs,
            maintenance,
            settings,
            search_open: false,
            search,
            query: String::new(),
            schema_generation: 0,
            glide_down: false,
            mark: Arc::new(Image::from_bytes(ImageFormat::Png, MARK_PNG.to_vec())),
            _search_subscription: search_subscription,
        };
        if let Some(q) = test_query {
            shell.search_open = true;
            shell.set_query(q, cx);
        }
        shell
    }

    fn settings_view(&self, section: Section) -> Option<&Entity<SettingsView>> {
        SETTINGS
            .iter()
            .position(|s| *s == section)
            .and_then(|i| self.settings.get(i))
    }

    /// `settings.schema`, once per connection, handed to every settings tab.
    fn load_schema(&mut self, cx: &mut Context<Self>) {
        self.schema_generation += 1;
        let generation = self.schema_generation;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("settings.schema", serde_json::json!({})).await;
            let load = SchemaLoad::from_result(result);
            this.update(cx, |shell, cx| {
                if shell.schema_generation != generation {
                    return;
                }
                for view in &shell.settings {
                    view.update(cx, |v, cx| v.set_schema(load.clone(), cx));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Switches the section; Logs and Maintenance poll only while they're shown.
    fn set_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section == section {
            return;
        }
        self.glide_down = section.rail().index() > self.section.rail().index();
        self.section = section;
        if section.settings_id().is_some() {
            self.settings_tab = section;
        }
        self.logs
            .update(cx, |l, cx| l.set_selected(section == Section::Logs, cx));
        self.maintenance.update(cx, |m, cx| {
            m.set_selected(section == Section::Maintenance, cx)
        });
        self.apps
            .update(cx, |a, cx| a.set_selected(section == Section::Apps, cx));
        self.pairing
            .update(cx, |p, cx| p.set_selected(section == Section::Pairing, cx));
        self.sync_settings_selection(cx);
        cx.notify();
    }

    /// The tabs that are on screen: the current one, or all of them while a search shows
    /// results from every tab (each loads its device lists when it comes on screen).
    fn sync_settings_selection(&mut self, cx: &mut Context<Self>) {
        let on_settings = self.section.settings_id().is_some();
        let searching = on_settings && !self.query.is_empty();
        for (s, view) in SETTINGS.iter().zip(&self.settings) {
            let shown = searching || self.section == *s;
            view.update(cx, |v, cx| v.set_selected(shown, cx));
        }
    }

    /// The settings search query changed: every tab filters by it.
    fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        if self.query == query {
            return;
        }
        self.query = query;
        for view in &self.settings {
            let q = self.query.clone();
            view.update(cx, |v, cx| v.set_query(q, cx));
        }
        self.sync_settings_selection(cx);
        cx.notify();
    }

    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = true;
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// Closing the search clears it: the tabs show everything again.
    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.set_query(String::new(), cx);
        cx.notify();
    }

    /// Handle to the pipe client, for the sections' calls.
    #[allow(dead_code)] // Pair gets its own copy; kept for the sections that follow.
    pub fn client(&self) -> &ClientHandle {
        &self.client
    }

    #[allow(dead_code)] // idem: the sections that follow.
    pub fn connection(&self) -> &ConnectionState {
        &self.connection
    }

    /// Shows the window on Pair and focuses the PIN. The focus goes after `SW_SHOW` (gpui
    /// doesn't know the window was hidden) and outside this update.
    fn bring_pairing_forward(&mut self, cx: &mut Context<Self>) {
        self.set_section(Section::Pairing, cx);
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
                    self.connection = state;
                    let connected = host.is_some();
                    self.maintenance
                        .update(cx, |m, cx| m.set_host_name(host.clone(), cx));
                    self.pairing.update(cx, |p, cx| p.set_host(host, cx));
                    self.apps.update(cx, |a, cx| a.set_connected(connected, cx));
                    self.logs.update(cx, |l, cx| l.set_connected(connected, cx));
                    self.maintenance
                        .update(cx, |m, cx| m.set_connected(connected, cx));
                    for view in &self.settings {
                        view.update(cx, |v, cx| v.set_connected(connected, cx));
                    }
                    if connected {
                        self.load_schema(cx);
                    } else {
                        self.schema_generation += 1;
                    }
                    cx.notify();
                }
            }
            ClientEvent::HostEvent { name, data } => {
                self.pairing
                    .update(cx, |p, cx| p.on_host_event(&name, &data, cx));
                self.apps.update(cx, |a, cx| a.on_host_event(&name, cx));
                for view in &self.settings {
                    view.update(cx, |v, cx| v.on_host_event(&name, &data, cx));
                }
            }
        }
    }

    // ---------- Rail ----------

    fn render_rail(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let waiting = self.pairing.read(cx).has_waiting_request();
        let animate = self
            .pairing
            .read(cx)
            .should_animate(window.is_window_active());
        div()
            .id("rail")
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w(RAIL_WIDTH)
            .h_full()
            .bg(Theme::SURFACE)
            .border_r_1()
            .border_color(Theme::LINE)
            .pt(px(10.))
            .pb(px(18.))
            .child(
                img(self.mark.clone())
                    .flex_none()
                    .size(px(30.))
                    .rounded(px(8.)),
            )
            .child(div().h(px(26.)))
            .child(self.render_rail_items(window, cx))
            .when(waiting, |d| {
                d.child(div().h(px(18.)))
                    .child(self.render_request_item(animate, window, cx))
            })
            .child(div().flex_1())
            .child(self.render_status_dot())
    }

    /// The items over the gliding pill (DroidDeck's `ChipGlide` on the side rail): when the
    /// selection moves, the pill's leading edge springs ahead and the trailing edge follows,
    /// so it stretches toward the new item and settles there.
    fn render_rail_items(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let index = self.section.rail().index();
        let (top, bottom) = pill_span(index);
        let (top_spring, bottom_spring) = if self.glide_down {
            (motion::GLIDE_TRAIL, motion::GLIDE_LEAD)
        } else {
            (motion::GLIDE_LEAD, motion::GLIDE_TRAIL)
        };
        let top = spring_to("rail-pill-top", top, top_spring, window, cx);
        let bottom = spring_to("rail-pill-bottom", bottom, bottom_spring, window, cx);
        let current = self.section.rail();
        let items: Vec<RailItem> = RAIL
            .iter()
            .map(|&r| RailItem {
                rail: r,
                selected: r == current,
                shell: cx.weak_entity(),
            })
            .collect();
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(RAIL_GAP))
            .w(px(RAIL_ITEM))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(top))
                    .h(px((bottom - top).max(RAIL_ITEM * 0.5)))
                    .rounded(Theme::RAIL_RADIUS)
                    .bg(Theme::SELECTED),
            )
            .children(items)
    }

    /// "1 request": a request closed with "Not now". An icon with a badge dot that pulses;
    /// it reopens the scene.
    fn render_request_item(
        &self,
        animate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let hover = hovered("request-item", window, cx);
        let t = ease_to(
            motion::child_id("request-item", "hot"),
            hover.on,
            motion::HOVER_MS,
            window,
            cx,
        );
        // The pulse is a box shadow, which gpui paints as a whole blurred rectangle under
        // the element: an opaque backing keeps it from showing through the translucent fill.
        let item = div()
            .id("request-item")
            .relative()
            .size(px(RAIL_ITEM))
            .rounded(Theme::RAIL_RADIUS)
            .bg(Theme::SURFACE)
            .cursor_pointer()
            .tooltip(tooltip(REQUEST_CHIP))
            .on_click(cx.listener(|shell, _, window, cx| {
                shell.set_section(Section::Pairing, cx);
                shell.pairing.update(cx, |p, cx| p.reopen(window, cx));
                cx.notify();
            }))
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(Theme::RAIL_RADIUS)
                    .bg(mix(Theme::SELECTED, Theme::TAB_HOVER, t))
                    .border_1()
                    .border_color(Theme::MENU_BORDER)
                    .child(icon(Icon::Tablet, px(22.), Theme::ACCENT)),
            )
            // DroidDeck's railBadge: a dot on the top-right corner, ringed by the rail.
            .child(
                div()
                    .absolute()
                    .top(px(7.))
                    .right(px(7.))
                    .size(px(11.))
                    .rounded_full()
                    .bg(Theme::ACCENT)
                    .border_2()
                    .border_color(Theme::SURFACE),
            );
        let item = track_hover(item, &hover);
        if !animate {
            return item.into_any_element();
        }
        item.with_animation(
            "request-pulse",
            Animation::new(Duration::from_millis(2200))
                .repeat()
                .with_max_fps(30.),
            |d, t| {
                // 0 → 70 %: a blue halo grows 10 px and fades; then rest.
                let p = (t / 0.7).min(1.);
                d.shadow(vec![shadow(
                    fade(Theme::ACCENT, 0.45 * (1. - p)),
                    px(0.),
                    px(10. * p),
                )])
            },
        )
        .into_any_element()
    }

    /// The connection at the bottom of the rail: a dot, its line in the tooltip.
    fn render_status_dot(&self) -> impl IntoElement {
        let (text, warning) = status_text(&self.connection);
        let text = match warning {
            Some(w) => format!("{text} · {w}"),
            None => text,
        };
        div()
            .id("status-dot")
            .flex()
            .items_center()
            .justify_center()
            .size(px(32.))
            .tooltip(tooltip(text))
            .child(
                div()
                    .size(px(10.))
                    .rounded_full()
                    .bg(status_dot(&self.connection).color()),
            )
    }

    // ---------- Pages ----------

    fn render_section(&self) -> gpui::AnyView {
        match self.section {
            Section::Apps => self.apps.clone().into(),
            Section::Logs => self.logs.clone().into(),
            Section::Maintenance => self.maintenance.clone().into(),
            _ => self.pairing.clone().into(),
        }
    }

    /// The Settings page: "Settings", the tab pills (or the search field) and the search
    /// button in one header row; under it the current tab, or every tab's matches.
    fn render_settings(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let tabs: Vec<_> = SETTINGS
            .iter()
            .map(|&s| {
                tab(
                    SharedString::from(format!("tab-{}", s.title())),
                    s.title(),
                    !self.search_open && self.settings_tab == s,
                    cx.listener(move |shell, _, _, cx| shell.set_section(s, cx)),
                )
            })
            .collect();
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let middle = if self.search_open {
            field_frame(focused, 14.)
                .flex_1()
                .min_w_0()
                .gap(px(10.))
                .child(icon(Icon::Search, px(20.), Theme::TEXT_DIM))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.search).appearance(false)),
                )
                .into_any_element()
        } else {
            pill_tabs("settings-tabs", tabs, window, cx).into_any_element()
        };
        let header = page_header()
            .id("settings-header")
            .capture_key_down(cx.listener(|shell, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && shell.search_open {
                    shell.close_search(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(page_title(SETTINGS_TITLE).mr(px(10.)))
            .child(middle)
            .child(
                header_actions().child(
                    icon_button(
                        "settings-search",
                        if self.search_open {
                            Icon::Close
                        } else {
                            Icon::Search
                        },
                        self.search_open,
                        true,
                        cx.listener(|shell, _, window, cx| {
                            if shell.search_open {
                                shell.close_search(window, cx)
                            } else {
                                shell.open_search(window, cx)
                            }
                        }),
                    )
                    .large()
                    .tooltip(SEARCH_PLACEHOLDER),
                ),
            );
        let body = if self.query.is_empty() {
            let view = self
                .settings_view(self.settings_tab)
                .expect("a settings tab")
                .clone();
            div().flex().flex_col().flex_1().min_h_0().child(view)
        } else {
            let hits: usize = self
                .settings
                .iter()
                .map(|v| v.read(cx).search_hits(cx))
                .sum();
            div().flex().flex_col().flex_1().min_h_0().child(
                div()
                    .id("settings-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(self.settings.iter().cloned())
                    .when(hits == 0, |d| {
                        // Offline, unsupported or still loading says so, not "no matches".
                        let blockers: Vec<_> =
                            self.settings.iter().map(|v| v.read(cx).blocker()).collect();
                        d.child(match empty_search_state(&blockers) {
                            Some(blocker) => blocker.render(),
                            None => centered_state(
                                StateLead::Glyph(Icon::Search, Theme::TEXT_DIM),
                                NO_MATCHES,
                                None,
                                None,
                            ),
                        })
                    })
                    .child(div().h(px(12.))),
            )
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(body)
    }
}

/// Width of the icon rail.
const RAIL_WIDTH: Pixels = px(64.);
/// Side of a rail item's hit area.
const RAIL_ITEM: f32 = 52.;
/// Space between two rail items.
const RAIL_GAP: f32 = 6.;

/// Top and bottom of the rail pill on item `index`.
fn pill_span(index: usize) -> (f32, f32) {
    let top = index as f32 * (RAIL_ITEM + RAIL_GAP);
    (top, top + RAIL_ITEM)
}

/// A rail item (DroidDeck's `RailItem`): a 22 px icon in a 52 px square, signal blue while
/// selected (the pill behind it is the shell's), dim otherwise, white 5 % under the
/// pointer; its name is the tooltip. Colors tween.
#[derive(IntoElement)]
struct RailItem {
    rail: Rail,
    selected: bool,
    shell: gpui::WeakEntity<Shell>,
}

impl RenderOnce for RailItem {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let r = self.rail;
        let id = SharedString::from(format!("rail-{}", r.title()));
        let hover = hovered(id.clone(), window, cx);
        let hot = ease_to(
            motion::child_id(id.clone(), "hot"),
            hover.on && !self.selected,
            motion::HOVER_MS,
            window,
            cx,
        );
        let on = ease_to(
            motion::child_id(id.clone(), "on"),
            self.selected,
            motion::HOVER_MS,
            window,
            cx,
        );
        let ink = mix(mix(Theme::TEXT_DIM, Theme::TEXT, hot), Theme::ACCENT, on);
        let shell = self.shell.clone();
        let item = div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(RAIL_ITEM))
            .rounded(Theme::RAIL_RADIUS)
            .bg(fade(Theme::HOVER, hot))
            .cursor_pointer()
            .tooltip(tooltip(r.title()))
            // gpui can't scale an element: pressing shrinks the icon a little instead of
            // DroidDeck's scale to 0.95.
            .active(|d| d.p(px(1.)))
            .on_click(move |_, _, cx| {
                shell
                    .update(cx, |shell, cx| {
                        let target = match r {
                            Rail::Pair => Section::Pairing,
                            Rail::Apps => Section::Apps,
                            Rail::Settings => shell.settings_tab,
                            Rail::Logs => Section::Logs,
                            Rail::Maintenance => Section::Maintenance,
                        };
                        shell.set_section(target, cx)
                    })
                    .ok();
            })
            .child(icon(r.icon(), px(22.), ink));
        track_hover(item, &hover)
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The custom title bar goes on top of everything, at rest and during the scene.
        let root = div()
            .relative()
            .size_full()
            .bg(Theme::BG)
            .font_family(Theme::FONT_TEXT)
            .text_color(Theme::TEXT);
        let body = if self.pairing.read(cx).mode() == Mode::Stage {
            div().size_full().child(self.pairing.clone())
        } else {
            self.render_rest(window, cx)
        };
        root.child(body).child(title_bar(window.is_maximized()))
    }
}

impl Shell {
    fn render_rest(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let settings = self.section.settings_id().is_some();
        let page = if settings {
            self.render_settings(window, cx).into_any_element()
        } else {
            self.render_section().into_any_element()
        };
        div()
            .flex()
            .size_full()
            .child(self.render_rail(window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(Theme::BG)
                    // A protocol mismatch stays in sight, in the empty left of the title bar
                    // (plain text: no hitbox, so the strip still drags the window).
                    .children(status_text(&self.connection).1.map(|warning| {
                        div()
                            .absolute()
                            .top_0()
                            .left(px(40.))
                            .h(titlebar::HEIGHT)
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(13.))
                            .text_color(Theme::WARNING)
                            .child(icon(Icon::Warning, px(16.), Theme::WARNING))
                            .child(warning)
                    }))
                    // The content starts under the title bar strip: whatever scrolls never
                    // ends up under the drag area or the caption buttons.
                    .child(
                        div()
                            .id("content")
                            .absolute()
                            .top(titlebar::HEIGHT)
                            .bottom_0()
                            .left_0()
                            .w_full()
                            // Logs and Settings scroll on their own (a list, a sticky save
                            // bar), so they get a fixed height.
                            .map(|d| {
                                if self.section == Section::Logs || settings {
                                    d.flex().flex_col()
                                } else {
                                    d.overflow_y_scroll()
                                }
                            })
                            .px(px(40.))
                            .pb(px(24.))
                            .child(page),
                    ),
            )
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
    fn status_texts() {
        assert_eq!(
            status_text(&ConnectionState::Connecting),
            ("Connecting…".into(), None)
        );
        assert_eq!(
            status_text(&ConnectionState::Disconnected),
            ("ClueHost isn't running".into(), None)
        );
        assert_eq!(
            status_text(&hello(PROTOCOL_VERSION)),
            ("Connected to ESCRITORIO · 2026.12.1".into(), None)
        );
    }

    #[test]
    fn status_dots() {
        assert_eq!(status_dot(&hello(PROTOCOL_VERSION)), Dot::Ok);
        assert_eq!(status_dot(&hello(PROTOCOL_VERSION + 1)), Dot::Warn);
        assert_eq!(status_dot(&ConnectionState::Connecting), Dot::Warn);
        assert_eq!(status_dot(&ConnectionState::Disconnected), Dot::Off);
    }

    #[test]
    fn rail_is_five_icons_with_one_settings_item() {
        assert_eq!(
            RAIL.map(Rail::title),
            ["Pair", "Apps", "Settings", "Logs", "Maintenance"]
        );
        assert_eq!(Rail::Settings.icon(), Icon::Settings);
        assert_eq!(Rail::Logs.icon(), Icon::Description);
        assert_eq!(Rail::Maintenance.icon(), Icon::Build);
        // Every settings tab lights the one Settings item; the others their own.
        for s in SETTINGS {
            assert_eq!(s.rail(), Rail::Settings);
        }
        assert_eq!(Section::Pairing.rail(), Rail::Pair);
        assert_eq!(Section::Apps.rail(), Rail::Apps);
        assert_eq!(Section::Logs.rail(), Rail::Logs);
        assert_eq!(Section::Maintenance.rail(), Rail::Maintenance);
    }

    #[test]
    fn settings_tabs_map_to_schema_sections() {
        let tabs = [
            (Section::Video, "Video", "video"),
            (Section::Display, "Display", "display"),
            (Section::Input, "Input", "input"),
            (Section::Audio, "Audio", "audio"),
            (Section::Advanced, "Advanced", "advanced"),
        ];
        for (section, title, id) in tabs {
            assert_eq!(section.title(), title);
            assert_eq!(section.settings_id(), Some(id));
            assert_eq!(SETTINGS.iter().filter(|&&s| s == section).count(), 1);
        }
        assert_eq!(Section::Apps.settings_id(), None);
        assert_eq!(SETTINGS.map(Section::title), tabs.map(|t| t.1));
    }

    #[test]
    fn test_section_ids_open_each_page_and_settings_tab() {
        assert_eq!(section_for_id(None), Section::Pairing);
        assert_eq!(section_for_id(Some("apps")), Section::Apps);
        assert_eq!(section_for_id(Some("logs")), Section::Logs);
        assert_eq!(section_for_id(Some("maintenance")), Section::Maintenance);
        for s in SETTINGS {
            assert_eq!(section_for_id(s.settings_id()), s);
        }
        assert_eq!(section_for_id(Some("nope")), Section::Pairing);
    }

    #[test]
    fn the_rail_pill_spans_one_item() {
        assert_eq!(pill_span(0), (0., RAIL_ITEM));
        let (top, bottom) = pill_span(2);
        assert_eq!(top, 2. * (RAIL_ITEM + RAIL_GAP));
        assert_eq!(bottom - top, RAIL_ITEM);
    }

    #[test]
    fn protocol_mismatch_warns() {
        assert_eq!(
            status_text(&hello(PROTOCOL_VERSION - 1)).1,
            Some("This app is newer than the host")
        );
        assert_eq!(
            status_text(&hello(PROTOCOL_VERSION + 1)).1,
            Some("This app is older than the host")
        );
    }
}
