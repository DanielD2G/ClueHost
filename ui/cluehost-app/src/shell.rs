//! The window frame (DroidDeck's Graphite). At rest: the side rail of sections on the left,
//! the page on the flat background and the status footer. During a pairing request the Pair
//! section fills the whole window (the PIN scene).

use crate::apps::AppsView;
use crate::logs::LogsView;
use crate::maintenance::MaintenanceView;
use crate::motion::{self, ease_to, fade, hovered, mix, spring_to, track_hover};
use crate::pairing::model::{Mode, REQUEST_CHIP};
use crate::pairing::{PairingEvent, PairingView};
use crate::settings::{SchemaLoad, SettingsView};
use crate::theme::Theme;
use crate::titlebar::{self, title_bar};
use crate::widgets::{dot, icon, shadow, Dot, Icon};
use cluehost_client::{ClientEvent, ClientHandle, ConnectionState};
use cluehost_proto::{Hello, PROTOCOL_VERSION};
use gpui::prelude::*;
use gpui::{
    div, px, Animation, AnimationExt, AnyWindowHandle, Context, Entity, Pixels, SharedString,
    Window,
};
use std::time::Duration;

/// Secciones de la app.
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

/// The settings pages, each rendered from its schema section.
const SETTINGS: [Section; 5] = [
    Section::Video,
    Section::Display,
    Section::Input,
    Section::Audio,
    Section::Advanced,
];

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

    fn icon(self) -> Icon {
        match self {
            Section::Pairing => Icon::Link,
            Section::Apps => Icon::Apps,
            Section::Video => Icon::Videocam,
            Section::Display => Icon::Monitor,
            Section::Input => Icon::Esports,
            Section::Audio => Icon::Volume,
            Section::Advanced => Icon::Tune,
            Section::Logs => Icon::Description,
            Section::Maintenance => Icon::Build,
        }
    }

    /// The schema section a settings page shows.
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
}

/// The nav, top to bottom.
const NAV: [Section; 9] = [
    Section::Pairing,
    Section::Apps,
    Section::Video,
    Section::Display,
    Section::Input,
    Section::Audio,
    Section::Advanced,
    Section::Logs,
    Section::Maintenance,
];

