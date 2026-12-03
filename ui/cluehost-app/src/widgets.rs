//! Piezas compartidas con el vocabulario de Clue: botones píldora, chips, filas de
//! preferencia, rótulos, el círculo de atajo y los íconos rellenos.

use crate::theme::Theme;
use gpui::prelude::*;
use gpui::{
    div, point, px, svg, App, BoxShadow, ClickEvent, Div, ElementId, Hsla, Pixels, Rgba,
    SharedString, Svg, Window,
};

/// Íconos Material Symbols rellenos (`assets/icons/*.svg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Link,
    Apps,
    Videocam,
    Monitor,
    Esports,
    Volume,
    Tune,
    Description,
    Build,
    More,
    Warning,
    Check,
    Tablet,
    Edit,
    LinkOff,
    CloudOff,
    Minimize,
    Maximize,
    Restore,
    Close,
    Expand,
    ArrowUp,
    ArrowDown,
    Delete,
    Image,
}

impl Icon {
    pub fn path(self) -> &'static str {
        match self {
            Icon::Link => "icons/link.svg",
            Icon::Apps => "icons/apps.svg",
            Icon::Videocam => "icons/videocam.svg",
            Icon::Monitor => "icons/monitor.svg",
            Icon::Esports => "icons/esports.svg",
            Icon::Volume => "icons/volume.svg",
            Icon::Tune => "icons/tune.svg",
            Icon::Description => "icons/description.svg",
            Icon::Build => "icons/build.svg",
            Icon::More => "icons/more.svg",
            Icon::Warning => "icons/warning.svg",
            Icon::Check => "icons/check.svg",
            Icon::Tablet => "icons/tablet.svg",
            Icon::Edit => "icons/edit.svg",
            Icon::LinkOff => "icons/linkoff.svg",
            Icon::CloudOff => "icons/cloudoff.svg",
            Icon::Minimize => "icons/minimize.svg",
            Icon::Maximize => "icons/maximize.svg",
            Icon::Restore => "icons/restore.svg",
            Icon::Close => "icons/close.svg",
            Icon::Expand => "icons/expand.svg",
            Icon::ArrowUp => "icons/arrowup.svg",
            Icon::ArrowDown => "icons/arrowdown.svg",
            Icon::Delete => "icons/delete.svg",
            Icon::Image => "icons/image.svg",
        }
    }
}

/// Ícono relleno de `size` px teñido con `color`.
pub fn icon(which: Icon, size: Pixels, color: Rgba) -> Svg {
    svg()
        .path(which.path())
        .flex_none()
        .size(size)
        .text_color(color)
}

/// Punto de estado de 8 px.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    /// En línea o listo: verde de Clue.
    Ok,
    /// Pedido de emparejamiento: acento.
    Request,
    /// Sin conexión: aro tenue.
    Off,
}

pub fn dot(kind: Dot) -> Div {
    let d = div().flex_none().size(px(8.)).rounded_full();
    match kind {
        Dot::Ok => d.bg(Theme::OK),
        Dot::Request => d.bg(Theme::ACCENT),
        Dot::Off => d.border(px(1.5)).border_color(Theme::TEXT_DIM),
    }
}

/// Chip de estado: radio 8, blanco 20 %, texto 13.
pub fn chip(lead: Option<Dot>, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .h(px(24.))
        .px(px(9.))
        .rounded(Theme::CHIP_RADIUS)
        .bg(Theme::CHIP)
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(Theme::TEXT)
        .whitespace_nowrap()
        .when_some(lead, |d, k| d.child(dot(k)))
        .child(text.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Píldora blanca con texto oscuro. Una por pantalla, nunca para lo destructivo.
    Primary,
    /// Píldora blanca 8 % con texto blanco.
    Secondary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    /// 48 px, texto 17.
    Regular,
    /// 40 px, texto 15.
    Small,
}

pub fn button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    kind: Kind,
    size: Size,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (h, pad, text_size) = match size {
        Size::Regular => (px(48.), px(28.), px(17.)),
        Size::Small => (px(40.), px(18.), px(15.)),
    };
    let base = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(h)
        .px(pad)
        .rounded(Theme::PILL_RADIUS)
        .text_size(text_size)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .whitespace_nowrap();
    let styled = match (kind, enabled) {
        (Kind::Primary, true) => base
            .bg(Theme::TEXT)
            .text_color(Theme::ON_PRIMARY)
            .hover(|d| d.bg(Theme::PRIMARY_HOVER))
            .active(|d| d.bg(Theme::PRIMARY_PRESS)),
        (Kind::Primary, false) => base.bg(Theme::PRIMARY_OFF).text_color(Theme::ON_PRIMARY),
        (Kind::Secondary, true) => base
            .bg(Theme::ROW)
            .text_color(Theme::TEXT)
            .hover(|d| d.bg(Theme::ROW_HOVER)),
        (Kind::Secondary, false) => base.bg(Theme::ROW).text_color(Theme::TEXT).opacity(0.55),
    };
    styled
        .when(enabled, |d| d.cursor_pointer().on_click(on_click))
        .child(text.into())
}

/// Fila de preferencia: 56 px, radio 14, blanco 8 %.
pub fn pref_row() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(14.))
        .h(Theme::ROW_HEIGHT)
        .pl(px(18.))
        .pr(px(8.))
        .rounded(Theme::CARD_RADIUS)
        .bg(Theme::ROW)
        .text_size(px(16.))
        .text_color(Theme::TEXT)
}

/// Rótulo de sección: texto tenue a la izquierda y un dato (la cuenta) a la derecha.
pub fn section_label(text: impl Into<SharedString>, aside: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .justify_between()
        .items_end()
        .mt(px(30.))
        .mb(px(12.))
        .mx(px(2.))
        .text_size(px(14.))
        .text_color(Theme::TEXT_DIM)
        .child(text.into())
        .child(aside.into())
}

/// Atajo de Clue: círculo blanco con la tecla en oscuro y la etiqueta al lado.
pub fn hint(
    id: impl Into<ElementId>,
    key: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(15.))
        .text_color(Theme::TEXT)
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(38.))
                .rounded_full()
                .bg(Theme::TEXT)
                .text_color(Theme::ON_PRIMARY)
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::BOLD)
                .child(key),
        )
        .child(label)
}

/// Glifo de advertencia tenue y texto blanco: los errores no tienen color propio.
pub fn alert(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_color(Theme::TEXT)
        .child(icon(Icon::Warning, px(20.), Theme::TEXT_DIM))
        .child(text.into())
}

/// Brillo de foco del mockup: anillo de acento de 4 px y halo `#E8F1FF` de 28 px.
/// Una sombra se pinta entera bajo el elemento, así que va sobre un fondo opaco.
pub fn focus_glow() -> Vec<BoxShadow> {
    vec![
        shadow(Theme::ACCENT_RING, px(0.), px(4.)),
        shadow(Theme::GLOW_SOFT, px(28.), px(0.)),
    ]
}

pub fn shadow(color: Rgba, blur: Pixels, spread: Pixels) -> BoxShadow {
    BoxShadow {
        color: Hsla::from(color),
        offset: point(px(0.), px(0.)),
        blur_radius: blur,
        spread_radius: spread,
        inset: false,
    }
}
