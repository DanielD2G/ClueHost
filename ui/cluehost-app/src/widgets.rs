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
    Monitor,
    Esports,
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
    Search,
    Add,
    Refresh,
    Download,
    Settings,
    Power,
    Info,
    Tick,
    Play,
    Videocam,
    Volume,
    Keyboard,
    Tv,
    Laptop,
    Schedule,
    Speed,
    Lan,
    Copy,
    Hourglass,
    Desktop,
}

impl Icon {
    pub fn path(self) -> &'static str {
        match self {
            Icon::Link => "icons/link.svg",
            Icon::Apps => "icons/apps.svg",
            Icon::Monitor => "icons/monitor.svg",
            Icon::Esports => "icons/esports.svg",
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
            Icon::Search => "icons/search.svg",
            Icon::Add => "icons/add.svg",
            Icon::Refresh => "icons/refresh.svg",
            Icon::Download => "icons/download.svg",
            Icon::Settings => "icons/settings.svg",
            Icon::Power => "icons/power.svg",
            Icon::Info => "icons/info.svg",
            Icon::Tick => "icons/tick.svg",
            Icon::Play => "icons/play.svg",
            Icon::Videocam => "icons/videocam.svg",
            Icon::Volume => "icons/volume.svg",
            Icon::Keyboard => "icons/keyboard.svg",
            Icon::Tv => "icons/tv.svg",
            Icon::Laptop => "icons/laptop.svg",
            Icon::Schedule => "icons/schedule.svg",
            Icon::Speed => "icons/speed.svg",
            Icon::Lan => "icons/lan.svg",
            Icon::Copy => "icons/copy.svg",
            Icon::Hourglass => "icons/hourglass.svg",
            Icon::Desktop => "icons/desktop.svg",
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
        .flex_none()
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
    /// Signal-blue fill, dark bold text, usually with an icon. One per screen.
    Primary,
    /// DroidDeck's "Open" / "Pair": a dark rounded square, graphite fill, line border.
    Secondary,
    /// A destructive action: coral text on an outlined button.
    Destructive,
    /// A text button with no box until hovered (Cancel in a confirm popover).
    Text,
    /// The coral text action of a confirm popover (Stop, Unpair, Delete).
    TextDanger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    /// 52 px, radius 14, text 16: header actions.
    Large,
    /// 44 px, radius 12, text 15: row and dialog actions.
    Regular,
    /// 36 px, radius 10, text 14: inline actions.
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
        icon: None,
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
    icon: Option<Icon>,
    kind: Kind,
    size: Size,
    enabled: bool,
    on_click: ClickHandler,
}

impl Button {
    /// An icon before the label (DroidDeck's primary "🖥 Install & open desktop").
    pub fn icon(mut self, glyph: Icon) -> Self {
        self.icon = Some(glyph);
        self
    }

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
                Theme::SURFACE_VARIANT,
                mix(Theme::SURFACE_VARIANT, Theme::ERROR, 0.10),
                mix(Theme::SURFACE_VARIANT, Theme::ERROR, 0.18),
                Some(Theme::DANGER_LINE),
                Theme::ERROR,
            ),
            Kind::Text => (
                clear(Theme::TEXT),
                Theme::HOVER_STRONG,
                Theme::HOVER,
                None,
                Theme::TEXT,
            ),
            Kind::TextDanger => (
                clear(Theme::ERROR),
                fade(Theme::ERROR, 0.10),
                fade(Theme::ERROR, 0.18),
                None,
                Theme::ERROR,
            ),
        }
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (focus, ring) = keyboard_focus(self.id.clone(), self.enabled, window, cx);
        let (h, pad, text_size, radius, glyph) = match self.size {
            Size::Large => (px(52.), px(22.), px(16.), px(14.), px(22.)),
            Size::Regular => (px(44.), px(18.), px(15.), Theme::ROW_RADIUS, px(20.)),
            Size::Small => (px(36.), px(14.), px(14.), Theme::FIELD_RADIUS, px(18.)),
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
            .gap(px(10.))
            .h(h)
            .px(pad)
            .rounded(radius)
            .bg(mix(rest, hot, t))
            .when_some(border, |d, b| d.border_1().border_color(b))
            .text_size(text_size)
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(ink)
            .whitespace_nowrap()
            .when_some(self.icon, |d, g| d.child(icon(g, glyph, ink)))
            .child(self.text)
            .when(ring, |d| d.shadow(vec![focus_ring()]));
        let base = track_hover(base, &hover);
        if self.enabled {
            base.track_focus(&focus)
                .cursor_pointer()
                .active(move |s| s.bg(pressed))
                .on_click(move |e, window, cx| on_click(e, window, cx))
        } else {
            base.opacity(Theme::DISABLED)
        }
    }
}

