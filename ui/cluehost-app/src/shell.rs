//! Marco de la ventana (diseño "Momento"). En reposo: nav de secciones a la izquierda,
//! contenido sobre el glow del fondo y pie de estado. Durante un pedido de emparejamiento
//! la sección Emparejar ocupa la ventana entera (la escena del PIN).

use crate::apps::AppsView;
use crate::logs::LogsView;
use crate::maintenance::MaintenanceView;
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
    div, img, px, Animation, AnimationExt, AnyWindowHandle, Context, Entity, ObjectFit, Rgba,
    SharedString, StyledImage, Window,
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

    fn render_nav(&self, active: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let waiting = self.pairing.read(cx).has_waiting_request();
        let animate = self.pairing.read(cx).should_animate(active);
        div()
            .id("nav")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(248.))
            .h_full()
            .overflow_y_scroll()
            .bg(Theme::SURFACE)
            .border_r_1()
            .border_color(Theme::DIVIDER)
            .px(px(14.))
            .py(px(22.))
            .gap(px(2.))
            .child(
                div()
                    .pt(px(4.))
                    .px(px(18.))
                    .pb(px(16.))
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(20.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("ClueHost"),
            )
            .when(waiting, |d| d.child(self.render_request_pill(animate, cx)))
            .children(NAV.map(|s| self.render_nav_item(s, cx)))
    }

    fn render_nav_item(&self, s: Section, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = s == self.section;
        nav_pill(
            s.icon(),
            s.title(),
            if selected {
                Theme::TEXT
            } else {
                Theme::TEXT_DIM
            },
        )
        .id(SharedString::from(s.title()))
        .cursor_pointer()
        .map(|d| {
            if selected {
                d.bg(Theme::NAV_SELECTED)
            } else {
                d.hover(|d| d.bg(Theme::ROW))
            }
        })
        .on_click(cx.listener(move |shell, _, _, cx| shell.set_section(s, cx)))
    }

    /// "1 solicitud": el pedido cerrado con "Ahora no". Late y reabre la escena.
    fn render_request_pill(&self, animate: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        // Fondo opaco de superficie bajo el chip translúcido: el pulso es una sombra y se
        // pinta entera bajo la píldora.
        let pill = div()
            .id("request-pill")
            .mx(px(4.))
            .mb(px(12.))
            .rounded(px(20.))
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
                    .px(px(16.))
                    .rounded(px(20.))
                    .bg(Theme::CHIP)
                    .hover(|d| d.bg(Theme::CHIP_HOVER))
                    .text_size(px(15.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(dot(Dot::Request))
                    .child(REQUEST_CHIP),
            );
        if !animate {
            return pill.into_any_element();
        }
        pill.with_animation(
            "request-pulse",
            Animation::new(Duration::from_millis(2200))
                .repeat()
                .with_max_fps(30.),
            |d, t| {
                // 0 → 70 %: el halo crece 10 px y se apaga; después, quieto.
                let p = (t / 0.7).min(1.);
                let alpha = Theme::GLOW_SOFT.a * (1. - p);
                d.shadow(vec![shadow(
                    Rgba {
                        a: alpha,
                        ..Theme::GLOW_SOFT
                    },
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
        let lead = match self.connection {
            ConnectionState::Connected(_) => Dot::Ok,
            _ => Dot::Off,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .h(px(48.))
            .px(px(24.))
            .bg(Theme::SURFACE)
            .border_t_1()
            .border_color(Theme::DIVIDER)
            .text_size(px(14.))
            .text_color(Theme::TEXT_DIM)
            .child(dot(lead))
            .child(text)
            .when_some(warning, |d, w| {
                d.child("·").child(div().text_color(Theme::TEXT).child(w))
            })
    }
}

/// Ítem del nav: 48 px, radio 26, ícono relleno y etiqueta de 18.
fn nav_pill(glyph: Icon, label: &'static str, color: Rgba) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(14.))
        .w_full()
        .h(px(48.))
        .px(px(18.))
        .rounded(Theme::NAV_RADIUS)
        .text_size(px(18.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(color)
        .whitespace_nowrap()
        .child(icon(glyph, px(24.), color))
        .child(label)
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // La barra de título propia va encima de todo, en reposo y en la escena.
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
    fn render_rest(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_nav(window.is_window_active(), cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                img("bg/rest.png")
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            )
                            // El contenido empieza bajo la franja de la barra de título: lo
                            // que se desplace nunca queda debajo del arrastre ni de los botones.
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
                                    .pt(px(6.))
                                    .px(px(48.))
                                    .pb(px(28.))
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
