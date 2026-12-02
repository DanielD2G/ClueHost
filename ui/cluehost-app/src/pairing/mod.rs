//! Sección Emparejar: PIN del pedido pendiente y lista de dispositivos emparejados.

pub mod model;

use crate::theme::Theme;
use cluehost_client::ClientHandle;
use cluehost_proto::ErrorBody;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::*;
use gpui::{
    div, point, px, rgba, App, BoxShadow, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Hsla, KeyDownEvent, Rgba, SharedString, Subscription, Window,
};
use model::*;
use serde_json::{json, Value};

/// Texto de error (no hay token de error en la paleta de Clue; rojo claro de Material oscuro).
const ERROR: Rgba = Rgba {
    r: 0xFF as f32 / 255.0,
    g: 0xB4 as f32 / 255.0,
    b: 0xAB as f32 / 255.0,
    a: 1.0,
};

/// La sección pide que la ventana se muestre con el PIN enfocado.
pub enum PairingEvent {
    WantsAttention,
}

struct Rename {
    uuid: String,
    input: Entity<InputState>,
    _subscription: Subscription,
}

pub struct PairingView {
    client: ClientHandle,
    model: PairingModel,
    pin: PinEntry,
    pin_focus: FocusHandle,
    name: Entity<InputState>,
    rename: Option<Rename>,
    confirm_unpair_all: bool,
    /// Respuestas de `clients.list` viejas se descartan.
    list_generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PairingEvent> for PairingView {}

impl PairingView {
    pub fn new(client: ClientHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(NAME_DEFAULT));
        let subscription = cx.subscribe_in(
            &name,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );
        PairingView {
            client,
            model: PairingModel::default(),
            pin: PinEntry::default(),
            pin_focus: cx.focus_handle(),
            name,
            rename: None,
            confirm_unpair_all: false,
            list_generation: 0,
            _subscriptions: vec![subscription],
        }
    }

