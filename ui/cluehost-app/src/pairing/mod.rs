//! Sección Emparejar, diseño "Momento". Dos modos:
//! - Reposo: estado grande ("Esperando solicitud"), dispositivos emparejados como filas
//!   con menú "⋯", y "Desemparejar todos" con confirmación en línea.
//! - Escena: mientras hay un pedido, la ventana entera pide el PIN (sin nav ni pie).
//!   Se envía solo al 4.º dígito; Esc o "Ahora no" la cierran localmente.

pub mod model;

use crate::theme::Theme;
use crate::widgets::{
    alert, button, chip, focus_glow, hint, icon, pref_row, section_label, Dot, Icon, Kind, Size,
};
use cluehost_client::ClientHandle;
use cluehost_proto::ErrorBody;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::*;
use gpui::{
    anchored, deferred, div, img, linear_color_stop, linear_gradient, px, Anchor, Animation,
    AnimationExt, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, ObjectFit, SharedString, StyledImage, Subscription, Window,
};
use model::*;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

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
    /// Enfocar el PIN en el próximo render (la escena todavía no estaba montada).
    focus_pin_on_render: bool,
    name: Entity<InputState>,
    /// Nombre del host conectado (chip y línea de estado); `None` sin conexión.
    host: Option<SharedString>,
    rename: Option<Rename>,
    /// Fila con el menú "⋯" abierto.
    menu_for: Option<String>,
    /// El menú se cerró con el mismo clic que llega al "⋯": no reabrirlo.
    menu_closed: Option<(String, Instant)>,
    confirm_unpair_all: bool,
    /// Respuestas de `clients.list` viejas se descartan.
    list_generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PairingEvent> for PairingView {}

