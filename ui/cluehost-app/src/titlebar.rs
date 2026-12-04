//! The custom title bar: the window has no Windows caption (`appears_transparent`). A 40 px
//! row with the brand on the left (the mark, "ClueHost" and the host's version) and minimize,
//! maximize/restore and close on the right. Everything but the buttons drags the window.
//! It's all Windows hit-testing (`window_control_area`): dragging, double-click to maximize,
//! snap layouts over maximize and resizing at the edge are the system's; close sends
//! `WM_CLOSE` (`on_window_should_close`). The nav row sits under it, outside the drag area.

use crate::motion::{self, child_id, ease_to, hovered, mix, track_hover};
use crate::theme::Theme;
use crate::widgets::{icon, Icon};
use gpui::prelude::*;
use gpui::{div, img, px, App, FontWeight, Image, Pixels, Rgba, SharedString, Window, WindowControlArea};
use std::sync::Arc;

/// Height of the title bar (and of its buttons).
pub const HEIGHT: Pixels = px(40.);
/// Width of each caption button.
const BUTTON_WIDTH: Pixels = px(46.);
/// The caption glyphs: 15 px, as the mockup's.
const GLYPH: Pixels = px(15.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caption {
    Minimize,
    Maximize,
    Close,
}

impl Caption {
    const ALL: [Caption; 3] = [Caption::Minimize, Caption::Maximize, Caption::Close];

    /// The glyph; maximize shows "restore" while the window is maximized.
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

    /// The fill under the pointer: white 7 %, and coral for close (the destructive one).
    pub fn hover_bg(self) -> Rgba {
        match self {
            Caption::Close => Theme::ERROR,
            _ => Theme::HOVER_STRONG,
        }
    }

    /// The glyph under the pointer: white, and the dark ink on close's coral.
    pub fn hover_ink(self) -> Rgba {
        match self {
            Caption::Close => Theme::ON_ACCENT,
            _ => Theme::TEXT,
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

/// The title bar row. `version` is the host's ("Host 2026.12.1"), once connected.
pub fn title_bar(
    mark: Arc<Image>,
    version: Option<SharedString>,
    maximized: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .w_full()
        .h(HEIGHT)
        .child(
            div()
                .id("caption-drag")
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .gap(px(10.))
                .pl(px(14.))
                .window_control_area(WindowControlArea::Drag)
                .child(img(mark).flex_none().size(px(22.)).rounded(px(6.)))
                .child(
                    div()
                        .flex_none()
                        .font_family(Theme::FONT_DISPLAY)
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("ClueHost"),
                )
                .when_some(version, |d, v| {
                    d.child(
                        div()
                            .flex_none()
                            .pl(px(10.))
                            .border_l_1()
                            .border_color(Theme::LINE)
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::TEXT_DIM)
                            .child(v),
                    )
                }),
        )
        .children(Caption::ALL.map(|c| caption_button(c, maximized, window, cx)))
}

fn caption_button(c: Caption, maximized: bool, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let hover = hovered(c.id(), window, cx);
    let t = ease_to(child_id(c.id(), "hot"), hover.on, motion::HOVER_MS, window, cx);
    let el = div()
        .id(c.id())
        .occlude()
        .window_control_area(c.area())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(BUTTON_WIDTH)
        .h(HEIGHT)
        .bg(mix(motion::clear(c.hover_bg()), c.hover_bg(), t))
        .child(icon(c.icon(maximized), GLYPH, mix(Theme::TEXT_DIM, c.hover_ink(), t)));
    track_hover(el, &hover)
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
    fn close_hover_goes_coral() {
        assert_eq!(u32::from(Caption::Minimize.hover_bg()), 0xFFFFFF12);
        assert_eq!(u32::from(Caption::Maximize.hover_bg()), 0xFFFFFF12);
        assert_eq!(Caption::Close.hover_bg(), Theme::ERROR);
        assert_eq!(Caption::Close.hover_ink(), Theme::ON_ACCENT);
        assert_eq!(Caption::Minimize.hover_ink(), Theme::TEXT);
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