/// Side of a header's square icon button (DroidDeck's top-right copy and refresh).
pub const SQUARE: f32 = 52.;
/// Side of the smaller square icon button in a row or on a card.
pub const SQUARE_SMALL: f32 = 40.;

/// DroidDeck's square icon button: a graphite rounded square with a line border and only
/// an icon, named by its tooltip. `open` keeps it lit while its menu or popover is up.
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
        side: SQUARE_SMALL,
        tooltip: None,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    glyph: Icon,
    open: bool,
    enabled: bool,
    side: f32,
    tooltip: Option<SharedString>,
    on_click: ClickHandler,
}

impl IconButton {
    /// The 52 px header size.
    pub fn large(mut self) -> Self {
        self.side = SQUARE;
        self
    }

    /// What the button does, shown on hover (it has no label).
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (focus, ring) = keyboard_focus(self.id.clone(), self.enabled, window, cx);
        let hover = hovered(self.id.clone(), window, cx);
        let t = ease_to(
            (self.id.clone(), "hover"),
            self.enabled && (hover.on || self.open),
            motion::HOVER_MS,
            window,
            cx,
        );
        let on_click = self.on_click.clone();
        let large = self.side >= SQUARE;
        let base = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.side))
            .rounded(if large { px(14.) } else { Theme::ROW_RADIUS })
            .bg(mix(
                Theme::SURFACE_VARIANT,
                mix(Theme::SURFACE_VARIANT, Theme::TEXT, 0.07),
                t,
            ))
            .border_1()
            .border_color(if self.open {
                Theme::ACCENT
            } else {
                mix(Theme::LINE2, Theme::TEXT_DIM, t * 0.5)
            })
            .child(icon(
                self.glyph,
                px(if large { 24. } else { 20. }),
                if self.open {
                    Theme::ACCENT
                } else {
                    mix(Theme::TEXT_DIM, Theme::TEXT, 0.6 + 0.4 * t)
                },
            ))
            .when_some(self.tooltip.clone(), |d, text| d.tooltip(tooltip(text)))
            .when_some(self.tooltip, |d, text| d.aria_label(text))
            .when(ring, |d| d.shadow(vec![focus_ring()]));
        let base = track_hover(base, &hover);
        if self.enabled {
            base.track_focus(&focus)
                .cursor_pointer()
                .on_click(move |e, window, cx| on_click(e, window, cx))
        } else {
            base.opacity(Theme::DISABLED)
        }
    }
}

/// A tooltip builder for `.tooltip(..)`: the gpui-component tooltip, in Graphite.
pub fn tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text: SharedString = text.into();
    move |window, cx| gpui::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
}

// ---------- Toggle ----------

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// DroidDeck's `ToggleSwitch`: a 52×30 round track (signal blue on, graphite off) with a
/// 22 px knob 4 px in (gray off, near-black on blue), which slides 22 px on a slightly bouncy spring while the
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
                            // DroidDeck: a gray knob off, a near-black one on blue.
                            .bg(mix(Theme::TEXT_DIM, Theme::ON_ACCENT, track)),
                    ),
            )
    }
}

// ---------- Pill tabs ----------

