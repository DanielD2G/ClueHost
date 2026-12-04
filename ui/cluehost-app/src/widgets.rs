//! Shared pieces in DroidDeck's Graphite vocabulary (`ui/SettingsWidgets.kt`): section
//! headers with a hairline, setting groups and rows, buttons, chips, the toggle, the tab
//! strip, menus and their items, text field frames and keycaps.

use crate::motion::{self, clear, ease_to, fade, hovered, mix, spring_to, track_hover};
use crate::theme::Theme;
use gpui::prelude::*;
use gpui::{
    div, point, px, svg, AnyElement, App, BoxShadow, ClickEvent, Div, ElementId, Hsla, Pixels,
    Radians, Rgba, SharedString, Stateful, Svg, Transformation, Window,
};
use std::rc::Rc;

/// Filled Material Symbols icons (`assets/icons/*.svg`).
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

/// A filled icon of `size` px tinted `color`.
pub fn icon(which: Icon, size: Pixels, color: Rgba) -> Svg {
    svg()
        .path(which.path())
        .flex_none()
        .size(size)
        .text_color(color)
}

/// The ▾ caret of a value chip or a collapsible header: half a turn when `open`, on a
/// spring keyed by `id`.
pub fn caret(
    id: impl Into<ElementId>,
    open: bool,
    size: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Svg {
    let id: ElementId = id.into();
    let turn = spring_to(
        (id, "caret"),
        if open { 1. } else { 0. },
        motion::CARET,
        window,
        cx,
    );
    icon(Icon::Expand, size, Theme::TEXT_DIM)
        .with_transformation(Transformation::rotate(Radians(std::f32::consts::PI * turn)))
}

// ---------- Text ----------

/// Letter-spaced UPPERCASE: gpui text has no letter-spacing, so a hair space (U+200A, about
/// 1.5 px at 12 px) goes between the letters, as DroidDeck's 1.5 sp tracking.
pub fn tracked(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 4);
    for (i, c) in text.chars().flat_map(char::to_uppercase).enumerate() {
        if i > 0 {
            out.push('\u{200A}');
        }
        out.push(c);
    }
    out
}

/// The big page title ("Settings" in DroidDeck): 27 px bold.
pub fn page_title(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(px(44.))
        .font_family(Theme::FONT_DISPLAY)
        .text_size(Theme::TITLE_SIZE)
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(Theme::TEXT)
        .child(text.into())
}

/// DroidDeck's `SettingsGroup` header: an UPPERCASE 12 px label, a hairline that fills the
/// rest of the line, and an optional aside (a count) after it. 16 px above, 6 below.
pub fn section_header(title: impl AsRef<str>, aside: impl Into<SharedString>) -> Div {
    let aside: SharedString = aside.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .mt(px(16.))
        .mb(px(6.))
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(Theme::TEXT_DIM)
        .whitespace_nowrap()
        // Hair spaces would make a screen reader spell the title out: the label carries
        // the plain title.
        .child(
            div()
                .id(SharedString::from(format!("section-{}", title.as_ref())))
                .role(gpui::Role::Heading)
                .aria_label(SharedString::from(title.as_ref().to_string()))
                .child(tracked(title.as_ref())),
        )
        .child(div().flex_1().h(px(1.)).bg(Theme::LINE))
        .when(!aside.is_empty(), |d| d.child(aside))
}

/// The two lines on the left of a row: a 15 px semibold label over a 12.5 px dim hint.
pub fn row_text(label: impl Into<SharedString>, hint: Option<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(15.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::TEXT)
                .child(label.into()),
        )
        .when_some(hint.filter(|h| !h.is_empty()), |d, h| {
            d.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(Theme::TEXT_DIM)
                    .child(h),
            )
        })
}

// ---------- Groups and rows ----------

/// A setting group: graphite surface, 1 px line border, radius 14. Fill it with
/// [`group_rows`].
pub fn group() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .rounded(Theme::GROUP_RADIUS)
        .bg(Theme::SURFACE)
        .border_1()
        .border_color(Theme::LINE)
        .overflow_hidden()
}