impl PairingView {
    pub fn new(client: ClientHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(NAME_DEFAULT));
        let subscription =
            cx.subscribe_in(
                &name,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(cx),
                    InputEvent::Change | InputEvent::Focus | InputEvent::Blur => cx.notify(),
                },
            );
        // Al activarse o desactivarse la ventana, las animaciones arrancan o se quedan quietas.
        let activation = cx.observe_window_activation(window, |_, _, cx| cx.notify());
        PairingView {
            client,
            model: PairingModel::default(),
            pin: PinEntry::default(),
            pin_focus: cx.focus_handle(),
            focus_pin_on_render: false,
            name,
            host: None,
            rename: None,
            menu_for: None,
            menu_closed: None,
            confirm_unpair_all: false,
            list_generation: 0,
            _subscriptions: vec![subscription, activation],
        }
    }

    pub fn mode(&self) -> Mode {
        self.model.mode()
    }

    /// Pedido cerrado con "Ahora no": la píldora "1 solicitud" del nav.
    pub fn has_waiting_request(&self) -> bool {
        self.model.has_waiting_request()
    }

    /// Ver [`PairingModel::should_animate`].
    pub fn should_animate(&self, window_active: bool) -> bool {
        self.model.should_animate(window_active)
    }

    /// Cambio de conexión del pipe: al conectar pide el pedido pendiente y la lista.
    pub fn set_host(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        let connected = host.is_some();
        self.host = host.map(SharedString::from);
        self.model.set_connected(connected);
        if connected {
            self.refresh_pending(cx);
            self.refresh_clients(cx);
        } else {
            self.rename = None;
            self.menu_for = None;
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
        self.focus_pin_on_render = true;
        window.focus(&self.pin_focus, cx);
        cx.notify();
    }

    /// La píldora del nav (o "Ingresar PIN") vuelve a abrir la escena.
    pub fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model.reopen();
        self.pin.clear();
        self.menu_for = None;
        self.focus_pin(window, cx);
    }

    /// "Ahora no" o Esc: no hay rechazo en el protocolo, el pedido queda en el nav.
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.model.dismiss();
        self.pin.clear();
        cx.notify();
    }

    fn start_pending(&mut self, cx: &mut Context<Self>) {
        if self.model.start_pending() {
            self.pin.clear();
            self.menu_for = None;
            self.confirm_unpair_all = false;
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

    fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let args = json!({ "pin": self.pin.value(), "name": self.name_value(cx) });
        self.model.begin_submit();
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("pairing.submit_pin", args).await;
            this.update(cx, |this, cx| {
                // Tanto el éxito como el error vacían las casillas.
                this.pin.clear();
                if let Some(token) = this.model.on_submit_result(&result) {
                    this.refresh_clients(cx);
                    this.expire_success_later(token, cx);
                }
                // Un `pairing.pin_required` que llegó durante el envío se ignoró: el host
                // dice si queda otro pedido.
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

    /// Llamada de la lista (desemparejar, renombrar, desemparejar todos). Una a la vez y
    /// nunca durante un envío de PIN. Devuelve si arrancó.
    fn list_call(&mut self, cmd: &'static str, args: Value, cx: &mut Context<Self>) -> bool {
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
                this.refresh_clients(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
        true
    }

    fn start_rename(
        &mut self,
        uuid: String,
        current: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_for = None;
        let input = cx.new(|cx| InputState::new(window, cx).default_value(current));
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => this.commit_rename(cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            );
        input.update(cx, |s, cx| s.focus(window, cx));
        self.rename = Some(Rename {
            uuid,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Con un nombre inválido el campo sigue abierto (y la confirmación atenuada).
    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        let name = rename.input.read(cx).value().trim().to_owned();
        if !rename_can_commit(&name) {
            return;
        }
        let uuid = rename.uuid.clone();
        let unchanged = self
            .model
            .clients
            .iter()
            .any(|c| c.uuid == uuid && c.name == name);
        if unchanged {
            self.rename = None;
            cx.notify();
            return;
        }
        let args = json!({ "uuid": uuid, "name": name });
        if !self.list_call("clients.rename", args, cx) {
            return; // otra llamada en curso: sigue editando
        }
        self.rename = None;
        // Se ve enseguida; si falla, la lista se vuelve a pedir.
        if let Some(client) = self.model.clients.iter_mut().find(|c| c.uuid == uuid) {
            client.name = name;
        }
        cx.notify();
    }

    fn toggle_menu(&mut self, uuid: &str, cx: &mut Context<Self>) {
        let just_closed = self
            .menu_closed
            .take()
            .is_some_and(|(u, at)| u == uuid && at.elapsed() < Duration::from_millis(500));
        self.menu_for = if just_closed || self.menu_for.as_deref() == Some(uuid) {
            None
        } else {
            Some(uuid.to_owned())
        };
        self.confirm_unpair_all = false;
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
                _ if !(m.control || m.alt || m.platform) => {
                    // `key_char` es lo tecleado; si falta, `key` vale solo si es un carácter.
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
                        return; // ni Tab ni Esc ni letras: siguen su camino
                    }
                    complete = self.pin.push(c);
                    self.model.on_typing();
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        if complete
            && self
                .model
                .should_auto_submit(&self.pin.value(), &self.name_value(cx))
        {
            self.submit(cx);
        }
        cx.notify();
    }

    // ---------- Escena ----------

    fn render_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if std::mem::take(&mut self.focus_pin_on_render) {
            window.focus(&self.pin_focus, cx);
        }
        let success = self.model.is_success();
        let column = if success {
            self.render_success(cx)
        } else {
            self.render_stage_form(window, cx)
        };
        let status = format!("{} · conectado", self.host.clone().unwrap_or_default());
        div()
            .id("stage")
            .relative()
            .size_full()
            .bg(Theme::BG)
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.dismiss(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                img("bg/stage.png")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(24.))
                    .pb(px(40.))
                    .child(column),
            )
            .child(
                div()
                    .absolute()
                    .left(px(32.))
                    .bottom(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(Theme::TEXT_DIM)
                    .child(crate::widgets::dot(Dot::Ok))
                    .child(status),
            )
            .child(div().absolute().right(px(32.)).bottom(px(24.)).child(hint(
                "esc-hint",
                ESC_KEY,
                if success { BACK } else { LATER_BUTTON },
                cx.listener(|this, _, _, cx| this.dismiss(cx)),
            )))
            .into_any_element()
    }

    fn render_stage_form(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let name_valid = name_is_valid(&self.name_value(cx));
        let line = match self.model.stage_line(self.pin.is_complete(), name_valid) {
            StageLine::Hint(t) | StageLine::Busy(t) => div()
                .text_color(Theme::TEXT_DIM)
                .child(t)
                .into_any_element(),
            StageLine::Alert(t) => alert(t).into_any_element(),
        };
        let can_submit = self.can_submit(cx);
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(chip(Some(Dot::Request), STAGE_CHIP))
            .child(
                div()
                    .mt(px(18.))
                    .mb(px(34.))
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(34.))
                    .line_height(px(41.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(Theme::TEXT)
                    .child(STAGE_TITLE),
            )
            .child(self.render_pin(window, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_h(px(26.))
                    .mt(px(16.))
                    .mb(px(18.))
                    .text_size(px(15.))
                    .child(line),
            )
            .child(self.render_name_row(window, cx))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .mt(px(28.))
                    .child(button(
                        "pair",
                        PAIR_BUTTON,
                        Kind::Primary,
                        Size::Regular,
                        can_submit,
                        cx.listener(|this, _, _, cx| this.submit(cx)),
                    ))
                    .child(button(
                        "later",
                        LATER_BUTTON,
                        Kind::Secondary,
                        Size::Regular,
                        true,
                        cx.listener(|this, _, _, cx| this.dismiss(cx)),
                    )),
            )
            .into_any_element()
    }

    fn render_success(&self, cx: &App) -> AnyElement {
        let name = self.name_value(cx);
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(icon(Icon::Check, px(84.), Theme::OK))
            .child(
                div()
                    .mt(px(20.))
                    .mb(px(6.))
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(34.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(PAIRED_OK),
            )
            .child(
                div()
                    .mb(px(30.))
                    .text_size(px(16.))
                    .text_color(Theme::TEXT_DIM)
                    .child(if name.is_empty() {
                        NAME_DEFAULT.to_owned()
                    } else {
                        name
                    }),
            )
            .into_any_element()
    }

    fn render_pin(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.pin_focus.is_focused(window);
        let busy = self.model.busy;
        let animate = self.model.should_animate(window.is_window_active());
        let row = div()
            .id("pin")
            .track_focus(&self.pin_focus)
            .relative()
            .flex()
            .gap(px(16.))
            .on_key_down(cx.listener(Self::on_pin_key))
            .children((0..PIN_LEN).map(|i| {
                let digit = self.pin.digits[i];
                let active = focused && !busy && self.pin.active == i;
                // Fondo opaco bajo el blanco 8 %: el brillo (sombra) se pinta entero bajo
                // la casilla y se vería a través de ella.
                div()
                    .id(("pin-box", i))
                    .size(px(96.))
                    .rounded(Theme::FIELD_RADIUS)
                    .bg(Theme::BG_GLOW)
                    .when(active, |d| d.shadow(focus_glow()))
                    .cursor_text()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pin.set_active(i);
                        window.focus(&this.pin_focus, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(Theme::FIELD_RADIUS)
                            .bg(if digit.is_some() {
                                Theme::ROW_HOVER
                            } else {
                                Theme::ROW
                            })
                            .map(|d| {
                                if active {
                                    d.border_2().border_color(Theme::ACCENT)
                                } else {
                                    d.border_1().border_color(Theme::FIELD_BORDER)
                                }
                            })
                            .font_family(Theme::FONT_DISPLAY)
                            .text_size(px(46.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(if busy { Theme::TEXT_DIM } else { Theme::TEXT })
                            .map(|d| match digit {
                                Some(c) => d.child(c.to_string()),
                                None if active => d.child(caret(animate)),
                                None => d,
                            }),
                    )
            }));
        let shake = self.model.shake;
        if shake == 0 {
            return row.into_any_element();
        }
        // Sacudida horizontal de ~0,4 s, reiniciada con cada PIN rechazado.
        row.with_animation(
            ("shake", shake),
            Animation::new(Duration::from_millis(420)),
            |d, t| d.left(px(shake_offset(t))),
        )
        .into_any_element()
    }

    fn render_name_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.name.read(cx).focus_handle(cx).is_focused(window);
        div()
            .id("name-row")
            .flex()
            .items_center()
            .gap(px(12.))
            .w(px(432.))
            .h(Theme::ROW_HEIGHT)
            .px(px(18.))
            .rounded(Theme::CARD_RADIUS)
            .bg(Theme::ROW)
            .border_2()
            .border_color(if focused {
                Theme::ACCENT
            } else {
                gpui::transparent_black().into()
            })
            .cursor_text()
            .on_click(cx.listener(|this, _, window, cx| {
                this.name.update(cx, |s, cx| s.focus(window, cx));
            }))
            .child(
                div()
                    .flex_none()
                    .text_size(px(15.))
                    .text_color(Theme::TEXT_DIM)
                    .child(NAME_LABEL),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(16.))
                    .text_color(Theme::TEXT)
                    .child(Input::new(&self.name).appearance(false).text_right()),
            )
            .child(icon(Icon::Edit, px(20.), Theme::TEXT_DIM))
    }

    // ---------- Reposo ----------

    fn render_rest(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let count = self.model.clients.len();
        div()
            .id("rest")
            .flex()
            .flex_col()
            .w_full()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape"
                    && (this.menu_for.is_some() || this.confirm_unpair_all)
                {
                    this.menu_for = None;
                    this.confirm_unpair_all = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .mb(px(20.))
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(24.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(TITLE),
            )
            .child(self.render_hero(self.model.should_animate(window.is_window_active()), cx))
            .children(self.render_message())
            .child(section_label(PAIRED_LABEL, count.to_string()))
            .child(self.render_rows(window, cx))
            .children(self.render_unpair_all(cx))
            .into_any_element()
    }

    fn render_hero(&self, animate: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (lead, chip_text, title, body, glyph, still): (_, SharedString, _, _, _, _) =
            if !self.model.connected {
                (
                    Dot::Off,
                    OFFLINE_CHIP.into(),
                    OFFLINE_TITLE,
                    OFFLINE_BODY,
                    Icon::CloudOff,
                    true,
                )
            } else if self.model.has_waiting_request() {
                (
                    Dot::Request,
                    REQUEST_CHIP.into(),
                    REQUEST_TITLE,
                    REQUEST_BODY,
                    Icon::Tablet,
                    false,
                )
            } else {
                let host = self.host.clone().unwrap_or_default();
                (
                    Dot::Ok,
                    host,
                    WAITING_TITLE,
                    WAITING_BODY,
                    Icon::Tablet,
                    false,
                )
            };
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(28.))
            .min_h(px(168.))
            .px(px(34.))
            .py(px(26.))
            .rounded(Theme::CARD_RADIUS)
            .bg(linear_gradient(
                300.,
                linear_color_stop(Theme::CARD_GRAD_B, 0.),
                linear_color_stop(Theme::CARD_GRAD_A, 1.),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .flex_1()
                    .min_w_0()
                    .child(chip(Some(lead), chip_text))
                    .child(
                        div()
                            .mt(px(14.))
                            .mb(px(8.))
                            .font_family(Theme::FONT_DISPLAY)
                            .text_size(px(30.))
                            .line_height(px(35.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .text_color(Theme::TEXT_DIM)
                            .child(body),
                    )
                    .when(self.model.has_waiting_request(), |d| {
                        d.child(div().mt(px(18.)).child(button(
                            "open-pin",
                            OPEN_PIN,
                            Kind::Primary,
                            Size::Small,
                            true,
                            cx.listener(|this, _, window, cx| this.reopen(window, cx)),
                        )))
                    }),
            )
            .child(beacon(glyph, still || !animate))
    }

    fn render_message(&self) -> Option<impl IntoElement> {
        let line = match self.model.message? {
            Message::Ok(t) => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon(Icon::Check, px(20.), Theme::OK))
                .child(t),
            Message::Error(t) => alert(t),
        };
        Some(line.mt(px(16.)).mx(px(2.)).text_size(px(15.)))
    }

    fn render_rows(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.model.connected;
        let list = div().flex().flex_col().gap(px(8.));
        if self.model.clients.is_empty() {
            return list.child(
                pref_row()
                    .bg(Theme::ROW_DIM)
                    .text_color(Theme::TEXT_DIM)
                    .child(EMPTY_LIST),
            );
        }
        list.children(self.model.clients.iter().map(|c| {
            let editing = self.rename.as_ref().filter(|r| r.uuid == c.uuid);
            let row = pref_row().when(!enabled, |d| d.opacity(0.55)).child(icon(
                Icon::Tablet,
                px(24.),
                Theme::TEXT_DIM,
            ));
            match editing {
                Some(r) => {
                    let can_commit = rename_can_commit(r.input.read(cx).value().as_ref());
                    row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                                if e.keystroke.key == "escape" {
                                    this.rename = None;
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            }))
                            .child(rename_field(&r.input, window, cx)),
                    )
                    .child(
                        div()
                            .id("rename-ok")
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(40.))
                            .rounded_full()
                            .map(|d| {
                                if can_commit {
                                    d.cursor_pointer()
                                        .hover(|d| d.bg(Theme::ROW))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.commit_rename(cx)),
                                        )
                                        .child(icon(Icon::Check, px(24.), Theme::TEXT))
                                } else {
                                    d.child(icon(Icon::Check, px(24.), Theme::TEXT_FAINT))
                                }
                            }),
                    )
                }
                None => {
                    let open = self.menu_for.as_deref() == Some(c.uuid.as_str());
                    row.child(div().flex_1().min_w_0().truncate().child(c.name.clone()))
                        .when(c.connected && enabled, |d| {
                            d.child(chip(Some(Dot::Ok), CONNECTED_BADGE))
                        })
                        .child(self.render_more(c, open, enabled, cx))
                }
            }
        }))
    }

    fn render_more(
        &self,
        c: &cluehost_proto::Client,
        open: bool,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let uuid = c.uuid.clone();
        let more = div()
            .id(SharedString::from(format!("more-{}", c.uuid)))
            .flex()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded_full()
            .when(open, |d| d.bg(Theme::CHIP))
            .map(|d| {
                if enabled {
                    d.cursor_pointer()
                        .hover(|d| d.bg(Theme::ROW))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(&uuid, cx)))
                        .child(icon(
                            Icon::More,
                            px(24.),
                            if open { Theme::TEXT } else { Theme::TEXT_DIM },
                        ))
                } else {
                    d.child(icon(Icon::More, px(24.), Theme::TEXT_DIM))
                }
            });
        div().relative().flex_none().child(more).when(open, |d| {
            d.child(
                div().absolute().right_0().top_full().child(deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .snap_to_window_with_margin(px(8.))
                        .child(self.render_menu(c, cx)),
                )),
            )
        })
    }

    fn render_menu(&self, c: &cluehost_proto::Client, cx: &mut Context<Self>) -> impl IntoElement {
        let (rename_uuid, rename_name) = (c.uuid.clone(), c.name.clone());
        let (unpair_uuid, closed_uuid) = (c.uuid.clone(), c.uuid.clone());
        div()
            .id("row-menu")
            .occlude()
            .flex()
            .flex_col()
            .min_w(px(210.))
            .p(px(6.))
            .rounded(Theme::CARD_RADIUS)
            .bg(Theme::SURFACE_95)
            .border_1()
            .border_color(Theme::DIALOG_BORDER)
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                this.menu_for = None;
                this.menu_closed = Some((closed_uuid.clone(), Instant::now()));
                cx.notify();
            }))
            .child(menu_item(
                "menu-rename",
                Icon::Edit,
                RENAME,
                cx.listener(move |this, _, window, cx| {
                    this.start_rename(rename_uuid.clone(), rename_name.clone(), window, cx)
                }),
            ))
            .child(menu_item(
                "menu-unpair",
                Icon::LinkOff,
                UNPAIR,
                cx.listener(move |this, _, _, cx| {
                    this.menu_for = None;
                    this.list_call("clients.unpair", json!({ "uuid": unpair_uuid }), cx);
                    cx.notify();
                }),
            ))
    }

    fn render_unpair_all(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let n = self.model.clients.len();
        if n == 0 {
            return None;
        }
        let enabled = self.model.connected;
        if self.confirm_unpair_all {
            let question = unpair_all_confirm(n);
            return Some(
                pref_row()
                    .mt(px(8.))
                    .gap(px(8.))
                    .bg(Theme::ROW_DIM)
                    .child(div().flex_1().min_w_0().truncate().child(question))
                    .child(button(
                        "unpair-all-cancel",
                        CANCEL,
                        Kind::Secondary,
                        Size::Small,
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.confirm_unpair_all = false;
                            cx.notify();
                        }),
                    ))
                    // Lo destructivo nunca es el botón primario.
                    .child(button(
                        "unpair-all-confirm",
                        UNPAIR_ALL,
                        Kind::Secondary,
                        Size::Small,
                        enabled,
                        cx.listener(|this, _, _, cx| {
                            if this.list_call("clients.unpair_all", json!({}), cx) {
                                this.confirm_unpair_all = false;
                            }
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            );
        }
        Some(
            pref_row()
                .id("unpair-all")
                .mt(px(8.))
                .bg(Theme::ROW_DIM)
                .text_color(Theme::TEXT_DIM)
                .map(|d| {
                    if enabled {
                        d.cursor_pointer()
                            .hover(|d| d.bg(Theme::ROW).text_color(Theme::TEXT))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_unpair_all = true;
                                this.menu_for = None;
                                cx.notify();
                            }))
                    } else {
                        d.opacity(0.55)
                    }
                })
                .child(icon(Icon::LinkOff, px(20.), Theme::TEXT_DIM))
                .child(UNPAIR_ALL)
                .into_any_element(),
        )
    }
}