    /// Cambio de conexión del pipe: al conectar pide el pedido pendiente y la lista.
    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        self.model.set_connected(connected);
        if connected {
            self.refresh_pending(cx);
            self.refresh_clients(cx);
        } else {
            self.rename = None;
            self.confirm_unpair_all = false;
        }
        cx.notify();
    }

    pub fn on_host_event(&mut self, name: &str, _data: &Value, cx: &mut Context<Self>) {
        match name {
            "pairing.pin_required" => self.start_pending(cx),
            "clients.changed" => self.refresh_clients(cx),
            _ => {}
        }
    }

    /// Enfoca la primera casilla del PIN. Va después de mostrar la ventana.
    pub fn focus_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pin.set_active(0);
        window.focus(&self.pin_focus, cx);
        cx.notify();
    }

    fn start_pending(&mut self, cx: &mut Context<Self>) {
        self.model.pending = true;
        self.model.message = None;
        self.pin.clear();
        cx.emit(PairingEvent::WantsAttention);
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
                        cx.notify();
                    }
                    Ok(None) => eprintln!("clients.list: respuesta inesperada"),
                    Err(e) => log_error("clients.list", &e),
                }
            })
            .ok();
        })
        .detach();
    }

    fn name_value(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn can_submit(&self, cx: &App) -> bool {
        self.model
            .can_submit(&self.pin.value(), &self.name_value(cx))
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let args = json!({ "pin": self.pin.value(), "name": self.name_value(cx) });
        self.model.busy = true;
        self.model.message = None;
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("pairing.submit_pin", args).await;
            this.update(cx, |this, cx| {
                this.model.on_submit_result(&result);
                if result.is_ok() {
                    this.pin.clear();
                    this.refresh_clients(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Llamada de la lista (desemparejar, renombrar): si falla, muestra el error y
    /// vuelve a pedir la lista; si sale bien, la lista se refresca igual.
    fn list_call(&mut self, cmd: &'static str, args: Value, cx: &mut Context<Self>) {
        self.model.message = None;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call(cmd, args).await;
            this.update(cx, |this, cx| {
                if let Err(e) = &result {
                    log_error(cmd, e);
                    this.model.message = Some(Message::Error(error_text(&e.code)));
                }
                this.refresh_clients(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn start_rename(
        &mut self,
        uuid: String,
        current: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(current));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.commit_rename(cx);
            }
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.rename = Some(Rename {
            uuid,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        let name = rename.input.read(cx).value().trim().to_owned();
        if !name_is_valid(&name) {
            return; // sigue editando
        }
        let uuid = rename.uuid.clone();
        self.rename = None;
        cx.notify();
        let Some(client) = self.model.clients.iter_mut().find(|c| c.uuid == uuid) else {
            return;
        };
        if client.name == name {
            return;
        }
        client.name = name.clone(); // se ve enseguida; si falla, la lista se vuelve a pedir
        self.list_call("clients.rename", json!({ "uuid": uuid, "name": name }), cx);
    }

    fn on_pin_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let m = &ks.modifiers;
        if (m.control || m.platform) && ks.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                self.pin.paste(&text);
            }
        } else {
            match ks.key.as_str() {
                "backspace" => self.pin.backspace(),
                "left" => self.pin.move_left(),
                "right" => self.pin.move_right(),
                "enter" => self.submit(window, cx),
                _ if !(m.control || m.alt || m.platform) => {
                    // `key_char` es lo tecleado; si falta, `key` vale solo si es un carácter.
                    let typed = match &ks.key_char {
                        Some(c) => c.as_str(),
                        None if ks.key.chars().count() == 1 => ks.key.as_str(),
                        None => return,
                    };
                    self.pin.type_text(typed);
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn render_pin(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.pin_focus.is_focused(window);
        let enabled = self.model.connected;
        div()
            .id("pin")
            .track_focus(&self.pin_focus)
            .flex()
            .gap(px(12.))
            .when(enabled, |d| d.on_key_down(cx.listener(Self::on_pin_key)))
            .when(!enabled, |d| d.opacity(0.5))
            .children((0..PIN_LEN).map(|i| {
                let active = focused && enabled && self.pin.active == i;
                let digit = self.pin.digits[i]
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                // Fondo opaco de tarjeta bajo el `ROW` translúcido, para que el brillo
                // (sombra) no se vea a través de la casilla.
                div()
                    .id(("pin-box", i))
                    .size(px(56.))
                    .rounded(px(12.))
                    .bg(Theme::CARD)
                    .border_2()
                    .border_color(if active {
                        Theme::FOCUS_GLOW
                    } else {
                        Theme::DIVIDER
                    })
                    .when(active, |d| d.shadow(vec![glow()]))
                    .text_size(px(26.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(Theme::TEXT)
                    .when(enabled, |d| {
                        d.cursor_text()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pin.set_active(i);
                                window.focus(&this.pin_focus, cx);
                                cx.notify();
                            }))
                    })
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(10.))
                            .bg(Theme::ROW)
                            .child(digit),
                    )
            }))
    }

    fn render_message(&self) -> Option<impl IntoElement> {
        let (text, color) = match self.model.message? {
            Message::Ok(t) => (t, Theme::ACCENT),
            Message::Error(t) => (t, ERROR),
        };
        Some(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .text_color(color)
                .child(text),
        )
    }

    fn render_rows(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.model.connected;
        let list = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(!enabled, |d| d.opacity(0.5));
        if self.model.clients.is_empty() {
            return list.child(
                div()
                    .text_size(px(14.))
                    .text_color(Theme::TEXT_DIM)
                    .child(EMPTY_LIST),
            );
        }
        list.children(self.model.clients.iter().map(|c| {
            let editing = self.rename.as_ref().filter(|r| r.uuid == c.uuid);
            let name: gpui::AnyElement = match editing {
                Some(r) => div()
                    .flex_1()
                    .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                        if e.keystroke.key == "escape" {
                            this.rename = None;
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(field(&r.input, false, window, cx))
                    .into_any_element(),
                None => {
                    let (uuid, current) = (c.uuid.clone(), c.name.clone());
                    div()
                        .id(SharedString::from(format!("name-{}", c.uuid)))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(15.))
                        .text_color(Theme::TEXT)
                        .when(enabled, |d| {
                            d.cursor_text()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.start_rename(uuid.clone(), current.clone(), window, cx)
                                }))
                        })
                        .child(c.name.clone())
                        .into_any_element()
                }
            };
            let uuid = c.uuid.clone();
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .h(Theme::ROW_HEIGHT)
                .px(px(16.))
                .rounded(px(12.))
                .bg(Theme::ROW)
                .child(name)
                .when(c.connected, |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(rgba(0x7CC4FF29))
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(Theme::ACCENT)
                            .child(CONNECTED_BADGE),
                    )
                })
                .child(button(
                    SharedString::from(format!("unpair-{}", c.uuid)),
                    UNPAIR,
                    Kind::Secondary,
                    enabled,
                    cx.listener(move |this, _, _, cx| {
                        this.list_call("clients.unpair", json!({ "uuid": uuid }), cx)
                    }),
                ))
        }))
    }

    fn render_unpair_all(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.model.connected && !self.model.clients.is_empty();
        if self.confirm_unpair_all {
            return div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(16.))
                .rounded(px(12.))
                .bg(Theme::ROW)
                .border_1()
                .border_color(Theme::DIVIDER)
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(Theme::TEXT)
                        .child(UNPAIR_ALL_CONFIRM),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(button(
                            "unpair-all-cancel",
                            "Cancelar",
                            Kind::Secondary,
                            true,
                            cx.listener(|this, _, _, cx| {
                                this.confirm_unpair_all = false;
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "unpair-all-confirm",
                            UNPAIR_ALL,
                            Kind::Primary,
                            enabled,
                            cx.listener(|this, _, _, cx| {
                                this.confirm_unpair_all = false;
                                this.list_call("clients.unpair_all", json!({}), cx);
                            }),
                        )),
                );
        }
        div().flex().justify_end().child(button(
            "unpair-all",
            UNPAIR_ALL,
            Kind::Secondary,
            enabled,
            cx.listener(|this, _, _, cx| {
                this.confirm_unpair_all = true;
                cx.notify();
            }),
        ))
    }
}

impl Render for PairingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_submit = self.can_submit(cx);
        crate::shell::card(TITLE)
            .when(self.model.pending, |d| {
                d.child(
                    div()
                        .px(px(16.))
                        .py(px(12.))
                        .rounded(px(12.))
                        .bg(rgba(0x7CC4FF1F))
                        .border_1()
                        .border_color(Theme::ACCENT)
                        .text_size(px(14.))
                        .text_color(Theme::TEXT)
                        .child(PENDING_BANNER),
                )
            })
            .child(label(PIN_LABEL))
            .child(self.render_pin(window, cx))
            .child(label(NAME_LABEL))
            .child(
                div()
                    .max_w(px(320.))
                    .when(!self.model.connected, |d| d.opacity(0.5))
                    .child(field(&self.name, !self.model.connected, window, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(button(
                        "pair",
                        PAIR_BUTTON,
                        Kind::Primary,
                        can_submit,
                        cx.listener(|this, _, window, cx| this.submit(window, cx)),
                    ))
                    .children(self.render_message()),
            )
            .child(div().h(px(1.)).my(px(8.)).bg(Theme::DIVIDER))
            .child(self.render_rows(window, cx))
            .child(self.render_unpair_all(cx))
    }
}

fn log_error(cmd: &str, e: &ErrorBody) {
    eprintln!("{cmd}: {}: {}", e.code, e.message);
}

fn glow() -> BoxShadow {
    BoxShadow {
        color: Hsla::from(Rgba {
            a: 0.45,
            ..Theme::FOCUS_GLOW
        }),
        offset: point(px(0.), px(0.)),
        blur_radius: px(10.),
        spread_radius: px(1.),
        inset: false,
    }
}

fn label(text: &'static str) -> impl IntoElement {
    div()
        .mb(px(-8.))
        .text_size(px(13.))
        .text_color(Theme::TEXT_DIM)
        .child(text)
}

/// Campo de texto de una línea sobre `Theme::ROW`, con el brillo de foco al enfocarse.
fn field(
    state: &Entity<InputState>,
    disabled: bool,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    // Como las casillas del PIN: fondo opaco bajo el `ROW`, para que el brillo no lo atraviese.
    div()
        .h(px(40.))
        .rounded(px(10.))
        .bg(Theme::CARD)
        .border_1()
        .border_color(if focused {
            Theme::FOCUS_GLOW
        } else {
            Theme::DIVIDER
        })
        .when(focused, |d| d.shadow(vec![glow()]))
        .child(
            div()
                .size_full()
                .flex()
                .items_center()
                .px(px(2.))
                .rounded(px(9.))
                .bg(Theme::ROW)
                .text_size(px(15.))
                .text_color(Theme::TEXT)
                .child(Input::new(state).appearance(false).disabled(disabled)),
        )
}

#[derive(Clone, Copy)]
enum Kind {
    Primary,
    Secondary,
}

fn button(
    id: impl Into<gpui::ElementId>,
    text: &'static str,
    kind: Kind,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (bg, fg) = match kind {
        Kind::Primary => (Theme::ACCENT, Theme::BG),
        Kind::Secondary => (Theme::ROW, Theme::TEXT),
    };
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .h(px(40.))
        .px(px(18.))
        .rounded_full()
        .bg(bg)
        .text_size(px(14.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(fg)
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|d| d.opacity(0.85))
                .on_click(on_click)
        })
        .when(!enabled, |d| d.opacity(0.4))
        .child(text)
}