/// `rows` stacked in a [`group`], with a 1 px line between two rows (none after the last).
pub fn group_rows(rows: impl IntoIterator<Item = AnyElement>) -> Div {
    group().children(rows.into_iter().enumerate().map(|(i, row)| {
        div()
            .w_full()
            .when(i > 0, |d| d.border_t_1().border_color(Theme::LINE))
            .child(row)
            .into_any_element()
    }))
}

/// Radius of a filled row's outer corners inside a group: the group's, less its border.
/// gpui clips children to rectangles, so a row with a fill rounds its own corners.
pub const INNER_RADIUS: Pixels = px(13.);

/// `d` with the group's inner corners where it is the first (`index` 0) or last of
/// `count` rows, for rows that paint a fill.
pub fn row_corners(d: Div, index: usize, count: usize) -> Div {
    d.when(index == 0, |d| d.rounded_t(INNER_RADIUS))
        .when(index + 1 >= count, |d| d.rounded_b(INNER_RADIUS))
}

/// A row in a group (DroidDeck's `SettingsRow`): 14 px sides, 11 px top and bottom, the
/// text on the left and the control on the right.
pub fn row() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .w_full()
        .min_h(px(62.))
        .px(px(14.))
        .py(px(11.))
        .text_size(px(15.))
        .text_color(Theme::TEXT)
}

/// A one-line note inside a group (an empty list).
pub fn empty_row(text: impl Into<SharedString>) -> AnyElement {
    group_rows([row()
        .text_size(px(14.))
        .text_color(Theme::TEXT_DIM)
        .child(text.into())
        .into_any_element()])
    .into_any_element()
}

// ---------- Status ----------

/// An 8 px status dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    /// Connected, ready: green.
    Ok,
    /// A pairing request: the signal blue.
    Request,
    /// Connecting, degraded: amber.
    Warn,
    /// Offline: coral.
    Off,
}

impl Dot {
    pub fn color(self) -> Rgba {
        match self {
            Dot::Ok => Theme::GOOD,
            Dot::Request => Theme::ACCENT,
            Dot::Warn => Theme::WARNING,
            Dot::Off => Theme::ERROR,
        }
    }
}

pub fn dot(kind: Dot) -> Div {
    div()
        .flex_none()
        .size(px(8.))
        .rounded_full()
        .bg(kind.color())
}

