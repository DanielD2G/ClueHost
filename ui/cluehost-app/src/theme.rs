//! Visual tokens of the app: DroidDeck's "Graphite" theme (`ui/Theme.kt` of DroidDeck).
//! Flat graphite surfaces, one blue signal color, and green / amber / coral for status.
//! No other colors appear in the page code: everything comes from here.

use gpui::{px, Pixels, Rgba};

/// `0xRRGGBB` with alpha `a` (0..=255) as a constant `Rgba`.
const fn hex(rgb: u32, a: u8) -> Rgba {
    Rgba {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

/// `0xRRGGBB` at `percent` % alpha (rounded to the nearest 1/255).
const fn alpha(rgb: u32, percent: u32) -> Rgba {
    hex(rgb, ((percent * 255 + 50) / 100) as u8)
}

const ACCENT_RGB: u32 = 0x1A9FFF;
const WHITE_RGB: u32 = 0xFFFFFF;

pub struct Theme;

impl Theme {
    // Graphite palette.
    /// Window background `#0A0B0D`.
    pub const BG: Rgba = hex(0x0A0B0D, 0xFF);
    /// Panels, the rail, the footer and setting groups `#121417`.
    pub const SURFACE: Rgba = hex(0x121417, 0xFF);
    /// Fields, chips, menus, the tab strip and the off track of a toggle `#1A1D22`.
    pub const SURFACE_VARIANT: Rgba = hex(0x1A1D22, 0xFF);
    /// Group border, row dividers and the section hairline `#262A31`.
    pub const LINE: Rgba = hex(0x262A31, 0xFF);
    /// Field, chip and tab-strip border `#343A43`.
    pub const LINE2: Rgba = hex(0x343A43, 0xFF);
    /// Text `#F2F4F7`.
    pub const TEXT: Rgba = hex(0xF2F4F7, 0xFF);
    /// Hints, labels and section titles `#9AA3AF`.
    pub const TEXT_DIM: Rgba = hex(0x9AA3AF, 0xFF);
    /// The signal color `#1A9FFF`: selection, focus, primary buttons, toggles on.
    pub const ACCENT: Rgba = hex(ACCENT_RGB, 0xFF);
    /// Pressed primary `#1487DB`.
    pub const ACCENT_2: Rgba = hex(0x1487DB, 0xFF);
    /// Text on the accent `#03111F`.
    pub const ON_ACCENT: Rgba = hex(0x03111F, 0xFF);
    /// Connected, ready, success `#4CD37F`.
    pub const GOOD: Rgba = hex(0x4CD37F, 0xFF);
    /// Degraded, needs attention `#FFB547`.
    pub const WARNING: Rgba = hex(0xFFB547, 0xFF);
    /// Offline and destructive actions only (unpair, delete, restart) `#FF8A80`.
    pub const ERROR: Rgba = hex(0xFF8A80, 0xFF);

    // Derived.
    /// Selection fill (the rail pill): accent at 14 %.
    pub const SELECTED: Rgba = alpha(ACCENT_RGB, 14);
    /// Highlighted row: accent at 10 %.
    pub const HIGHLIGHT: Rgba = alpha(ACCENT_RGB, 10);
    /// A tab under the pointer: accent at 16 %.
    pub const TAB_HOVER: Rgba = alpha(ACCENT_RGB, 16);
    /// Menu and popover border: accent at 22 %.
    pub const MENU_BORDER: Rgba = alpha(ACCENT_RGB, 22);
    /// Edge of a destructive confirm sheet: coral at 45 %.
    pub const DANGER_LINE: Rgba = alpha(0xFF8A80, 45);
    /// Rail item and caption button under the pointer: white 5 %.
    pub const HOVER: Rgba = alpha(WHITE_RGB, 5);
    /// Menu item, list row and secondary button under the pointer: white 7 %.
    pub const HOVER_STRONG: Rgba = alpha(WHITE_RGB, 7);
    /// Soft drop shadow under menus and popovers: black 55 %.
    pub const SHADOW: Rgba = alpha(0x000000, 55);
    /// Opacity of anything disabled.
    pub const DISABLED: f32 = 0.45;

    // Shapes.
    /// Setting group (and card) radius: 14 px.
    pub const GROUP_RADIUS: Pixels = px(14.);
    /// Row, menu and tab-strip radius: 12 px.
    pub const ROW_RADIUS: Pixels = px(12.);
    /// Value chip, input and button radius: 10 px.
    pub const FIELD_RADIUS: Pixels = px(10.);
    /// Menu item radius: 8 px.
    pub const MENU_ITEM_RADIUS: Pixels = px(8.);
    /// Rail item radius: 14 px.
    pub const RAIL_RADIUS: Pixels = px(14.);
    /// Minimum height of a value chip (and of the controls that sit next to it).
    pub const CONTROL_HEIGHT: Pixels = px(44.);

    // Type (Segoe UI Variable on Windows 11).
    /// Titles.
    pub const FONT_DISPLAY: &str = "Segoe UI Variable Display";
    /// Body.
    pub const FONT_TEXT: &str = "Segoe UI Variable Text";
    /// Big page title.
    pub const TITLE_SIZE: Pixels = px(27.);
    /// Logs, keycaps, addresses and paths.
    pub const FONT_MONO: &str = "Cascadia Mono";

    // Library layout (the Steam-style "Library" mockup).
    /// Soft status fills: chips, the pending row's tile, the Delete hover.
    pub const GOOD_SOFT: Rgba = alpha(0x4CD37F, 14);
    pub const WARNING_SOFT: Rgba = alpha(0xFFB547, 14);
    pub const ERROR_SOFT: Rgba = alpha(0xFF8A80, 12);
    /// Controls of the library layout: buttons, fields, selects, list rows.
    pub const CTL_RADIUS: Pixels = px(8.);
    /// Cards of the detail pane.
    pub const CARD_RADIUS: Pixels = px(14.);
}

/// The gpui-component theme (tooltips, text inputs' caret and selection) in Graphite.
pub fn apply_component_theme(cx: &mut gpui::App) {
    use gpui::Hsla;
    gpui::component::Theme::update(cx, |t| {
        t.colors.background = Hsla::from(Theme::BG);
        t.colors.foreground = Hsla::from(Theme::TEXT);
        t.colors.muted_foreground = Hsla::from(Theme::TEXT_DIM);
        t.colors.popover = Hsla::from(Theme::SURFACE_VARIANT);
        t.colors.popover_foreground = Hsla::from(Theme::TEXT);
        t.colors.border = Hsla::from(Theme::LINE2);
        t.colors.primary = Hsla::from(Theme::ACCENT);
        t.colors.primary_foreground = Hsla::from(Theme::ON_ACCENT);
        t.colors.caret = Hsla::from(Theme::ACCENT);
        t.colors.selection = Hsla::from(alpha(ACCENT_RGB, 35));
        t.colors.ring = Hsla::from(Theme::ACCENT);
        t.radius = px(8.);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_match_graphite() {
        assert_eq!(u32::from(Theme::BG), 0x0A0B0DFF);
        assert_eq!(u32::from(Theme::SURFACE), 0x121417FF);
        assert_eq!(u32::from(Theme::SURFACE_VARIANT), 0x1A1D22FF);
        assert_eq!(u32::from(Theme::LINE), 0x262A31FF);
        assert_eq!(u32::from(Theme::LINE2), 0x343A43FF);
        assert_eq!(u32::from(Theme::TEXT), 0xF2F4F7FF);
        assert_eq!(u32::from(Theme::TEXT_DIM), 0x9AA3AFFF);
        assert_eq!(u32::from(Theme::ACCENT), 0x1A9FFFFF);
        assert_eq!(u32::from(Theme::ACCENT_2), 0x1487DBFF);
        assert_eq!(u32::from(Theme::ON_ACCENT), 0x03111FFF);
        assert_eq!(u32::from(Theme::GOOD), 0x4CD37FFF);
        assert_eq!(u32::from(Theme::WARNING), 0xFFB547FF);
        assert_eq!(u32::from(Theme::ERROR), 0xFF8A80FF);
    }

    #[test]
    fn derived_alphas() {
        // 14 % → 36/255, 10 % → 26, 16 % → 41, 22 % → 56, 5 % → 13, 7 % → 18.
        assert_eq!(u32::from(Theme::SELECTED), 0x1A9FFF24);
        assert_eq!(u32::from(Theme::HIGHLIGHT), 0x1A9FFF1A);
        assert_eq!(u32::from(Theme::TAB_HOVER), 0x1A9FFF29);
        assert_eq!(u32::from(Theme::MENU_BORDER), 0x1A9FFF38);
        assert_eq!(u32::from(Theme::HOVER), 0xFFFFFF0D);
        assert_eq!(u32::from(Theme::HOVER_STRONG), 0xFFFFFF12);
        // The mockup's soft fills: 14 % → 36, 12 % → 31.
        assert_eq!(u32::from(Theme::GOOD_SOFT), 0x4CD37F24);
        assert_eq!(u32::from(Theme::WARNING_SOFT), 0xFFB54724);
        assert_eq!(u32::from(Theme::ERROR_SOFT), 0xFF8A801F);
    }
}