/// DroidDeck's settings tabs: a row of outlined pills (graphite, line border); the selected
/// one is navy (14 % blue) with a blue border and a short blue bar under its label. The row
/// takes the room left in a header and scrolls sideways when the window is too narrow for
/// it, so the header's buttons always stay in view.
pub fn pill_tabs(
    id: impl Into<ElementId>,
    tabs: Vec<Tab>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id: ElementId = id.into();
    let scroll = window
        .use_keyed_state(motion::child_id(id.clone(), "scroll"), cx, |_, _| {
            gpui::ScrollHandle::new()
        })
        .read(cx)
        .clone();
    // A newly selected tab scrolls into view (a narrow window can hide the last ones).
    let selected = tabs.iter().position(|t| t.selected);
    let shown = window.use_keyed_state(motion::child_id(id.clone(), "shown"), cx, |_, _| None);
    if *shown.read(cx) != selected {
        shown.update(cx, |v, _| *v = selected);
        if let Some(ix) = selected {
            scroll.scroll_to_item(ix);
        }
    }
    div()
        .id(id)
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(10.))
        // Room for the focus ring, which the scroll would clip.
        .p(px(3.))
        .overflow_x_scroll()
        .track_scroll(&scroll)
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

/// Height of a pill tab.
pub const TAB_HEIGHT: f32 = 42.;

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
        let bar = ease_to(
            (self.id.clone(), "bar"),
            self.selected,
            if self.selected {
                motion::BAR_IN_MS
            } else {
                motion::BAR_OUT_MS
            },
            window,
            cx,
        );
        let (focus, ring) = keyboard_focus(self.id.clone(), true, window, cx);
        let rest = mix(Theme::SURFACE_VARIANT, Theme::TAB_HOVER, hot);
        let on_click = self.on_click.clone();
        let el = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(TAB_HEIGHT))
            .min_w(px(92.))
            .px(px(20.))
            .rounded_full()
            .bg(mix(rest, Theme::SELECTED, on))
            .border_1()
            .border_color(mix(Theme::LINE2, Theme::ACCENT, on))
            .text_size(px(14.5))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(mix(Theme::TEXT_DIM, Theme::TEXT, on.max(hot)))
            .whitespace_nowrap()
            .track_focus(&focus)
            .when(ring, |d| d.shadow(vec![focus_ring()]))
            .cursor_pointer()
            .on_click(move |e, window, cx| on_click(e, window, cx))
            .child(self.label)
            .when(bar > 0., |d| d.child(motion::shown_bar(bar, false)));
        track_hover(el, &hover)
    }
}

// ---------- Confirm popover ----------

/// DroidDeck's destructive confirm ("Stop session?"): a card with a 1.5 px coral edge, the
/// question in bold, then Cancel and the coral action as text buttons. Anchor it under the
/// button that asked, like a menu; `m` fades and drops it.
#[allow(clippy::too_many_arguments)]
pub fn confirm_popover(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    action: impl Into<SharedString>,
    enabled: bool,
    m: motion::MenuMotion,
    on_cancel: impl Fn(&(), &mut Window, &mut App) + 'static,
    on_confirm: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id: ElementId = id.into();
    let live = !m.closing;
    // The popover takes the focus when it opens, so Esc reaches it even when nothing on the
    // page had the focus (a pointer click on a rail item focuses nothing).
    let focus = window
        .use_keyed_state(motion::child_id(id.clone(), "focus"), cx, |_, cx| {
            cx.focus_handle()
        })
        .read(cx)
        .clone();
    let focused_once =
        window.use_keyed_state(motion::child_id(id.clone(), "opened"), cx, |_, _| false);
    if live && !*focused_once.read(cx) {
        focused_once.update(cx, |v, _| *v = true);
        window.focus(&focus, cx);
    }
    let on_cancel = Rc::new(on_cancel);
    let on_escape = on_cancel.clone();
    div()
        .id(id.clone())
        .track_focus(&focus)
        .when(live, |d| {
            d.occlude().on_mouse_down_out(on_dismiss).on_key_down(
                move |e: &gpui::KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        on_escape(&(), window, cx);
                        cx.stop_propagation();
                    }
                },
            )
        })
        .flex()
        .flex_col()
        .w(px(380.))
        .mt(px(8.))
        .relative()
        .top(m.drop())
        .opacity(m.progress)
        .px(px(24.))
        .pt(px(20.))
        .pb(px(14.))
        .rounded(Theme::GROUP_RADIUS)
        .bg(Theme::SURFACE)
        .border(px(1.5))
        .border_color(fade(Theme::ERROR, 0.75))
        .shadow(vec![soft_shadow()])
        .child(
            div()
                .font_family(Theme::FONT_DISPLAY)
                .text_size(px(19.))
                .line_height(px(26.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(Theme::TEXT)
                .child(title.into()),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(6.))
                .mt(px(14.))
                .child(button(
                    motion::child_id(id.clone(), "cancel"),
                    CANCEL,
                    Kind::Text,
                    Size::Regular,
                    live,
                    move |_, window, cx| on_cancel(&(), window, cx),
                ))
                .child(button(
                    motion::child_id(id, "confirm"),
                    action,
                    Kind::TextDanger,
                    Size::Regular,
                    live && enabled,
                    on_confirm,
                )),
        )
}