/// The section the window opens on. Test-only: with `CLUEHOST_PIPE` set,
/// `CLUEHOST_TEST_SECTION=apps|video|display|input|audio|advanced|logs|maintenance` opens
/// on that section (captures without input automation).
fn initial_section() -> Section {
    let wanted =
        std::env::var_os("CLUEHOST_PIPE").and_then(|_| std::env::var("CLUEHOST_TEST_SECTION").ok());
    match wanted.as_deref() {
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

/// Texto del pie para un estado de conexión, y el aviso de versión si corresponde.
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

pub struct Shell {
    client: ClientHandle,
    connection: ConnectionState,
    section: Section,
    window: AnyWindowHandle,
    pairing: Entity<PairingView>,
    apps: Entity<AppsView>,
    logs: Entity<LogsView>,
    maintenance: Entity<MaintenanceView>,
    /// One page per entry of [`SETTINGS`], in that order.
    settings: Vec<Entity<SettingsView>>,
    /// Drops a `settings.schema` answer from an earlier connection.
    schema_generation: u64,
    /// Lo que el marco muestra de Emparejar: el modo y si hay píldora.
    seen: (Mode, bool),
    /// The last section change went down the rail: the pill's bottom edge leads.
    glide_down: bool,
}

fn frame_state(p: &PairingView) -> (Mode, bool) {
    (p.mode(), p.has_waiting_request())
}

impl Shell {
    /// Crea el marco y empieza a escuchar los eventos del cliente del pipe.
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
                cx.new(|cx| SettingsView::new(client.clone(), id, cx))
            })
            .collect();
        let section = initial_section();
        for (s, view) in SETTINGS.iter().zip(&settings) {
            view.update(cx, |v, cx| v.set_selected(section == *s, cx));
        }
        logs.update(cx, |l, cx| l.set_selected(section == Section::Logs, cx));
        maintenance.update(cx, |m, cx| {
            m.set_selected(section == Section::Maintenance, cx)
        });
        cx.subscribe(&pairing, |shell, _, event: &PairingEvent, cx| match event {
            PairingEvent::WantsAttention => shell.bring_pairing_forward(cx),
        })
        .detach();
        // El modo (reposo o escena) y la píldora del nav dependen del estado de Emparejar.
        // Solo se redibuja el marco cuando cambian; no en cada cuadro de una animación de
        // la sección (cada cuadro notifica a la vista de Emparejar).
        cx.observe(&pairing, |shell, pairing, cx| {
            let seen = frame_state(pairing.read(cx));
            if seen != shell.seen {
                shell.seen = seen;
                cx.notify();
            }
        })
        .detach();
        // La píldora late solo con la ventana activa.
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update(cx, |shell, cx| shell.on_client_event(event, cx))
                    .is_err()
                {
                    break; // la vista ya no existe
                }
            }
        })
        .detach();
        Shell {
            client,
            connection: ConnectionState::Connecting,
            section,
            window: window.window_handle(),
            seen: frame_state(pairing.read(cx)),
            pairing,
            apps,
            logs,
            maintenance,
            settings,
            schema_generation: 0,
            glide_down: false,
        }
    }

    fn settings_view(&self, section: Section) -> Option<&Entity<SettingsView>> {
        SETTINGS
            .iter()
            .position(|s| *s == section)
            .and_then(|i| self.settings.get(i))
    }

    /// `settings.schema`, once per connection, handed to every settings page.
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
        let at = |s: Section| NAV.iter().position(|n| *n == s).unwrap_or(0);
        self.glide_down = at(section) > at(self.section);
        self.section = section;
        self.logs
            .update(cx, |l, cx| l.set_selected(section == Section::Logs, cx));
        self.maintenance.update(cx, |m, cx| {
            m.set_selected(section == Section::Maintenance, cx)
        });
        for (s, view) in SETTINGS.iter().zip(&self.settings) {
            view.update(cx, |v, cx| v.set_selected(section == *s, cx));
        }
        cx.notify();
    }

    /// Asa al cliente del pipe, para que las secciones hagan llamadas.
    #[allow(dead_code)] // Emparejar recibe su propia copia; queda para las secciones siguientes.
    pub fn client(&self) -> &ClientHandle {
        &self.client
    }

    #[allow(dead_code)] // idem: las secciones siguientes.
    pub fn connection(&self) -> &ConnectionState {
        &self.connection
    }

    /// Muestra la ventana en Emparejar y enfoca el PIN. El foco va después de `SW_SHOW`
    /// (GPUI no sabe que la ventana estaba oculta) y fuera de esta actualización.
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

    fn render_nav(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let waiting = self.pairing.read(cx).has_waiting_request();
        let animate = self
            .pairing
            .read(cx)
            .should_animate(window.is_window_active());
        div()
            .id("nav")
            .flex()
            .flex_col()
            .flex_none()
            .w(NAV_WIDTH)
            .h_full()
            .overflow_y_scroll()
            .bg(Theme::SURFACE)
            .border_r_1()
            .border_color(Theme::LINE)
            .px(px(12.))
            .pt(px(22.))
            .pb(px(16.))
            .child(
                div()
                    .pt(px(4.))
                    .px(px(14.))
                    .pb(px(18.))
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(20.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("ClueHost"),
            )
            .when(waiting, |d| {
                d.child(self.render_request_pill(animate, window, cx))
            })
            .child(self.render_nav_items(window, cx))
    }

    /// The items over the gliding pill (DroidDeck's `ChipGlide` on the side rail): when the
    /// selection moves, the pill's leading edge springs ahead and the trailing edge follows,
    /// so it stretches toward the new item and settles there.
    fn render_nav_items(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let index = NAV.iter().position(|s| *s == self.section).unwrap_or(0);
        let (top, bottom) = pill_span(index);
        let (top_spring, bottom_spring) = if self.glide_down {
            (motion::GLIDE_TRAIL, motion::GLIDE_LEAD)
        } else {
            (motion::GLIDE_LEAD, motion::GLIDE_TRAIL)
        };
        let top = spring_to("nav-pill-top", top, top_spring, window, cx);
        let bottom = spring_to("nav-pill-bottom", bottom, bottom_spring, window, cx);
        let items: Vec<NavItem> = NAV
            .iter()
            .map(|&s| NavItem {
                section: s,
                selected: s == self.section,
                shell: cx.weak_entity(),
            })
            .collect();
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(NAV_GAP))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(top))
                    .h(px((bottom - top).max(NAV_ITEM_HEIGHT * 0.5)))
                    .rounded(Theme::RAIL_RADIUS)
                    .bg(Theme::SELECTED),
            )
            .children(items)
    }

    /// "1 request": the request closed with "Not now". Pulses and reopens the scene.
    fn render_request_pill(
        &self,
        animate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let hover = hovered("request-pill", window, cx);
        let t = ease_to(
            motion::child_id("request-pill", "hot"),
            hover.on,
            motion::HOVER_MS,
            window,
            cx,
        );
        // The pulse is a box shadow, which gpui paints as a whole blurred rectangle under
        // the element: an opaque backing keeps it from showing through the translucent fill.
        let pill = div()
            .id("request-pill")
            .mx(px(2.))
            .mb(px(14.))
            .rounded(Theme::RAIL_RADIUS)
            .bg(Theme::SURFACE)
            .cursor_pointer()
            .on_click(cx.listener(|shell, _, window, cx| {
                shell.set_section(Section::Pairing, cx);
                shell.pairing.update(cx, |p, cx| p.reopen(window, cx));
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(40.))
                    .px(px(14.))
                    .rounded(Theme::RAIL_RADIUS)
                    .bg(mix(Theme::SELECTED, Theme::TAB_HOVER, t))
                    .border_1()
                    .border_color(Theme::MENU_BORDER)
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(Theme::ACCENT)
                    .child(dot(Dot::Request))
                    .child(REQUEST_CHIP),
            );
        let pill = track_hover(pill, &hover);
        if !animate {
            return pill.into_any_element();
        }
        pill.with_animation(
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

    fn render_section(&self) -> gpui::AnyView {
        if let Some(view) = self.settings_view(self.section) {
            return view.clone().into();
        }
        match self.section {
            Section::Apps => self.apps.clone().into(),
            Section::Logs => self.logs.clone().into(),
            Section::Maintenance => self.maintenance.clone().into(),
            _ => self.pairing.clone().into(),
        }
    }

    fn render_footer(&self) -> impl IntoElement {
        let (text, warning) = status_text(&self.connection);
        let lead = match (&self.connection, warning) {
            (ConnectionState::Connected(_), None) => Dot::Ok,
            (ConnectionState::Connected(_), Some(_)) | (ConnectionState::Connecting, _) => {
                Dot::Warn
            }
            (ConnectionState::Disconnected, _) => Dot::Off,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(40.))
            .px(px(20.))
            .bg(Theme::SURFACE)
            .border_t_1()
            .border_color(Theme::LINE)
            .text_size(px(13.))
            .text_color(Theme::TEXT_DIM)
            .child(dot(lead))
            .child(text)
            .when_some(warning, |d, w| {
                d.child("·")
                    .child(div().text_color(Theme::WARNING).child(w))
            })
    }
}

/// Width of the side rail.
const NAV_WIDTH: Pixels = px(224.);
/// Height of a rail item.
const NAV_ITEM_HEIGHT: f32 = 44.;
/// Space between two rail items.
const NAV_GAP: f32 = 4.;

/// Top and bottom of the rail pill on item `index`.
fn pill_span(index: usize) -> (f32, f32) {
    let top = index as f32 * (NAV_ITEM_HEIGHT + NAV_GAP);
    (top, top + NAV_ITEM_HEIGHT)
}

/// A rail item (DroidDeck's `RailItem`): icon and label, signal blue while selected (the
/// pill behind it is the shell's), dim otherwise; white 5 % under the pointer and a slight
/// shrink while pressed. Colors tween.
#[derive(IntoElement)]
struct NavItem {
    section: Section,
    selected: bool,
    shell: gpui::WeakEntity<Shell>,
}

impl RenderOnce for NavItem {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let s = self.section;
        let id = SharedString::from(s.title());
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
        let ink = mix(Theme::TEXT_DIM, Theme::ACCENT, on);
        let shell = self.shell.clone();
        let item = div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .w_full()
            .h(px(NAV_ITEM_HEIGHT))
            .px(px(14.))
            .rounded(Theme::RAIL_RADIUS)
            .bg(fade(Theme::HOVER, hot))
            .text_size(px(15.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(ink)
            .whitespace_nowrap()
            .cursor_pointer()
            // gpui can't scale an element: pressing pulls the content in a little instead
            // of DroidDeck's scale to 0.95.
            .active(|d| d.pl(px(16.)).text_size(px(14.5)))
            .on_click(move |_, _, cx| {
                shell.update(cx, |shell, cx| shell.set_section(s, cx)).ok();
            })
            .child(icon(s.icon(), px(22.), ink))
            .child(s.title());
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
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_nav(window, cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(Theme::BG)
                            // The content starts under the title bar strip: whatever scrolls
                            // never ends up under the drag area or the buttons.
                            .child(
                                div()
                                    .id("content")
                                    .absolute()
                                    .top(titlebar::HEIGHT)
                                    .bottom_0()
                                    .left_0()
                                    .w_full()
                                    // Logs and the settings pages scroll on their own (a
                                    // list, a sticky save bar), so they get a fixed height.
                                    .map(|d| {
                                        if self.section == Section::Logs
                                            || self.section.settings_id().is_some()
                                        {
                                            d.flex().flex_col()
                                        } else {
                                            d.overflow_y_scroll()
                                        }
                                    })
                                    .pt(px(2.))
                                    .px(px(40.))
                                    .pb(px(24.))
                                    .child(self.render_section()),
                            ),
                    ),
            )
            .child(self.render_footer())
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
    fn footer_texts() {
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
    fn all_sections_active() {
        assert_eq!(Section::Apps.icon(), Icon::Apps);
        assert_eq!(Section::Logs.title(), "Logs");
        assert_eq!(Section::Logs.icon(), Icon::Description);
        assert_eq!(Section::Maintenance.title(), "Maintenance");
        assert_eq!(Section::Maintenance.icon(), Icon::Build);
        assert_eq!(
            SETTINGS.map(Section::settings_id).iter().flatten().count(),
            5
        );
    }

    #[test]
    fn nav_has_settings_sections_active() {
        let settings = [
            (Section::Video, "Video", "video", Icon::Videocam),
            (Section::Display, "Display", "display", Icon::Monitor),
            (Section::Input, "Input", "input", Icon::Esports),
            (Section::Audio, "Audio", "audio", Icon::Volume),
            (Section::Advanced, "Advanced", "advanced", Icon::Tune),
        ];
        for (section, title, id, glyph) in settings {
            assert_eq!(section.title(), title);
            assert_eq!(section.settings_id(), Some(id));
            assert_eq!(section.icon(), glyph);
            // Routable: in the nav exactly once, with its page.
            assert_eq!(NAV.iter().filter(|&&s| s == section).count(), 1);
            assert!(SETTINGS.contains(&section));
        }
        assert_eq!(Section::Apps.settings_id(), None);
        // Nothing is still to come: the nav is every section, in order.
        assert_eq!(
            NAV.map(Section::title),
            [
                "Pair",
                "Apps",
                "Video",
                "Display",
                "Input",
                "Audio",
                "Advanced",
                "Logs",
                "Maintenance"
            ]
        );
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