/// A status chip like DroidDeck's filter chips: graphite fill, 1 px border, an optional
/// colored dot and a 12.5 px semibold label.
pub fn chip(lead: Option<Dot>, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .h(px(26.))
        .px(px(10.))
        .rounded(px(8.))
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_color(Theme::LINE2)
        .text_size(px(12.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(Theme::TEXT)
        .whitespace_nowrap()
        .when_some(lead, |d, k| d.child(dot(k)))
        .child(text.into())
}

/// A tag in the signal color (DroidDeck's "no controller" badge): accent text on a 14 %
/// accent fill.
pub fn badge(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(22.))
        .px(px(8.))
        .rounded(px(6.))
        .bg(Theme::SELECTED)
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(Theme::ACCENT)
        .whitespace_nowrap()
        .child(text.into())
}

/// A warning glyph in amber and the message in plain text.
pub fn alert(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_color(Theme::TEXT)
        .child(icon(Icon::Warning, px(18.), Theme::WARNING))
        .child(text.into())
}

// ---------- Buttons ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Signal-blue fill, dark text. One per screen.
    Primary,
    /// Graphite fill with a line border.
    Secondary,
    /// A destructive action: coral text and outline.
    Destructive,
    /// The final confirm of a destructive action: coral fill.
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    /// 48 px, text 16.
    Regular,
    /// 40 px, text 14.
    Small,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub fn button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    kind: Kind,
    size: Size,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button {
        id: id.into(),
        text: text.into(),
        kind,
        size,
        enabled,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    text: SharedString,
    kind: Kind,
    size: Size,
    enabled: bool,
    on_click: ClickHandler,
}

impl Button {
    /// Rest fill, hover fill, pressed fill, border and text colors.
    fn colors(&self) -> (Rgba, Rgba, Rgba, Option<Rgba>, Rgba) {
        match self.kind {
            Kind::Primary => (
                Theme::ACCENT,
                mix(Theme::ACCENT, Theme::TEXT, 0.12),
                Theme::ACCENT_2,
                None,
                Theme::ON_ACCENT,
            ),
            Kind::Secondary => (
                Theme::SURFACE_VARIANT,
                mix(Theme::SURFACE_VARIANT, Theme::TEXT, 0.07),
                Theme::SURFACE,
                Some(Theme::LINE2),
                Theme::TEXT,
            ),
            Kind::Destructive => (
                clear(Theme::ERROR),
                fade(Theme::ERROR, 0.10),
                fade(Theme::ERROR, 0.18),
                Some(fade(Theme::ERROR, 0.6)),
                Theme::ERROR,
            ),
            Kind::Danger => (
                Theme::ERROR,
                mix(Theme::ERROR, Theme::TEXT, 0.15),
                mix(Theme::ERROR, Theme::BG, 0.15),
                None,
                Theme::ON_ACCENT,
            ),
        }
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (h, pad, text_size) = match self.size {
            Size::Regular => (px(48.), px(24.), px(16.)),
            Size::Small => (px(40.), px(16.), px(14.)),
        };
        let (rest, hot, pressed, border, ink) = self.colors();
        let hover = hovered(self.id.clone(), window, cx);
        let t = ease_to(
            (self.id.clone(), "hover"),
            hover.on && self.enabled,
            motion::HOVER_MS,
            window,
            cx,
        );
        let on_click = self.on_click.clone();
        let base = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(h)
            .px(pad)
            .rounded(Theme::FIELD_RADIUS)
            .bg(mix(rest, hot, t))
            .when_some(border, |d, b| d.border_1().border_color(b))
            .text_size(text_size)
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(ink)
            .whitespace_nowrap()
            .child(self.text);
        let base = track_hover(base, &hover);
        if self.enabled {
            base.cursor_pointer()
                .active(move |s| s.bg(pressed))
                .on_click(move |e, window, cx| on_click(e, window, cx))
        } else {
            base.opacity(Theme::DISABLED)
        }
    }
}

/// A round 40 px icon button (the "⋯" of a row). `open` keeps it lit.
pub fn icon_button(
    id: impl Into<ElementId>,
    glyph: Icon,
    open: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> IconButton {
    IconButton {
        id: id.into(),
        glyph,
        open,
        enabled,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    glyph: Icon,
    open: bool,
    enabled: bool,
    on_click: ClickHandler,
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = hovered(self.id.clone(), window, cx);
        let t = ease_to(
            (self.id.clone(), "hover"),
            self.enabled && (hover.on || self.open),
            motion::HOVER_MS,
            window,
            cx,
        );
        let on_click = self.on_click.clone();
        let base = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded(Theme::FIELD_RADIUS)
            .bg(fade(Theme::HOVER_STRONG, t))
            .child(icon(
                self.glyph,
                px(22.),
                if self.open {
                    Theme::ACCENT
                } else {
                    mix(Theme::TEXT_DIM, Theme::TEXT, t)
                },
            ));
        let base = track_hover(base, &hover);
        if self.enabled {
            base.cursor_pointer()
                .on_click(move |e, window, cx| on_click(e, window, cx))
        } else {
            base.opacity(Theme::DISABLED)
        }
    }
}

/// A clickable row in a group: white 7 % under the pointer, tweened.
pub fn hover_row(
    id: impl Into<ElementId>,
    content: Div,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> HoverRow {
    HoverRow {
        id: id.into(),
        content,
        enabled,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct HoverRow {
    id: ElementId,
    content: Div,
    enabled: bool,
    on_click: ClickHandler,
}

impl RenderOnce for HoverRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = hovered(self.id.clone(), window, cx);
        let t = ease_to(
            (self.id.clone(), "hover"),
            self.enabled && hover.on,
            motion::HOVER_MS,
            window,
            cx,
        );
        let on_click = self.on_click.clone();
        let el = self
            .content
            .id(self.id.clone())
            .bg(fade(Theme::HOVER_STRONG, t));
        let el = track_hover(el, &hover);
        if self.enabled {
            el.cursor_pointer()
                .on_click(move |e, window, cx| on_click(e, window, cx))
        } else {
            el.opacity(Theme::DISABLED)
        }
    }
}

// ---------- Toggle ----------

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// DroidDeck's `ToggleSwitch`: a 52×30 round track (signal blue on, graphite off) with a
/// 22 px white knob 4 px in, which slides 22 px on a slightly bouncy spring while the
/// track color tweens 180 ms.
pub fn toggle(
    id: impl Into<ElementId>,
    checked: bool,
    enabled: bool,
    label: impl Into<SharedString>,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Toggle {
    Toggle {
        id: id.into(),
        checked,
        enabled,
        label: label.into(),
        on_change: Rc::new(on_change),
    }
}

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    checked: bool,
    enabled: bool,
    label: SharedString,
    on_change: ChangeHandler,
}

pub const TOGGLE_W: f32 = 52.;
pub const TOGGLE_H: f32 = 30.;
pub const KNOB: f32 = 22.;
pub const KNOB_INSET: f32 = 4.;

/// Where the knob's left edge rests: 4 px in, and 22 px further while on.
pub fn knob_x(on: f32) -> f32 {
    KNOB_INSET + (TOGGLE_W - KNOB - 2. * KNOB_INSET) * on
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window
            .use_keyed_state(motion::child_id(self.id.clone(), "focus"), cx, |_, cx| {
                cx.focus_handle()
            })
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let track = ease_to(
            (self.id.clone(), "track"),
            self.checked,
            motion::TRACK_MS,
            window,
            cx,
        );
        let x = spring_to(
            (self.id.clone(), "knob"),
            knob_x(if self.checked { 1. } else { 0. }),
            motion::KNOB,
            window,
            cx,
        );
        let on_change = self.on_change.clone();
        gpui::base::Switch::new(self.id.clone())
            .checked(self.checked)
            .disabled(!self.enabled)
            .accessibility_label(self.label)
            .track_focus(&focus)
            .on_change(move |next, _, window, cx| on_change(&next, window, cx))
            .flex_none()
            .p(px(2.))
            .rounded_full()
            .border_2()
            .border_color(if focused {
                Theme::ACCENT
            } else {
                clear(Theme::ACCENT)
            })
            .when(self.enabled, |d| d.cursor_pointer())
            .when(!self.enabled, |d| d.opacity(Theme::DISABLED))
            .child(
                div()
                    .relative()
                    .w(px(TOGGLE_W))
                    .h(px(TOGGLE_H))
                    .rounded_full()
                    .bg(mix(Theme::SURFACE_VARIANT, Theme::ACCENT, track))
                    .border_1()
                    .border_color(mix(Theme::LINE2, Theme::ACCENT, track))
                    .child(
                        div()
                            .absolute()
                            // The 1 px border is inside the track: the knob sits 4 px from
                            // its outer edge.
                            .top(px(KNOB_INSET - 1.))
                            .left(px(x - 1.))
                            .size(px(KNOB))
                            .rounded_full()
                            .bg(Theme::KNOB),
                    ),
            )
    }
}

// ---------- Tab strip ----------

/// DroidDeck's `TabStrip`: a graphite strip with a line border, radius 12 and 3 px in; the
/// selected tab is signal blue with dark bold text, a tab under the pointer gets 16 % blue.
pub fn tab_strip(id: impl Into<ElementId>, tabs: Vec<Tab>) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(Theme::ROW_RADIUS)
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_color(Theme::LINE2)
        .children(tabs)
}

pub fn tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Tab {
    Tab {
        id: id.into(),
        label: label.into(),
        selected,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct Tab {
    id: ElementId,
    label: SharedString,
    selected: bool,
    on_click: ClickHandler,
}

impl RenderOnce for Tab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = hovered(self.id.clone(), window, cx);
        let hot = ease_to(
            (self.id.clone(), "hover"),
            hover.on && !self.selected,
            motion::HOVER_MS,
            window,
            cx,
        );
        let on = ease_to(
            (self.id.clone(), "on"),
            self.selected,
            motion::HOVER_MS,
            window,
            cx,
        );
        let fill = mix(fade(Theme::TAB_HOVER, hot), Theme::ACCENT, on);
        let ink = mix(Theme::TEXT_DIM, Theme::ON_ACCENT, on);
        let on_click = self.on_click.clone();
        let el = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .h(px(32.))
            .px(px(14.))
            .rounded(Theme::TAB_RADIUS)
            .bg(fill)
            .text_size(px(13.5))
            .font_weight(if self.selected {
                gpui::FontWeight::BOLD
            } else {
                gpui::FontWeight::SEMIBOLD
            })
            .text_color(ink)
            .whitespace_nowrap()
            .cursor_pointer()
            .on_click(move |e, window, cx| on_click(e, window, cx))
            .child(self.label);
        track_hover(el, &hover)
    }
}

// ---------- Menus ----------

/// DroidDeck's `AnchoredMenu` panel: opaque graphite (no backdrop blur here, so no translucency) with a 22 % signal-blue border,
/// radius 12, a big soft shadow and 6 px in. `m` fades it and drops it into place (gpui
/// can't scale an element, so a 6 px drop stands in for the scale from 0.94).
pub fn menu_panel(id: impl Into<ElementId>, m: motion::MenuMotion) -> Stateful<Div> {
    div()
        .id(id.into())
        // A closing menu lets clicks through to what it is fading off.
        .when(!m.closing, |d| d.occlude())
        .flex()
        .flex_col()
        .min_w(px(220.))
        .mt(px(6.))
        .relative()
        .top(m.drop())
        .opacity(m.progress)
        .p(px(6.))
        .rounded(Theme::ROW_RADIUS)
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_color(Theme::MENU_BORDER)
        .shadow(vec![soft_shadow()])
}

/// The big soft shadow under menus and popovers.
pub fn soft_shadow() -> BoxShadow {
    BoxShadow {
        color: Hsla::from(Theme::SHADOW),
        offset: point(px(0.), px(10.)),
        blur_radius: px(28.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// A shadow straight under the element (a halo).
pub fn shadow(color: Rgba, blur: Pixels, spread: Pixels) -> BoxShadow {
    BoxShadow {
        color: Hsla::from(color),
        offset: point(px(0.), px(0.)),
        blur_radius: blur,
        spread_radius: spread,
        inset: false,
    }
}

/// The one glow of the app, under the Pair page's hero card.
pub fn hero_glow() -> Vec<BoxShadow> {
    vec![shadow(Theme::HERO_GLOW, px(48.), px(2.))]
}

/// DroidDeck's `MenuItem`: radius 8, white 7 % under the pointer with a 2 px nudge to the
/// right; a checked item shows a ✓ and turns signal blue; a destructive one is coral.
pub fn menu_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> MenuItem {
    MenuItem {
        id: id.into(),
        label: label.into(),
        glyph: None,
        checked: None,
        destructive: false,
        enabled: true,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    glyph: Option<Icon>,
    checked: Option<bool>,
    destructive: bool,
    enabled: bool,
    on_click: ClickHandler,
}

impl MenuItem {
    pub fn icon(mut self, glyph: Icon) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Shows the ✓ column, ticked when `checked`.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// A closing menu's items take no input.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = hovered(self.id.clone(), window, cx);
        let hot = hover.on && self.enabled;
        let t = ease_to(
            (self.id.clone(), "hover"),
            hot,
            motion::HOVER_MS,
            window,
            cx,
        );
        let nudge = spring_to(
            (self.id.clone(), "nudge"),
            if hot { motion::MENU_NUDGE } else { 0. },
            motion::NUDGE,
            window,
            cx,
        );
        let checked = self.checked == Some(true);
        let ink = if self.destructive {
            Theme::ERROR
        } else if checked {
            Theme::ACCENT
        } else {
            Theme::TEXT
        };
        let on_click = self.on_click.clone();
        let el = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .min_h(px(38.))
            .pl(px(10. + nudge))
            .pr(px((10. - nudge).max(0.)))
            .py(px(8.))
            .rounded(Theme::MENU_ITEM_RADIUS)
            .bg(fade(Theme::HOVER_STRONG, t))
            .text_size(px(13.5))
            .text_color(ink)
            .when_some(self.checked, |d, on| {
                d.child(
                    div()
                        .flex_none()
                        .w(px(14.))
                        .text_size(px(12.))
                        .text_color(Theme::ACCENT)
                        .when(on, |d| d.child("✓")),
                )
            })
            .when_some(self.glyph, |d, g| {
                d.child(icon(
                    g,
                    px(18.),
                    if self.destructive {
                        Theme::ERROR
                    } else {
                        Theme::TEXT_DIM
                    },
                ))
            })
            .child(div().flex_1().min_w_0().truncate().child(self.label));
        let el = track_hover(el, &hover);
        if self.enabled {
            el.cursor_pointer()
                .on_click(move |e, window, cx| on_click(e, window, cx))
        } else {
            el
        }
    }
}

// ---------- Fields ----------

/// The frame of a text field: graphite, 1 px line border, radius 10; a 2 px signal-blue ring
/// while focused (the padding gives back the extra pixel, so the text doesn't move).
pub fn field_frame(focused: bool, pad: f32) -> Div {
    let d = div()
        .flex()
        .flex_none()
        .items_center()
        .h(Theme::CONTROL_HEIGHT)
        .rounded(Theme::FIELD_RADIUS)
        .bg(Theme::SURFACE_VARIANT)
        .text_size(px(14.5))
        .text_color(Theme::TEXT);
    if focused {
        d.border_2().border_color(Theme::ACCENT).px(px(pad - 1.))
    } else {
        d.border_1().border_color(Theme::LINE2).px(px(pad))
    }
}

/// A keycap and its label (the Esc hint), like DroidDeck's bumper keys. The label brightens
/// on the shared hover tween.
pub fn hint(
    id: impl Into<ElementId>,
    key: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Hint {
    Hint {
        id: id.into(),
        key,
        label,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct Hint {
    id: ElementId,
    key: &'static str,
    label: &'static str,
    on_click: ClickHandler,
}

impl RenderOnce for Hint {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = hovered(self.id.clone(), window, cx);
        let t = ease_to(
            motion::child_id(self.id.clone(), "hot"),
            hover.on,
            motion::HOVER_MS,
            window,
            cx,
        );
        let on_click = self.on_click.clone();
        let el = div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(14.))
            .text_color(mix(Theme::TEXT_DIM, Theme::TEXT, t))
            .cursor_pointer()
            .on_click(move |e, window, cx| on_click(e, window, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(7.))
                    .bg(Theme::SURFACE_VARIANT)
                    .border_1()
                    .border_color(Theme::LINE2)
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(self.key),
            )
            .child(self.label);
        track_hover(el, &hover)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracked_uppercases_and_spaces_letters() {
        assert_eq!(
            tracked("Paired"),
            "P\u{200A}A\u{200A}I\u{200A}R\u{200A}E\u{200A}D"
        );
        assert_eq!(tracked(""), "");
        assert_eq!(tracked("a"), "A");
    }

    #[test]
    fn knob_travels_22_px_from_4_in() {
        assert_eq!(knob_x(0.), 4.);
        assert_eq!(knob_x(1.), 26.);
        assert_eq!(knob_x(1.) - knob_x(0.), 22.);
        assert_eq!(knob_x(1.) + KNOB + KNOB_INSET, TOGGLE_W);
    }

    #[test]
    fn status_dots() {
        assert_eq!(Dot::Ok.color(), Theme::GOOD);
        assert_eq!(Dot::Warn.color(), Theme::WARNING);
        assert_eq!(Dot::Off.color(), Theme::ERROR);
        assert_eq!(Dot::Request.color(), Theme::ACCENT);
    }
}