impl Render for PairingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.model.mode() {
            Mode::Stage => self.render_stage(window, cx),
            Mode::Reposo => self.render_rest(window, cx),
        }
    }
}

fn log_error(cmd: &str, e: &ErrorBody) {
    eprintln!("{cmd}: {}: {}", e.code, e.message);
}

/// Desplazamiento de la sacudida en `t` (0..=1), con los cuadros clave del mockup.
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

/// Cursor de la casilla activa: barra de acento que parpadea.
/// Quieto (siempre visible) con la ventana inactiva.
fn caret(animate: bool) -> AnyElement {
    let bar = div().w(px(2.)).h(px(40.)).rounded(px(1.)).bg(Theme::ACCENT);
    if !animate {
        return bar.into_any_element();
    }
    bar.with_animation(
        "caret",
        Animation::new(Duration::from_millis(1050))
            .repeat()
            .with_steps(2),
        |d, t| d.opacity(if t < 0.5 { 1. } else { 0. }),
    )
    .into_any_element()
}

/// Faro del estado: núcleo con el glifo y dos aros que respiran (quietos sin conexión).
fn beacon(glyph: Icon, still: bool) -> impl IntoElement {
    const BOX: f32 = 120.;
    const CORE: f32 = 76.;
    let ring = |phase: f32| -> AnyElement {
        let base = div()
            .absolute()
            .rounded_full()
            .border_1()
            .border_color(Theme::GLOW_SOFT);
        let at = |d: gpui::Div, size: f32| {
            let off = (BOX - size) / 2.;
            d.size(px(size)).left(px(off)).top(px(off))
        };
        if still {
            return at(base, CORE).opacity(0.25).into_any_element();
        }
        base.with_animation(
            ("ring", (phase * 10.) as usize),
            Animation::new(Duration::from_millis(3400))
                .repeat()
                .with_max_fps(30.),
            move |d, t| {
                let t = (t + phase) % 1.;
                let e = 1. - (1. - t) * (1. - t); // ease-out
                at(d, CORE * (1. + 0.55 * e)).opacity(0.7 * (1. - e))
            },
        )
        .into_any_element()
    };
    div()
        .relative()
        .flex_none()
        .size(px(BOX))
        .child(ring(0.))
        .child(ring(0.5))
        .child(
            div()
                .absolute()
                .left(px((BOX - CORE) / 2.))
                .top(px((BOX - CORE) / 2.))
                .size(px(CORE))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(Theme::ROW)
                .border_1()
                .border_color(Theme::DIALOG_BORDER)
                .child(icon(glyph, px(34.), Theme::TEXT)),
        )
}

fn menu_item(
    id: &'static str,
    glyph: Icon,
    text: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .h(px(44.))
        .px(px(12.))
        .rounded(px(10.))
        .text_size(px(15.))
        .text_color(Theme::TEXT)
        .cursor_pointer()
        .hover(|d| d.bg(Theme::ROW))
        .on_click(on_click)
        .child(icon(glyph, px(20.), Theme::TEXT_DIM))
        .child(text)
}

/// Campo del renombre en línea: radio 16, blanco 8 %, borde de acento de 2 px (tenue si el
/// nombre no vale).
fn rename_field(state: &Entity<InputState>, window: &Window, cx: &App) -> impl IntoElement {
    let valid = rename_can_commit(state.read(cx).value().as_ref());
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    div()
        .flex()
        .items_center()
        .h(px(40.))
        .px(px(12.))
        .rounded(Theme::FIELD_RADIUS)
        .bg(Theme::ROW)
        .border_2()
        .border_color(if valid && focused {
            Theme::ACCENT
        } else {
            Theme::FIELD_BORDER
        })
        .text_size(px(16.))
        .text_color(Theme::TEXT)
        .child(Input::new(state).appearance(false))
}