/// The Cancel of every confirm popover.
pub const CANCEL: &str = "Cancel";

// ---------- Tiles and states ----------

/// DroidDeck's icon tile: a 44 px graphite rounded square with a glyph (a list row's lead,
/// an option card's icon). `accent` tints it navy with a blue glyph.
pub fn icon_tile(glyph: Icon, accent: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(44.))
        .rounded(Theme::ROW_RADIUS)
        .bg(if accent {
            Theme::SELECTED
        } else {
            Theme::SURFACE_VARIANT
        })
        .child(icon(
            glyph,
            px(22.),
            if accent {
                Theme::ACCENT
            } else {
                Theme::TEXT_DIM
            },
        ))
}

/// DroidDeck's segmented progress (`4.webp`): four 40 px bars, the first `done` lit blue
/// and the next one half lit. Static: it shows how far a load got, it doesn't spin.
pub fn segments(done: usize) -> Div {
    div().flex().gap(px(6.)).children((0..4).map(move |i| {
        let track = div()
            .relative()
            .w(px(40.))
            .h(px(3.))
            .rounded(px(2.))
            .bg(Theme::LINE2);
        if i < done {
            track.bg(Theme::ACCENT)
        } else if i == done {
            track.child(
                div()
                    .absolute()
                    .left(px(12.))
                    .top_0()
                    .w(px(16.))
                    .h(px(3.))
                    .rounded(px(2.))
                    .bg(Theme::ACCENT),
            )
        } else {
            track
        }
    }))
}

/// What a centered state shows under its title.
pub enum StateLead {
    /// A glyph in a 72 px round graphite core.
    Glyph(Icon, Rgba),
    /// Loading: the segmented bar, `done` of four.
    Loading(usize),
}

/// DroidDeck's centered composition (empty, loading and error states): a glyph, a title,
/// a dim subtitle and at most one button, centered in the space it gets.
pub fn centered_state(
    lead: StateLead,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    action: Option<AnyElement>,
) -> Div {
    let (glyph, bar) = match lead {
        StateLead::Glyph(g, color) => (
            Some(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(72.))
                    .mb(px(18.))
                    .rounded_full()
                    .bg(Theme::SURFACE_VARIANT)
                    .border_1()
                    .border_color(Theme::LINE2)
                    .child(icon(g, px(32.), color)),
            ),
            None,
        ),
        StateLead::Loading(done) => (None, Some(segments(done).mt(px(18.)))),
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .w_full()
        .py(px(48.))
        .children(glyph)
        .child(
            div()
                .font_family(Theme::FONT_DISPLAY)
                .text_size(px(20.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(Theme::TEXT)
                .child(title.into()),
        )
        .when_some(subtitle, |d, s| {
            d.child(
                div()
                    .mt(px(6.))
                    .text_size(px(14.5))
                    .text_color(Theme::TEXT_DIM)
                    .child(s),
            )
        })
        .children(bar)
        .when_some(action, |d, a| d.child(div().mt(px(22.)).child(a)))
}

/// A page header (DroidDeck): the big title (or a dim meta line) on the left, then
/// whatever the page adds, its actions pushed to the right with `header_actions`.
pub fn page_header() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(14.))
        .min_h(px(SQUARE))
        .mb(px(18.))
}

