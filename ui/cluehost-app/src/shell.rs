//! Marco de la ventana: nav a la izquierda, contenido de la sección y pie de estado.

use crate::pairing::{PairingEvent, PairingView};
use crate::theme::Theme;
use cluehost_client::{ClientEvent, ClientHandle, ConnectionState};
use cluehost_proto::{Hello, PROTOCOL_VERSION};
use gpui::prelude::*;
use gpui::{div, px, AnyWindowHandle, Context, Entity, SharedString, Window};

/// Secciones de la app. Las demás llegan en etapas siguientes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Pairing,
}

impl Section {
    pub const ALL: [Section; 1] = [Section::Pairing];

    pub fn title(self) -> &'static str {
        match self {
            Section::Pairing => "Emparejar",
        }
    }
}

/// Texto del pie para un estado de conexión, y el aviso de versión si corresponde.
pub fn status_text(state: &ConnectionState) -> (String, Option<&'static str>) {
    match state {
        ConnectionState::Connecting => ("Conectando…".to_owned(), None),
        ConnectionState::Disconnected => ("ClueHost no está corriendo".to_owned(), None),
        ConnectionState::Connected(hello) => (
            format!("Conectado a {} · {}", hello.host_name, hello.version),
            protocol_warning(hello),
        ),
    }
}

fn protocol_warning(hello: &Hello) -> Option<&'static str> {
    use std::cmp::Ordering;
    match hello.protocol.cmp(&PROTOCOL_VERSION) {
        Ordering::Less => Some("Esta app es más nueva que el host"),
        Ordering::Greater => Some("Esta app es más vieja que el host"),
        Ordering::Equal => None,
    }
}

pub struct Shell {
    client: ClientHandle,
    connection: ConnectionState,
    section: Section,
    window: AnyWindowHandle,
    pairing: Entity<PairingView>,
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
        cx.subscribe(&pairing, |shell, _, event: &PairingEvent, cx| match event {
            PairingEvent::WantsAttention => shell.bring_pairing_forward(cx),
        })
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
            section: Section::Pairing,
            window: window.window_handle(),
            pairing,
        }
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
        self.section = Section::Pairing;
        cx.notify();
        let (window, pairing) = (self.window, self.pairing.clone());
        cx.defer(move |cx| {
            crate::show_window(window, cx);
            let _ = window.update(cx, |_, window, cx| {
                pairing.update(cx, |p, cx| p.focus_pin(window, cx))
            });
        });
    }

    pub fn show_section(&mut self, s: Section, _window: &mut Window, cx: &mut Context<Self>) {
        if self.section != s {
            self.section = s;
            cx.notify();
        }
    }

    fn on_client_event(&mut self, event: ClientEvent, cx: &mut Context<Self>) {
        match event {
            ClientEvent::State(state) => {
                if self.connection != state {
                    let connected = matches!(state, ConnectionState::Connected(_));
                    self.connection = state;
                    self.pairing
                        .update(cx, |p, cx| p.set_connected(connected, cx));
                    cx.notify();
                }
            }
            ClientEvent::HostEvent { name, data } => {
                self.pairing
                    .update(cx, |p, cx| p.on_host_event(&name, &data, cx));
            }
        }
    }

    fn render_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .w(px(220.))
            .h_full()
            .flex_none()
            .bg(Theme::SURFACE)
            .border_r_1()
            .border_color(Theme::DIVIDER)
            .px(px(12.))
            .pt(px(20.))
            .gap(px(4.))
            .child(
                div()
                    .px(px(12.))
                    .pb(px(16.))
                    .text_size(px(18.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(Theme::TEXT)
                    .child("ClueHost"),
            )
            .children(Section::ALL.into_iter().map(|s| {
                let selected = s == self.section;
                div()
                    .id(SharedString::from(s.title()))
                    .flex()
                    .items_center()
                    .h(px(44.))
                    .px(px(16.))
                    .rounded_full()
                    .text_size(px(15.))
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(Theme::ROW)
                            .text_color(Theme::ACCENT)
                            .font_weight(gpui::FontWeight::MEDIUM)
                    })
                    .when(!selected, |d| {
                        d.text_color(Theme::TEXT_DIM).hover(|d| d.bg(Theme::ROW))
                    })
                    .on_click(
                        cx.listener(move |shell, _, window, cx| shell.show_section(s, window, cx)),
                    )
                    .child(s.title())
            }))
    }

    fn render_section(&self) -> impl IntoElement {
        match self.section {
            Section::Pairing => self.pairing.clone(),
        }
    }

    fn render_footer(&self) -> impl IntoElement {
        let (text, warning) = status_text(&self.connection);
        let dot = match self.connection {
            ConnectionState::Connected(_) => Theme::ACCENT,
            _ => Theme::TEXT_DIM,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(36.))
            .px(px(20.))
            .bg(Theme::SURFACE)
            .border_t_1()
            .border_color(Theme::DIVIDER)
            .text_size(px(13.))
            .text_color(Theme::TEXT_DIM)
            .child(div().size(px(8.)).rounded_full().bg(dot))
            .child(text)
            .when_some(warning, |d, w| {
                d.child(div().text_color(Theme::TEXT_DIM).child("·"))
                    .child(div().text_color(Theme::ACCENT).child(w))
            })
    }
}

/// Tarjeta con título, al estilo de Clue.
pub fn card(title: &'static str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(640.))
        .min_h(px(160.))
        .p(px(24.))
        .gap(px(16.))
        .bg(Theme::CARD)
        .rounded(Theme::CARD_RADIUS)
        .child(
            div()
                .text_size(px(20.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::TEXT)
                .child(title),
        )
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(Theme::BG)
            .font_family("Segoe UI")
            .text_color(Theme::TEXT)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_nav(cx))
                    .child(
                        div()
                            .id("content")
                            .flex_1()
                            .h_full()
                            .overflow_y_scroll()
                            .p(px(32.))
                            .child(self.render_section()),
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
            ("Conectando…".into(), None)
        );
        assert_eq!(
            status_text(&ConnectionState::Disconnected),
            ("ClueHost no está corriendo".into(), None)
        );
        assert_eq!(
            status_text(&hello(PROTOCOL_VERSION)),
            ("Conectado a ESCRITORIO · 2026.12.1".into(), None)
        );
    }

    #[test]
    fn protocol_mismatch_warns() {
        assert_eq!(
            status_text(&hello(PROTOCOL_VERSION - 1)).1,
            Some("Esta app es más nueva que el host")
        );
        assert_eq!(
            status_text(&hello(PROTOCOL_VERSION + 1)).1,
            Some("Esta app es más vieja que el host")
        );
    }
}
