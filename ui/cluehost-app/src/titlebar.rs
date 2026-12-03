//! Barra de título propia: la ventana no lleva la de Windows (`appears_transparent`).
//! Una franja de 40 px arriba arrastra la ventana y, a la derecha, minimizar,
//! maximizar/restaurar y cerrar. Todo es hit-testing de Windows (`window_control_area`):
//! arrastrar, doble clic para maximizar, snap layouts sobre maximizar y el redimensionado
//! del borde los resuelve el sistema; cerrar manda `WM_CLOSE` (`on_window_should_close`).

use crate::theme::Theme;
use crate::widgets::{icon, Icon};
use gpui::prelude::*;
use gpui::{div, px, Pixels, Rgba, WindowControlArea};

/// Alto de la franja de arrastre (y de los botones).
pub const HEIGHT: Pixels = px(40.);
/// Ancho de cada botón de la ventana.
const BUTTON_WIDTH: Pixels = px(46.);
/// Glifo de 24 px de grilla dibujado a 18: la cruz mide ~10 px, como la de Windows.
const GLYPH: Pixels = px(18.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caption {
    Minimize,
    Maximize,
    Close,
}

impl Caption {
    const ALL: [Caption; 3] = [Caption::Minimize, Caption::Maximize, Caption::Close];

    /// El glifo; maximizar muestra "restaurar" con la ventana maximizada.
    pub fn icon(self, maximized: bool) -> Icon {
        match self {
            Caption::Minimize => Icon::Minimize,
            Caption::Maximize if maximized => Icon::Restore,
            Caption::Maximize => Icon::Maximize,
            Caption::Close => Icon::Close,
        }
    }

    pub fn area(self) -> WindowControlArea {
        match self {
            Caption::Minimize => WindowControlArea::Min,
            Caption::Maximize => WindowControlArea::Max,
            Caption::Close => WindowControlArea::Close,
        }
    }

    pub fn hover_bg(self) -> Rgba {
        match self {
            Caption::Close => Theme::CAPTION_CLOSE_HOVER,
            _ => Theme::CAPTION_HOVER,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Caption::Minimize => "caption-min",
            Caption::Maximize => "caption-max",
            Caption::Close => "caption-close",
        }
    }
}

/// La franja entera, para poner encima de todo (posición absoluta arriba).
/// Arrastre y botones no se superponen; además cada uno tapa lo de abajo, así el
/// hit-test de Windows ve un solo control por punto.
pub fn title_bar(maximized: bool) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(HEIGHT)
        .flex()
        .child(
            div()
                .id("caption-drag")
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag)
                // La rueda sigue llegando al contenido que pase por debajo.
                .block_mouse_except_scroll(),
        )
        .children(Caption::ALL.map(|c| caption_button(c, maximized)))
}

fn caption_button(c: Caption, maximized: bool) -> impl IntoElement {
    div()
        .id(c.id())
        .group(c.id())
        .occlude()
        .window_control_area(c.area())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(BUTTON_WIDTH)
        .h(HEIGHT)
        .hover(move |d| d.bg(c.hover_bg()))
        .child(
            icon(c.icon(maximized), GLYPH, Theme::TEXT_DIM)
                .group_hover(c.id(), |s| s.text_color(Theme::TEXT)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximize_shows_restore_when_maximized() {
        assert_eq!(Caption::Maximize.icon(false), Icon::Maximize);
        assert_eq!(Caption::Maximize.icon(true), Icon::Restore);
        assert_eq!(Caption::Minimize.icon(true), Icon::Minimize);
        assert_eq!(Caption::Close.icon(true), Icon::Close);
    }

    #[test]
    fn buttons_map_to_windows_hit_test_areas() {
        assert_eq!(Caption::Minimize.area(), WindowControlArea::Min);
        assert_eq!(Caption::Maximize.area(), WindowControlArea::Max);
        assert_eq!(Caption::Close.area(), WindowControlArea::Close);
    }

    #[test]
    fn close_hover_is_brighter_white_not_red() {
        assert_eq!(u32::from(Caption::Minimize.hover_bg()), 0xFFFFFF14);
        assert_eq!(u32::from(Caption::Maximize.hover_bg()), 0xFFFFFF14);
        assert_eq!(u32::from(Caption::Close.hover_bg()), 0xFFFFFF24);
    }

    #[test]
    fn caption_icons_are_embedded() {
        use gpui::AssetSource;
        for c in Caption::ALL {
            for maximized in [false, true] {
                let svg = crate::assets::AppAssets
                    .load(c.icon(maximized).path())
                    .unwrap()
                    .expect("caption icon is embedded");
                assert!(svg.starts_with(b"<svg"));
            }
        }
    }
}