/// The right end of a page header: its square buttons and primary action.
pub fn header_actions() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .ml_auto()
}

/// The dim meta line that stands in for a title (`12.webp`: "DroidDeck 0.7.11 · …").
pub fn meta_line(text: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(15.))
        .text_color(Theme::TEXT_DIM)
        .child(text.into())
}

/// DroidDeck's update-channel card: an icon tile, a title with an inline blue meta after
/// it, a dim subtitle, and the control on the right (added by the caller).
pub fn option_card(
    id: impl Into<ElementId>,
    tile: Div,
    title: impl Into<SharedString>,
    meta: Option<(SharedString, Rgba)>,
    subtitle: Option<AnyElement>,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap(px(16.))
        .min_h(px(76.))
        .px(px(16.))
        .py(px(14.))
        .rounded(Theme::GROUP_RADIUS)
        .bg(Theme::SURFACE)
        .border_1()
        .border_color(Theme::LINE)
        .child(tile)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .min_w_0()
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(16.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::TEXT)
                                .child(title.into()),
                        )
                        .when_some(meta, |d, (text, color)| {
                            d.child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(color)
                                    .child(text),
                            )
                        }),
                )
                .when_some(subtitle, |d, s| {
                    d.child(
                        div()
                            .text_size(px(14.))
                            .text_color(Theme::TEXT_DIM)
                            .child(s),
                    )
                }),
        )
}

/// DroidDeck's side info card ("Can't update in place"): a dim dot and label, a big
/// title, the body under it, and optional actions at the bottom.
pub fn info_card(
    dot_color: Rgba,
    label: impl Into<SharedString>,
    title: impl Into<SharedString>,
    body: Option<AnyElement>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .px(px(26.))
        .py(px(24.))
        .rounded(Theme::GROUP_RADIUS)
        .bg(Theme::SURFACE)
        .border_1()
        .border_color(Theme::LINE)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .text_size(px(14.5))
                .text_color(Theme::TEXT_DIM)
                .child(div().size(px(7.)).rounded_full().bg(dot_color))
                .child(label.into()),
        )
        .child(
            div()
                .mt(px(10.))
                .font_family(Theme::FONT_DISPLAY)
                .text_size(px(24.))
                .line_height(px(30.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(Theme::TEXT)
                .child(title.into()),
        )
        .when_some(body, |d, b| {
            d.child(
                div()
                    .mt(px(12.))
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .text_color(Theme::TEXT_DIM)
                    .child(b),
            )
        })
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

/// A button's focus handle, a Tab stop (Enter or Space then clicks it), and whether to
/// show the focus ring: only when it was reached from the keyboard.
fn keyboard_focus(
    id: ElementId,
    enabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> (gpui::FocusHandle, bool) {
    let focus = window
        .use_keyed_state(motion::child_id(id, "focus"), cx, |_, cx| {
            cx.focus_handle().tab_stop(true)
        })
        .read(cx)
        .clone();
    let ring = enabled && focus.is_focused(window) && window.last_input_was_keyboard();
    (focus, ring)
}

/// The keyboard focus ring around a button: a 2 px accent halo.
pub fn focus_ring() -> BoxShadow {
    shadow(Theme::ACCENT, px(0.), px(2.))
}

/// True when `slot` holds a close from the last half second, and empties it. A popover that
/// closes on the mouse-down over its own trigger uses it so the click that follows doesn't
/// open it again.
pub fn just_closed(slot: &mut Option<std::time::Instant>) -> bool {
    slot.take()
        .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(500))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn just_closed_takes_a_recent_close_once() {
        use std::time::{Duration, Instant};
        let mut slot = Some(Instant::now());
        assert!(just_closed(&mut slot));
        assert!(slot.is_none() && !just_closed(&mut slot));
        let mut old = Instant::now().checked_sub(Duration::from_secs(2));
        assert!(!just_closed(&mut old));
    }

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
