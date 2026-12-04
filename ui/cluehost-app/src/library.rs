//! The "Library" vocabulary (the Steam-style mockup the app follows): the 280 px master list
//! with its filter, groups, rows and selection pill; the detail's hero, play bar and stat
//! columns; section headers with a hairline, cards, key/value rows, device rows, chips and
//! badges; buttons, icon buttons, keycaps and tooltips with keycaps; menus with keycaps and the
//! coral confirm popover; the switch, the select chip and the text field frame.
//!
//! Sizes, weights and colors are the mockup's CSS, token for token. Hovers tween on the shared
//! easing (the mockup's `.2s var(--ease)`).

use crate::art::{self, Tone, ART_RIGHT, ART_W, HERO_H};
use crate::keys;
use crate::motion::{self, child_id, clear, ease_to, fade, hovered, mix, spring_to, track_hover};
use crate::theme::Theme;
use crate::widgets::{icon, tracked, Icon};
use gpui::prelude::*;
use gpui::{
    div, img, linear_color_stop, linear_gradient, point, px, AnyElement, AnyView, App, BoxShadow,
    ClickEvent, Div, ElementId, FontWeight, Hsla, Pixels, Radians, Rgba, SharedString, Stateful,
    Transformation, Window,
};
use std::rc::Rc;

pub type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// A handler with no event (a confirm's Cancel and action).
pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
/// A switch's change handler.
pub type Change = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
/// A numbered step: its text (bold parts flagged) and the keycaps after it.
pub type Step = (Vec<(SharedString, bool)>, Option<&'static str>);

/// Width of the master list.
pub const LIST_W: f32 = 280.;
/// Height of a list row and of a group header.
pub const ROW_H: f32 = 40.;
pub const GROUP_H: f32 = 32.;
/// The list body's top padding.
pub const LIST_PAD_TOP: f32 = 4.;
/// Detail panes narrower than this stack the side column under the main one.
pub const TWO_COLUMNS_FROM: f32 = 860.;
/// The detail's content stops growing here (a maximized 2560 px window).
pub const CONTENT_MAX: f32 = 1240.;
/// The hero shows its art from this width of the detail; narrower, it would sit under the copy.
pub const HERO_ART_FROM: f32 = 960.;
/// The play bar's stats row: one stat tall.
pub const STATS_H: f32 = 40.;

fn hot(id: &ElementId, enabled: bool, window: &mut Window, cx: &mut App) -> (motion::HoverState, f32) {
    let hover = hovered(id.clone(), window, cx);
    let t = ease_to(child_id(id.clone(), "hot"), hover.on && enabled, motion::HOVER_MS, window, cx);
    (hover, t)
}

// ---------- Text bits ----------

/// UPPERCASE small label with tracking (eyebrows, group headers, stat keys).
pub fn caps_label(text: &str, size: f32, weight: FontWeight, color: Rgba) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_size(px(size))
        .font_weight(weight)
        .text_color(color)
        .child(tracked(text))
}

/// An 8 px status dot; `live` rings it in soft green.
pub fn status_dot(color: Rgba, live: bool) -> Div {
    div()
        .flex_none()
        .size(px(8.))
        .rounded_full()
        .bg(color)
        .when(live, |d| d.shadow(vec![ring(Theme::GOOD_SOFT, 3.)]))
}

/// A solid ring around an element (CSS `box-shadow: 0 0 0 Npx`).
pub fn ring(color: Rgba, spread: f32) -> BoxShadow {
    BoxShadow {
        color: Hsla::from(color),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset: false,
    }
}

fn inset(color: Rgba, y: f32) -> BoxShadow {
    BoxShadow {
        color: Hsla::from(color),
        offset: point(px(0.), px(y)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    }
}

/// The big soft shadow of menus and popovers (`0 18px 48px`).
pub fn float_shadow() -> BoxShadow {
    BoxShadow {
        color: Hsla::from(Theme::SHADOW),
        offset: point(px(0.), px(18.)),
        blur_radius: px(48.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// The eyebrow's tones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Dim,
    Good,
    Warn,
    Err,
    Acc,
}

impl Ink {
    pub fn color(self) -> Rgba {
        match self {
            Ink::Dim => Theme::TEXT_DIM,
            Ink::Good => Theme::GOOD,
            Ink::Warn => Theme::WARNING,
            Ink::Err => Theme::ERROR,
            Ink::Acc => Theme::ACCENT,
        }
    }
}

/// The hero's eyebrow: 700 11 px, tracked 1.6, with a lead (a dot or an icon).
pub fn eyebrow(lead: Option<AnyElement>, text: &str, ink: Ink) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .children(lead)
        .child(caps_label(text, 11., FontWeight::BOLD, ink.color()))
}

/// A keycap: Cascadia Mono 600 10.5, graphite with a 2 px bottom edge.
pub fn kbd(key: &str) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(px(20.))
        .h(px(20.))
        .px(px(5.))
        .rounded(px(5.))
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_b_2()
        .border_color(Theme::LINE2)
        .font_family(Theme::FONT_MONO)
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::TEXT_DIM)
        .child(key.to_owned())
}

/// The caps of a key label ("Ctrl K"), 3 px apart.
pub fn kbds(keys: &str) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(3.))
        .children(keys::caps(keys).map(kbd))
}

// ---------- Tooltip ----------

/// The mockup's tooltip: graphite, line border, radius 7, 12 px, and the keys as caps.
pub struct Tip {
    label: SharedString,
    keys: Option<&'static str>,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(10.))
            .pr(px(if self.keys.is_some() { 6. } else { 10. }))
            .py(px(5.))
            .rounded(px(7.))
            .bg(Theme::SURFACE_VARIANT)
            .border_1()
            .border_color(Theme::LINE2)
            .shadow(vec![BoxShadow {
                color: Hsla::from(Theme::SHADOW),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(Theme::FONT_TEXT)
            .text_size(px(12.))
            .text_color(Theme::TEXT)
            .whitespace_nowrap()
            .child(self.label.clone())
            .when_some(self.keys, |d, k| d.child(kbds(k)))
    }
}

/// A tooltip builder: the label, and its keys as caps.
pub fn tip(
    label: impl Into<SharedString>,
    keys: Option<&'static str>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let label: SharedString = label.into();
    move |_, cx| {
        let label = label.clone();
        cx.new(|_| Tip { label, keys }).into()
    }
}

// ---------- Buttons ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    /// Graphite with a line border.
    Plain,
    /// Coral outline.
    Danger,
    /// No fill, no border, dim text.
    Ghost,
    /// Signal blue with the dark ink (Save).
    Primary,
}

/// `.btn`: 32 px (40 large), radius 8, 600 13 px, a 17 px icon.
pub fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Btn {
    Btn {
        id: id.into(),
        label: label.into(),
        glyph: None,
        kind: BtnKind::Plain,
        large: false,
        enabled: true,
        tip: None,
        trailing: None,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct Btn {
    id: ElementId,
    label: SharedString,
    glyph: Option<Icon>,
    kind: BtnKind,
    large: bool,
    enabled: bool,
    tip: Option<(SharedString, Option<&'static str>)>,
    trailing: Option<&'static str>,
    on_click: Click,
}

impl Btn {
    pub fn icon(mut self, g: Icon) -> Self {
        self.glyph = Some(g);
        self
    }
    pub fn kind(mut self, k: BtnKind) -> Self {
        self.kind = k;
        self
    }
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn tip(mut self, label: impl Into<SharedString>, keys: Option<&'static str>) -> Self {
        self.tip = Some((label.into(), keys));
        self
    }
    /// A keycap after the label ("Not now Esc").
    pub fn key(mut self, k: &'static str) -> Self {
        self.trailing = Some(k);
        self
    }
}

impl RenderOnce for Btn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (hover, t) = hot(&self.id, self.enabled, window, cx);
        let (bg, bg_hot, line, line_hot, ink, ink_hot) = match self.kind {
            BtnKind::Plain => (
                Theme::SURFACE_VARIANT,
                Theme::HOVER_STRONG,
                Theme::LINE2,
                Theme::TEXT_DIM,
                Theme::TEXT,
                Theme::TEXT,
            ),
            BtnKind::Danger => (
                clear(Theme::ERROR),
                Theme::ERROR_SOFT,
                Theme::DANGER_LINE,
                Theme::ERROR,
                Theme::ERROR,
                Theme::ERROR,
            ),
            BtnKind::Ghost => (
                clear(Theme::HOVER),
                Theme::HOVER,
                clear(Theme::LINE2),
                clear(Theme::LINE2),
                Theme::TEXT_DIM,
                Theme::TEXT,
            ),
            BtnKind::Primary => (
                Theme::ACCENT,
                Theme::ACCENT_2,
                Theme::ACCENT,
                Theme::ACCENT_2,
                Theme::ON_ACCENT,
                Theme::ON_ACCENT,
            ),
        };
        let ink = mix(ink, ink_hot, t);
        let on_click = self.on_click.clone();
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(if self.large { 40. } else { 32. }))
            .pl(px(if self.large { 14. } else { 11. }))
            .pr(px(if self.large { 18. } else { 14. }))
            .rounded(Theme::CTL_RADIUS)
            .bg(mix(bg, bg_hot, t))
            .border_1()
            .border_color(mix(line, line_hot, t))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink)
            .whitespace_nowrap()
            .when_some(self.glyph, |d, g| d.child(icon(g, px(17.), ink)))
            .when(self.glyph.is_none(), |d| d.pl(px(14.)))
            .child(self.label)
            .when_some(self.trailing, |d, k| d.child(kbd(k)))
            .when_some(self.tip, |d, (l, k)| d.tooltip(tip(l, k)))
            .when(!self.enabled, |d| d.opacity(Theme::DISABLED))
            .when(self.enabled, |d| {
                d.cursor_pointer().on_click(move |e, w, cx| on_click(e, w, cx))
            });
        track_hover(el, &hover)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IbtnKind {
    Plain,
    Danger,
}

/// `.ibtn`: a 32 px square icon button with its tooltip and keys.
pub fn ibtn(
    id: impl Into<ElementId>,
    glyph: Icon,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Ibtn {
    Ibtn {
        id: id.into(),
        glyph,
        label: label.into(),
        keys: None,
        kind: IbtnKind::Plain,
        size: 32.,
        enabled: true,
        pressed: false,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct Ibtn {
    id: ElementId,
    glyph: Icon,
    label: SharedString,
    keys: Option<&'static str>,
    kind: IbtnKind,
    size: f32,
    enabled: bool,
    pressed: bool,
    on_click: Click,
}

impl Ibtn {
    pub fn keys(mut self, k: &'static str) -> Self {
        self.keys = Some(k);
        self
    }
    pub fn kind(mut self, k: IbtnKind) -> Self {
        self.kind = k;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    /// Held in its hover look while its menu is open.
    pub fn pressed(mut self, on: bool) -> Self {
        self.pressed = on;
        self
    }
}

impl RenderOnce for Ibtn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = hovered(self.id.clone(), window, cx);
        let t = ease_to(
            child_id(self.id.clone(), "hot"),
            (hover.on || self.pressed) && self.enabled,
            motion::HOVER_MS,
            window,
            cx,
        );
        let (bg, bg_hot, line, line_hot, ink, ink_hot) = match self.kind {
            IbtnKind::Plain => (
                clear(Theme::HOVER_STRONG),
                Theme::HOVER_STRONG,
                clear(Theme::LINE2),
                Theme::LINE2,
                Theme::TEXT_DIM,
                Theme::TEXT,
            ),
            IbtnKind::Danger => (
                clear(Theme::ERROR_SOFT),
                Theme::ERROR_SOFT,
                clear(Theme::DANGER_LINE),
                Theme::DANGER_LINE,
                Theme::ERROR,
                Theme::ERROR,
            ),
        };
        let ink = mix(ink, ink_hot, t);
        let on_click = self.on_click.clone();
        let glyph = if self.size < 30. { 15. } else { 18. };
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded(Theme::CTL_RADIUS)
            .bg(mix(bg, bg_hot, t))
            .border_1()
            .border_color(mix(line, line_hot, t))
            .child(icon(self.glyph, px(glyph), ink))
            .tooltip(tip(self.label, self.keys))
            .when(!self.enabled, |d| d.opacity(Theme::DISABLED))
            .when(self.enabled, |d| {
                d.cursor_pointer().on_click(move |e, w, cx| on_click(e, w, cx))
            });
        track_hover(el, &hover)
    }
}

/// The play button's colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayTone {
    /// The signal-blue gradient.
    Accent,
    /// Amber ("Review request").
    Warn,
}

/// `.play`: the Steam PLAY button, 40 px, the accent gradient, 700 13 px tracked UPPERCASE.
pub fn play(
    id: impl Into<ElementId>,
    label: &str,
    glyph: Icon,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Play {
    Play {
        id: id.into(),
        label: tracked(label).into(),
        glyph,
        tone: PlayTone::Accent,
        enabled: true,
        tip: None,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct Play {
    id: ElementId,
    label: SharedString,
    glyph: Icon,
    tone: PlayTone,
    enabled: bool,
    tip: Option<(SharedString, Option<&'static str>)>,
    on_click: Click,
}

impl Play {
    pub fn tone(mut self, t: PlayTone) -> Self {
        self.tone = t;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn tip(mut self, label: impl Into<SharedString>, keys: Option<&'static str>) -> Self {
        self.tip = Some((label.into(), keys));
        self
    }
}

impl RenderOnce for Play {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (hover, t) = hot(&self.id, self.enabled, window, cx);
        // `filter: brightness(1.1)` on hover: both stops lighten a tenth.
        let lift = |c: Rgba| mix(c, Rgba { r: 1., g: 1., b: 1., a: c.a }, 0.1 * t);
        let (top, bottom) = match self.tone {
            PlayTone::Accent => (Theme::ACCENT, Theme::ACCENT_2),
            PlayTone::Warn => (Theme::WARNING, Theme::WARNING),
        };
        let on_click = self.on_click.clone();
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(40.))
            .pl(px(16.))
            .pr(px(22.))
            .rounded(Theme::CTL_RADIUS)
            .bg(linear_gradient(
                180.,
                linear_color_stop(lift(top), 0.),
                linear_color_stop(lift(bottom), 1.),
            ))
            .shadow(vec![
                inset(Rgba { r: 1., g: 1., b: 1., a: 0.28 }, 1.),
                inset(fade(Theme::ON_ACCENT, 0.25), -1.),
            ])
            .font_family(Theme::FONT_DISPLAY)
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .text_color(Theme::ON_ACCENT)
            .whitespace_nowrap()
            .child(icon(self.glyph, px(20.), Theme::ON_ACCENT))
            .child(self.label)
            .when_some(self.tip, |d, (l, k)| d.tooltip(tip(l, k)))
            .when(!self.enabled, |d| d.opacity(Theme::DISABLED))
            .when(self.enabled, |d| {
                d.cursor_pointer()
                    .active(|s| s.bg(Theme::ACCENT_2))
                    .on_click(move |e, w, cx| on_click(e, w, cx))
            });
        track_hover(el, &hover)
    }
}

/// A text button of the confirm popover (`.tbtn`): 30 px, dim; coral when `danger`.
pub fn tbtn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    danger: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Tbtn {
    Tbtn {
        id: id.into(),
        label: label.into(),
        danger,
        enabled,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct Tbtn {
    id: ElementId,
    label: SharedString,
    danger: bool,
    enabled: bool,
    on_click: Click,
}

impl RenderOnce for Tbtn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (hover, t) = hot(&self.id, self.enabled, window, cx);
        let (ink, ink_hot, bg_hot) = if self.danger {
            (Theme::ERROR, Theme::ERROR, Theme::ERROR_SOFT)
        } else {
            (Theme::TEXT_DIM, Theme::TEXT, Theme::HOVER_STRONG)
        };
        let on_click = self.on_click.clone();
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .h(px(30.))
            .px(px(12.))
            .rounded(px(7.))
            .bg(fade(bg_hot, t))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(mix(ink, ink_hot, t))
            .child(self.label)
            .when(!self.enabled, |d| d.opacity(Theme::DISABLED))
            .when(self.enabled, |d| {
                d.cursor_pointer().on_click(move |e, w, cx| on_click(e, w, cx))
            });
        track_hover(el, &hover)
    }
}

// ---------- Master list ----------

/// The 280 px list column: the filter on top, the body, and a foot (Add / Pair a device).
pub fn list_column(head: impl IntoElement, body: impl IntoElement, foot: Option<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(LIST_W))
        .h_full()
        .bg(Theme::SURFACE)
        .border_r_1()
        .border_color(Theme::LINE)
        .child(div().flex_none().pt(px(12.)).px(px(12.)).pb(px(6.)).child(head))
        .child(body)
        .children(foot)
}

/// The list's filter field frame (`.filter`): 32 px, the window background, line border, a
/// 16 px search glyph; the border turns signal blue while it has the focus.
pub fn filter_frame(focused: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(32.))
        .px(px(10.))
        .rounded(Theme::CTL_RADIUS)
        .bg(Theme::BG)
        .border_1()
        .border_color(if focused { Theme::ACCENT } else { Theme::LINE })
        .text_size(px(13.))
        .text_color(Theme::TEXT)
        .child(icon(Icon::Search, px(16.), Theme::TEXT_DIM))
}

/// A list group header (`.grp`): THIS PC (1), with the collapse caret.
#[allow(clippy::too_many_arguments)]
pub fn group_header(
    id: impl Into<ElementId>,
    label: &str,
    count: usize,
    open: bool,
    warn: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id: ElementId = id.into();
    let (hover, t) = hot(&id, true, window, cx);
    let turn = spring_to(child_id(id.clone(), "turn"), if open { 0. } else { 1. }, motion::CARET, window, cx);
    let base = if warn { Theme::WARNING } else { Theme::TEXT_DIM };
    let ink = if warn { base } else { mix(base, Theme::TEXT, t) };
    let el = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(GROUP_H))
        .pt(px(10.))
        .px(px(8.))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            icon(Icon::Expand, px(14.), ink)
                .with_transformation(Transformation::rotate(Radians(-std::f32::consts::FRAC_PI_2 * turn))),
        )
        .child(caps_label(label, 11., FontWeight::SEMIBOLD, ink))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink)
                .child(format!("({count})")),
        );
    track_hover(el, &hover)
}

/// What sits at a list row's left.
pub enum Lead {
    /// A 26 px icon tile, with a status dot at its corner.
    Tile { glyph: Icon, dot: Option<Rgba> },
    /// Any element (an app's cover thumbnail).
    Custom(AnyElement),
}

/// The tile's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowLook {
    Normal,
    /// The amber pending request.
    Pending,
}

/// A 40 px list row (`.row`). The selection pill is the list's, behind the rows.
pub struct ListRow {
    pub id: ElementId,
    pub lead: Lead,
    pub name: SharedString,
    pub meta: Option<AnyElement>,
    pub selected: bool,
    pub dim: bool,
    pub look: RowLook,
}

impl ListRow {
    pub fn render(self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let (hover, t) = hot(&self.id, !self.selected, window, cx);
        let lead = match self.lead {
            Lead::Tile { glyph, dot } => {
                let (bg, ink) = match (self.look, self.selected) {
                    (RowLook::Pending, _) => (Theme::WARNING_SOFT, Theme::WARNING),
                    (_, true) => (Theme::TAB_HOVER, Theme::ACCENT),
                    _ => (Theme::SURFACE_VARIANT, Theme::TEXT_DIM),
                };
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded(px(6.))
                    .bg(bg)
                    .child(icon(glyph, px(16.), ink))
                    .when_some(dot, |d, c| {
                        d.child(
                            div()
                                .absolute()
                                .right(px(-3.))
                                .bottom(px(-3.))
                                .size(px(10.))
                                .rounded_full()
                                .bg(c)
                                .border_2()
                                .border_color(Theme::SURFACE),
                        )
                    })
                    .into_any_element()
            }
            Lead::Custom(el) => el,
        };
        let el = div()
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(ROW_H))
            .px(px(10.))
            .rounded(Theme::CTL_RADIUS)
            .bg(fade(Theme::HOVER, t))
            .cursor_pointer()
            .when(self.dim, |d| d.opacity(Theme::DISABLED))
            .child(lead)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.name),
            )
            .children(self.meta);
        track_hover(el, &hover)
    }
}

/// A row's right meta (`.meta`): 11.5 px, dim unless colored.
pub fn row_meta(text: impl Into<SharedString>, color: Rgba) -> AnyElement {
    div()
        .flex_none()
        .text_size(px(11.5))
        .text_color(color)
        .whitespace_nowrap()
        .child(text.into())
        .into_any_element()
}

/// The selection pill (`.selpill`) at `top` in the list body: 14 % blue, a 1 px blue ring,
/// and a 3 px accent bar on its left. It glides between rows.
pub fn sel_pill(id: impl Into<ElementId>, top: Option<f32>, window: &mut Window, cx: &mut App) -> Option<Div> {
    let id: ElementId = id.into();
    let shown = ease_to(child_id(id.clone(), "on"), top.is_some(), motion::HOVER_MS, window, cx);
    let y = spring_to(child_id(id, "y"), top.unwrap_or(0.), motion::GLIDE_LEAD, window, cx);
    (shown > 0.01).then(|| {
        div()
            .absolute()
            .left(px(8.))
            .right(px(8.))
            .top(px(y))
            .h(px(ROW_H))
            .rounded(Theme::CTL_RADIUS)
            .bg(Theme::SELECTED)
            .border_1()
            .border_color(Theme::MENU_BORDER)
            .opacity(shown)
            .child(
                div()
                    .absolute()
                    .left(px(-1.))
                    .top(px(9.))
                    .bottom(px(9.))
                    .w(px(3.))
                    .rounded_r(px(3.))
                    .bg(Theme::ACCENT),
            )
    })
}

/// A list's foot (`.foothint`): an info glyph, a bold line and a dim one, in a line-bordered
/// box.
pub fn foot_hint(title: &str, body: &str) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(10.))
        .m(px(12.))
        .py(px(12.))
        .px(px(14.))
        .border_1()
        .border_color(Theme::LINE)
        .rounded(px(12.))
        .text_size(px(12.))
        .text_color(Theme::TEXT_DIM)
        .child(div().flex_none().mt(px(1.)).child(icon(Icon::Info, px(16.), Theme::ACCENT)))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::TEXT)
                        .child(title.to_owned()),
                )
                .child(body.to_owned()),
        )
}

/// The foot's button (`.addbtn`): 36 px, tracked UPPERCASE 600 12.5, a + glyph.
pub fn add_button(
    id: impl Into<ElementId>,
    label: &str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let id: ElementId = id.into();
    let (hover, t) = hot(&id, true, window, cx);
    let ink = mix(Theme::TEXT_DIM, Theme::TEXT, t);
    let b = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .w_full()
        .h(px(36.))
        .px(px(12.))
        .rounded(Theme::CTL_RADIUS)
        .bg(fade(Theme::HOVER, t))
        .cursor_pointer()
        .on_click(on_click)
        .child(icon(Icon::Add, px(18.), ink))
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink)
                .child(tracked(label)),
        );
    div()
        .flex_none()
        .py(px(10.))
        .px(px(12.))
        .border_t_1()
        .border_color(Theme::LINE)
        .child(track_hover(b, &hover))
}

// ---------- Detail ----------

/// The hero's copy, over the art.
pub struct HeroCopy {
    pub eyebrow: Div,
    pub title: AnyElement,
    pub sub: Option<AnyElement>,
}

/// The big title (`.h-title`): 700 36 px display (30 for long names), two lines at most.
pub fn hero_title(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    let size = if text.chars().count() > 30 { 30. } else { 36. };
    div()
        .mt(px(10.))
        .font_family(Theme::FONT_DISPLAY)
        .text_size(px(size))
        .line_height(px(size * 1.1))
        .font_weight(FontWeight::BOLD)
        .text_color(Theme::TEXT)
        .line_clamp(2)
        .text_ellipsis()
        .child(text)
}

/// The subtitle (`.h-sub`): 14.5 px dim, its bold parts in white.
pub fn hero_sub(parts: Vec<(SharedString, bool)>) -> Div {
    div()
        .mt(px(10.))
        .max_w(px(560.))
        .text_size(px(14.5))
        .line_height(px(21.))
        .text_color(Theme::TEXT_DIM)
        .child(rich(parts))
}

/// Text with bold white spans (the mockup's `<b>`), wrapping as one paragraph.
pub fn rich(parts: Vec<(SharedString, bool)>) -> gpui::StyledText {
    let mut text = String::new();
    let mut highlights = Vec::new();
    for (s, b) in &parts {
        let start = text.len();
        text.push_str(s);
        if *b {
            highlights.push((
                start..text.len(),
                gpui::HighlightStyle {
                    color: Some(Hsla::from(Theme::TEXT)),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                },
            ));
        }
    }
    gpui::StyledText::new(text).with_highlights(highlights)
}

/// The hero (`.hero`): 232 px, the background gradient, the glow and dot grid, the art on
/// the right, the copy on the left. `width` is the pane's width (for the background), and
/// `overlay` goes over the art in its 560×232 frame.
pub fn hero(
    tone: Tone,
    art: Option<std::sync::Arc<gpui::Image>>,
    width: f32,
    copy: HeroCopy,
    overlay: Vec<AnyElement>,
) -> Div {
    let (glow, glow_w) = art::hero_glow(tone, width);
    // Narrower than this, the art would sit under the title: the copy keeps the hero.
    let art = art.filter(|_| width >= HERO_ART_FROM);
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(HERO_H))
        .overflow_hidden()
        .bg(linear_gradient(
            180.,
            linear_color_stop(Theme::BG, 0.),
            linear_color_stop(Theme::SURFACE, 1.),
        ))
        .border_b_1()
        .border_color(Theme::LINE)
        .child(img(glow).absolute().top_0().left_0().w(px(glow_w)).h(px(HERO_H)))
        .when_some(art, |d, a| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .right(px(ART_RIGHT))
                    .w(px(ART_W))
                    .h(px(HERO_H))
                    .child(img(a).absolute().top_0().left_0().w(px(ART_W)).h(px(HERO_H)))
                    .children(overlay),
            )
        })
        .child(
            div()
                .relative()
                .pt(px(40.))
                .px(px(40.))
                .max_w(gpui::relative(0.62))
                .child(copy.eyebrow)
                .child(copy.title)
                .children(copy.sub),
        )
}

/// The play bar (`.playbar`): 72 px at least, the surface, a line under it.
pub fn play_bar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .min_h(px(72.))
        .pl(px(40.))
        .pr(px(24.))
        .bg(Theme::SURFACE)
        .border_b_1()
        .border_color(Theme::LINE)
}

/// The stat columns after the play button (`.stats`). One row tall: a stat that doesn't fit
/// wraps to a second row, which is clipped, so a narrow bar drops whole stats instead of
/// cutting one in half.
pub fn stats(items: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .content_start()
        .items_center()
        .h(px(STATS_H))
        .ml(px(28.))
        .min_w_0()
        .overflow_hidden()
        .children(items)
}

/// A stat column (`.stat`): the key in 700 10.5 tracked UPPERCASE, the value 600 13.5.
pub fn stat(key: &str, value: impl IntoElement, dim: bool) -> AnyElement {
    div()
        .flex_none()
        .px(px(22.))
        .border_l_1()
        .border_color(Theme::LINE)
        .child(caps_label(key, 10.5, FontWeight::BOLD, Theme::TEXT_DIM))
        .child(
            div()
                .mt(px(2.))
                .flex()
                .items_center()
                .gap(px(7.))
                .whitespace_nowrap()
                .text_size(px(13.5))
                .font_weight(if dim { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD })
                .text_color(if dim { Theme::TEXT_DIM } else { Theme::TEXT })
                .child(value),
        )
        .into_any_element()
}

/// The play bar's tools on the right.
pub fn tools() -> Div {
    div().flex().flex_none().items_center().gap(px(6.)).ml_auto().pl(px(16.))
}

/// The detail body (`.body`): the main column and the 300 px side column, or one column
/// stacked when the pane is narrow.
pub fn body(width: f32, main: Vec<AnyElement>, side: Vec<AnyElement>) -> Div {
    let col = |items: Vec<AnyElement>| div().flex().flex_col().gap(px(22.)).min_w_0().children(items);
    let two = width >= TWO_COLUMNS_FROM;
    div()
        .w_full()
        .max_w(px(CONTENT_MAX))
        .pt(px(24.))
        .pr(px(24.))
        .pb(px(32.))
        .pl(px(40.))
        .map(|d| {
            if two {
                d.flex()
                    .gap(px(28.))
                    .child(col(main).flex_1())
                    .when(!side.is_empty(), |d| d.child(col(side).w(px(300.)).flex_none()))
            } else {
                d.flex().flex_col().gap(px(22.)).child(col(main)).child(col(side))
            }
        })
}

/// A section header (`.sh`): tracked UPPERCASE 600 11, a hairline, then the count and an
/// action.
pub fn sh(title: &str, count: Option<usize>, action: Option<AnyElement>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .mb(px(10.))
        .min_h(px(16.))
        .child(caps_label(title, 11., FontWeight::SEMIBOLD, Theme::TEXT_DIM))
        .child(div().flex_1().h(px(1.)).bg(Theme::LINE))
        .when_some(count, |d, n| {
            d.child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(Theme::TEXT_DIM)
                    .child(n.to_string()),
            )
        })
        .children(action)
}

/// A section: its header and its card.
pub fn section(header: Div, card: impl IntoElement) -> AnyElement {
    div().flex().flex_col().child(header).child(card).into_any_element()
}

/// A card (`.card`): the surface, line border, radius 14.
pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .bg(Theme::SURFACE)
        .border_1()
        .border_color(Theme::LINE)
        .rounded(Theme::CARD_RADIUS)
        .overflow_hidden()
}

/// A key/value row (`.kv`): 13 px, the key dim, the value 600 on the right; a line above
/// unless it's the first.
pub fn kv(first: bool, key: &str, value: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .px(px(16.))
        .py(px(9.))
        .when(!first, |d| d.border_t_1().border_color(Theme::LINE))
        .text_size(px(13.))
        .child(div().flex_none().text_color(Theme::TEXT_DIM).child(key.to_owned()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
}

/// A monospace value (addresses, paths, ids).
pub fn mono(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .font_family(Theme::FONT_MONO)
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

/// A device row's 38 px tile (`.drow .tile`); `on` tints it blue.
pub fn drow_tile(glyph: Icon, on: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(38.))
        .rounded(px(9.))
        .bg(if on { Theme::TAB_HOVER } else { Theme::SURFACE_VARIANT })
        .child(icon(glyph, px(20.), if on { Theme::ACCENT } else { Theme::TEXT_DIM }))
}

/// A card row (`.drow`): 60 px at least, a line above unless first, white 5 % under the
/// pointer.
pub fn drow(id: impl Into<ElementId>, first: bool, selected: bool, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id: ElementId = id.into();
    let (hover, t) = hot(&id, true, window, cx);
    let el = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(14.))
        .min_h(px(60.))
        .pt(px(10.))
        .pb(px(10.))
        .pl(px(14.))
        .pr(px(12.))
        .when(!first, |d| d.border_t_1().border_color(Theme::LINE))
        .bg(if selected { mix(Theme::HIGHLIGHT, Theme::HOVER, t) } else { fade(Theme::HOVER, t) });
    track_hover(el, &hover)
}

/// The two lines of a card row: 600 14 and 12.5 dim, each on one line.
pub fn two_lines(t1: impl Into<SharedString>, t2: Option<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t1.into()),
        )
        .when_some(t2, |d, t| {
            d.child(div().truncate().text_size(px(12.5)).text_color(Theme::TEXT_DIM).child(t))
        })
}

/// The chip's tones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipTone {
    Plain,
    Dim,
    Good,
    Warn,
    Err,
}

/// A status chip (`.chip`): 24 px pill, 12 px 600.
pub fn status_chip(tone: ChipTone, lead_dot: bool, text: impl Into<SharedString>) -> Div {
    let (ink, line, bg) = match tone {
        ChipTone::Plain => (Theme::TEXT, Theme::LINE2, Theme::SURFACE_VARIANT),
        ChipTone::Dim => (Theme::TEXT_DIM, Theme::LINE2, Theme::SURFACE_VARIANT),
        ChipTone::Good => (Theme::GOOD, fade(Theme::GOOD, 0.35), Theme::GOOD_SOFT),
        ChipTone::Warn => (Theme::WARNING, fade(Theme::WARNING, 0.35), Theme::WARNING_SOFT),
        ChipTone::Err => (Theme::ERROR, Theme::DANGER_LINE, Theme::ERROR_SOFT),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .h(px(24.))
        .px(px(10.))
        .rounded(px(12.))
        .border_1()
        .border_color(line)
        .bg(bg)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink)
        .whitespace_nowrap()
        .when(lead_dot, |d| d.child(status_dot(ink, false)))
        .child(text.into())
}

/// A small tag (`.badge`): SYSTEM.
pub fn tag(text: &str) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.))
        .px(px(6.))
        .rounded(px(5.))
        .border_1()
        .border_color(Theme::LINE2)
        .child(caps_label(text, 10., FontWeight::BOLD, Theme::TEXT_DIM))
}

/// The coral notice (`.notice`): a warning glyph, a bold line and a dim paragraph, and an
/// action on the right.
pub fn notice(title: &str, body: &str, action: Option<AnyElement>) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(14.))
        .px(px(18.))
        .py(px(16.))
        .rounded(Theme::CARD_RADIUS)
        .border_1()
        .border_color(Theme::DANGER_LINE)
        .bg(Theme::ERROR_SOFT)
        .child(div().mt(px(1.)).child(icon(Icon::Warning, px(20.), Theme::ERROR)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(14.)).font_weight(FontWeight::BOLD).child(title.to_owned()))
                .child(div().text_size(px(13.)).text_color(Theme::TEXT_DIM).child(body.to_owned())),
        )
        .children(action.map(|a| div().flex_none().ml_auto().child(a)))
}

/// The numbered steps card (`.steps`): a 22 px numbered circle and the text, the first ones
/// done in blue.
pub fn steps(items: Vec<Step>, done: usize) -> Div {
    card().py(px(6.)).children(items.into_iter().enumerate().map(|(i, (parts, key))| {
        let is_done = i < done;
        div()
            .flex()
            .gap(px(12.))
            .px(px(16.))
            .py(px(9.))
            .text_size(px(13.))
            .text_color(Theme::TEXT_DIM)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(22.))
                    .rounded_full()
                    .bg(if is_done { Theme::SELECTED } else { Theme::SURFACE_VARIANT })
                    .border_1()
                    .border_color(if is_done { Theme::MENU_BORDER } else { Theme::LINE2 })
                    .text_size(px(11.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if is_done { Theme::ACCENT } else { Theme::TEXT })
                    .child((i + 1).to_string()),
            )
            .child(step_text(parts, key))
    }))
}

/// A step's text. With keycaps it's a wrapping row of words, so the caps sit inline at the
/// end of the sentence (gpui text can't hold an element); the last word and the caps stay
/// together on one line.
fn step_text(parts: Vec<(SharedString, bool)>, key: Option<&'static str>) -> Div {
    let Some(k) = key else {
        return div().flex_1().min_w_0().child(div().w_full().child(rich(parts)));
    };
    let mut words: Vec<(String, bool)> = parts
        .iter()
        .flat_map(|(t, b)| t.split_whitespace().map(move |w| (w.to_owned(), *b)))
        .collect();
    let last = words.pop();
    let word = |(w, b): (String, bool)| {
        div()
            .flex_none()
            .when(b, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(Theme::TEXT))
            .child(w)
    };
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .children(words.into_iter().map(|w| word(w).mr(px(3.5))))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .children(last.map(word))
                .child(kbds(k)),
        )
}

/// A plain paragraph card (`Not you?`).
pub fn note_card(parts: Vec<(SharedString, bool)>) -> Div {
    card()
        .px(px(16.))
        .py(px(14.))
        .text_size(px(13.))
        .text_color(Theme::TEXT_DIM)
        .child(rich(parts))
}

// ---------- Menus and popovers ----------

/// A menu panel (`.menu`): graphite, the blue 22 % border, radius 12, 6 px in.
pub fn menu(id: impl Into<ElementId>, m: motion::MenuMotion) -> Stateful<Div> {
    div()
        .id(id.into())
        .when(!m.closing, |d| d.occlude())
        .flex()
        .flex_col()
        .min_w(px(220.))
        .relative()
        .top(m.drop())
        .opacity(m.progress)
        .p(px(6.))
        .rounded(px(12.))
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_color(Theme::MENU_BORDER)
        .shadow(vec![float_shadow()])
        .font_family(Theme::FONT_TEXT)
}

/// The menu's title (`.mhead`).
pub fn menu_head(text: &str) -> Div {
    div()
        .pt(px(6.))
        .px(px(10.))
        .pb(px(4.))
        .max_w(px(260.))
        .truncate()
        .text_size(px(10.5))
        .font_weight(FontWeight::BOLD)
        .text_color(Theme::TEXT_DIM)
        .child(tracked(text))
}

/// A separator (`.msep`).
pub fn menu_sep() -> Div {
    div().h(px(1.)).mx(px(4.)).my(px(5.)).bg(Theme::LINE2)
}

/// A menu item (`.mi`): 32 px, a 17 px glyph, the label and its keys on the right; blue
/// 16 % under the pointer, coral when destructive.
pub fn mi(
    id: impl Into<ElementId>,
    glyph: Icon,
    label: impl Into<SharedString>,
    keys: Option<&'static str>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Mi {
    Mi {
        id: id.into(),
        glyph,
        label: label.into(),
        keys,
        danger: false,
        enabled: true,
        checked: None,
        on_click: Rc::new(on_click),
    }
}

#[derive(IntoElement)]
pub struct Mi {
    id: ElementId,
    glyph: Icon,
    label: SharedString,
    keys: Option<&'static str>,
    danger: bool,
    enabled: bool,
    checked: Option<bool>,
    on_click: Click,
}

impl Mi {
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    /// An option of a select: the ✓ in blue in place of the glyph when chosen.
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
}

impl RenderOnce for Mi {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (hover, t) = hot(&self.id, self.enabled, window, cx);
        let hot_bg = if self.danger { Theme::ERROR_SOFT } else { Theme::TAB_HOVER };
        let ink = if self.danger { Theme::ERROR } else { Theme::TEXT };
        let glyph_ink = if self.danger { Theme::ERROR } else { Theme::TEXT_DIM };
        let on_click = self.on_click.clone();
        let lead = match self.checked {
            Some(true) => icon(Icon::Tick, px(17.), Theme::ACCENT).into_any_element(),
            Some(false) => div().size(px(17.)).flex_none().into_any_element(),
            None => icon(self.glyph, px(17.), glyph_ink).into_any_element(),
        };
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(32.))
            .px(px(10.))
            .rounded(Theme::MENU_ITEM_RADIUS)
            .bg(fade(hot_bg, t))
            .text_size(px(13.))
            .text_color(ink)
            .child(lead)
            .child(div().flex_1().min_w_0().truncate().child(self.label))
            .when_some(self.keys, |d, k| d.child(kbds(k).ml(px(12.))))
            .when(!self.enabled, |d| d.opacity(Theme::DISABLED))
            .when(self.enabled, |d| {
                d.cursor_pointer().on_click(move |e, w, cx| on_click(e, w, cx))
            });
        track_hover(el, &hover)
    }
}

/// The coral confirm popover (`.pop.confirm`): 300 px, a 1.5 px coral edge, the question in
/// bold, a dim line, then Cancel and the coral action. It takes the focus when it opens so
/// Esc (cancel) and Enter (confirm) reach it.
#[allow(clippy::too_many_arguments)]
pub fn confirm(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    action: impl Into<SharedString>,
    enabled: bool,
    m: motion::MenuMotion,
    on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id: ElementId = id.into();
    let live = !m.closing;
    let focus = window
        .use_keyed_state(child_id(id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let opened = window.use_keyed_state(child_id(id.clone(), "opened"), cx, |_, _| false);
    // Focus on each opening, a reopening during the close animation included.
    let was_open = *opened.read(cx);
    if live && !was_open {
        opened.update(cx, |v, _| *v = true);
        window.focus(&focus, cx);
    } else if !live && was_open {
        opened.update(cx, |v, _| *v = false);
    }
    let on_cancel: Handler = Rc::new(on_cancel);
    let on_confirm: Handler = Rc::new(on_confirm);
    let (keys_cancel, keys_confirm) = (on_cancel.clone(), on_confirm.clone());
    let (b_cancel, b_confirm) = (on_cancel.clone(), on_confirm.clone());
    div()
        .id(id.clone())
        .track_focus(&focus)
        .when(live, |d| {
            d.occlude().on_mouse_down_out(on_dismiss).on_key_down(move |e: &gpui::KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => keys_cancel(w, cx),
                    "enter" if enabled => keys_confirm(w, cx),
                    _ => return,
                }
                cx.stop_propagation();
            })
        })
        .flex()
        .flex_col()
        .w(px(300.))
        .mt(px(6.))
        .relative()
        .top(m.drop())
        .opacity(m.progress)
        .p(px(16.))
        .rounded(px(12.))
        .bg(Theme::SURFACE_VARIANT)
        .border(px(1.5))
        .border_color(Theme::ERROR)
        .shadow(vec![float_shadow()])
        .font_family(Theme::FONT_TEXT)
        .child(
            div()
                .mb(px(4.))
                .font_family(Theme::FONT_DISPLAY)
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(Theme::TEXT)
                .child(title.into()),
        )
        .child(div().text_size(px(13.)).text_color(Theme::TEXT_DIM).child(body.into()))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(4.))
                .mt(px(14.))
                .child(tbtn(child_id(id.clone(), "cancel"), CANCEL, false, live, move |_, w, cx| b_cancel(w, cx)))
                .child(tbtn(child_id(id, "ok"), action, true, live && enabled, move |_, w, cx| b_confirm(w, cx))),
        )
}

pub const CANCEL: &str = "Cancel";

/// A floating element anchored under its trigger's right edge (a "⋯" menu, a confirm).
pub fn below_right(el: AnyElement) -> Div {
    div().absolute().right_0().top_full().child(gpui::deferred(
        gpui::anchored()
            .anchor(gpui::Anchor::TopRight)
            .snap_to_window_with_margin(px(8.))
            .child(el),
    ))
}

/// A floating element anchored under its trigger's left edge.
pub fn below_left(el: AnyElement) -> Div {
    div().absolute().left_0().top_full().child(gpui::deferred(
        gpui::anchored()
            .anchor(gpui::Anchor::TopLeft)
            .snap_to_window_with_margin(px(8.))
            .child(el),
    ))
}

/// A context menu at the pointer (window coordinates).
pub fn at_point(position: gpui::Point<Pixels>, el: AnyElement) -> AnyElement {
    gpui::deferred(
        gpui::anchored()
            .position(position)
            .snap_to_window_with_margin(px(8.))
            .child(el),
    )
    .with_priority(1)
    .into_any_element()
}

// ---------- Controls ----------

/// The switch (`.switch`): 40×22, a 16 px knob that slides 18 px.
pub fn switch(
    id: impl Into<ElementId>,
    checked: bool,
    enabled: bool,
    label: impl Into<SharedString>,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Switch {
    Switch {
        id: id.into(),
        checked,
        enabled,
        label: label.into(),
        on_change: Rc::new(on_change),
    }
}

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    enabled: bool,
    label: SharedString,
    on_change: Change,
}

pub const SWITCH_W: f32 = 40.;
pub const SWITCH_H: f32 = 22.;
pub const SWITCH_KNOB: f32 = 16.;

/// The knob's left edge inside the border: 2 px in, 18 px further while on.
pub fn switch_knob_x(on: f32) -> f32 {
    2. + (SWITCH_W - 2. - SWITCH_KNOB - 4.) * on
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window
            .use_keyed_state(child_id(self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let hover = hovered(self.id.clone(), window, cx);
        let h = ease_to(child_id(self.id.clone(), "hot"), hover.on && self.enabled, motion::HOVER_MS, window, cx);
        let track = ease_to(child_id(self.id.clone(), "track"), self.checked, motion::TRACK_MS, window, cx);
        let x = spring_to(
            child_id(self.id.clone(), "knob"),
            switch_knob_x(if self.checked { 1. } else { 0. }),
            motion::KNOB,
            window,
            cx,
        );
        let on_change = self.on_change.clone();
        let line = mix(mix(Theme::LINE2, Theme::TEXT_DIM, h), Theme::ACCENT, track);
        let el = gpui::base::Switch::new(self.id.clone())
            .checked(self.checked)
            .disabled(!self.enabled)
            .accessibility_label(self.label)
            .track_focus(&focus)
            .on_change(move |next, _, w, cx| on_change(&next, w, cx))
            .flex_none()
            .rounded_full()
            .when(focused, |d| d.shadow(vec![ring(Theme::ACCENT, 2.)]))
            .when(self.enabled, |d| d.cursor_pointer())
            .when(!self.enabled, |d| d.opacity(Theme::DISABLED))
            .child(
                div()
                    .relative()
                    .w(px(SWITCH_W))
                    .h(px(SWITCH_H))
                    .rounded(px(11.))
                    .bg(mix(Theme::SURFACE_VARIANT, Theme::ACCENT, track))
                    .border_1()
                    .border_color(line)
                    .child(
                        div()
                            .absolute()
                            .top(px(2.))
                            .left(px(x))
                            .size(px(SWITCH_KNOB))
                            .rounded_full()
                            .bg(mix(Theme::TEXT_DIM, Theme::ON_ACCENT, track)),
                    ),
            );
        track_hover(el, &hover)
    }
}

/// The select chip (`.select`): 32 px, 200–280 px wide, the value and a caret that turns.
pub fn select_chip(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    open: bool,
    enabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id: ElementId = id.into();
    let (hover, t) = hot(&id, enabled, window, cx);
    let turn = spring_to(child_id(id.clone(), "caret"), if open { 1. } else { 0. }, motion::CARET, window, cx);
    let line = if open { Theme::ACCENT } else { mix(Theme::LINE2, Theme::TEXT_DIM, t) };
    let el = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .h(px(32.))
        .min_w(px(200.))
        .max_w(px(280.))
        .pl(px(12.))
        .pr(px(8.))
        .rounded(Theme::CTL_RADIUS)
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_color(line)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(div().min_w_0().truncate().child(value.into()))
        .child(
            icon(Icon::Expand, px(18.), Theme::TEXT_DIM)
                .with_transformation(Transformation::rotate(Radians(std::f32::consts::PI * turn))),
        )
        .when(!enabled, |d| d.opacity(Theme::DISABLED))
        .when(enabled, |d| d.cursor_pointer());
    track_hover(el, &hover)
}

/// A text field frame (`.field`): 34 px (32 in settings rows), graphite, line border; signal
/// blue with a 1 px ring while focused, coral when `invalid`.
pub fn field(focused: bool, invalid: bool) -> Div {
    let line = if invalid {
        Theme::ERROR
    } else if focused {
        Theme::ACCENT
    } else {
        Theme::LINE2
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(34.))
        .px(px(10.))
        .min_w_0()
        .rounded(Theme::CTL_RADIUS)
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_color(line)
        .when(focused || invalid, |d| d.shadow(vec![ring(line, 1.)]))
        .text_size(px(13.))
        .text_color(Theme::TEXT)
}

/// The toast (`.toast`) at the bottom right, over the status strip.
pub fn toast(text: impl Into<SharedString>, ok: bool) -> Div {
    div()
        .absolute()
        .right(px(16.))
        .bottom(px(44.))
        .flex()
        .items_center()
        .gap(px(10.))
        .pl(px(12.))
        .pr(px(14.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_color(Theme::LINE2)
        .shadow(vec![BoxShadow {
            color: Hsla::from(Theme::SHADOW),
            offset: point(px(0.), px(14.)),
            blur_radius: px(40.),
            spread_radius: px(0.),
            inset: false,
        }])
        .text_size(px(13.))
        .child(icon(
            if ok { Icon::Check } else { Icon::Warning },
            px(18.),
            if ok { Theme::GOOD } else { Theme::WARNING },
        ))
        .child(text.into())
}

/// Text with the matches of `query` marked (`<mark>`): blue 16 % behind, white.
pub fn highlighted(text: &str, query: &str) -> gpui::StyledText {
    let ranges = match_ranges(text, query);
    let highlights = ranges
        .into_iter()
        .map(|r| {
            (
                r,
                gpui::HighlightStyle {
                    color: Some(Hsla::from(Theme::TEXT)),
                    background_color: Some(Hsla::from(Theme::TAB_HOVER)),
                    ..Default::default()
                },
            )
        })
        .collect::<Vec<_>>();
    gpui::StyledText::new(text.to_owned()).with_highlights(highlights)
}

/// Byte ranges of the case-insensitive matches of `query` in `text`.
pub fn match_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    let ql = q.to_lowercase();
    // Lowercasing can change byte lengths outside ASCII: only mark when no character's did,
    // so offsets in `lower` are offsets in `text`.
    let same_len = |c: char| c.to_lowercase().map(char::len_utf8).sum::<usize>() == c.len_utf8();
    if !text.chars().all(same_len) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = lower[from..].find(&ql) {
        let start = from + i;
        let end = start + ql.len();
        if text.is_char_boundary(start) && text.is_char_boundary(end) {
            out.push(start..end);
        }
        from = end;
    }
    out
}

/// Where row `index` of a list starts (from the list body's top), given each item's height.
pub fn row_top(heights: &[f32], index: usize) -> f32 {
    LIST_PAD_TOP + heights.iter().take(index).sum::<f32>()
}

/// A plain popover (`.pop`): 320 px, the blue 22 % border, a title, a line and a body.
pub fn popover(id: impl Into<ElementId>, m: motion::MenuMotion, title: &str, body: &str) -> Stateful<Div> {
    div()
        .id(id.into())
        .when(!m.closing, |d| d.occlude())
        .flex()
        .flex_col()
        .w(px(320.))
        .relative()
        .top(m.drop())
        .opacity(m.progress)
        .p(px(16.))
        .rounded(px(12.))
        .bg(Theme::SURFACE_VARIANT)
        .border_1()
        .border_color(Theme::MENU_BORDER)
        .shadow(vec![float_shadow()])
        .font_family(Theme::FONT_TEXT)
        .child(
            div()
                .mb(px(4.))
                .font_family(Theme::FONT_DISPLAY)
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .child(title.to_owned()),
        )
        .child(div().text_size(px(13.)).text_color(Theme::TEXT_DIM).child(body.to_owned()))
}

pub const PAIR_POP_TITLE: &str = "Waiting for a request";
pub const PAIR_POP_BODY: &str =
    "Open Clue on your tablet and pick this PC. The request shows up here, ready for the PIN.";
pub const CLOSE: &str = "Close";

/// "Pair a device": how pairing starts (on the tablet), and this PC's name to pick there.
pub fn pair_popover(
    id: impl Into<ElementId>,
    host: SharedString,
    m: motion::MenuMotion,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let id: ElementId = id.into();
    let on_close = Rc::new(on_close);
    let keys_close = on_close.clone();
    popover(id.clone(), m, PAIR_POP_TITLE, PAIR_POP_BODY)
        .when(!m.closing, |d| {
            d.on_mouse_down_out(on_dismiss).on_key_down(move |e: &gpui::KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    keys_close(w, cx);
                    cx.stop_propagation();
                }
            })
        })
        .child(
            card()
                .mt(px(12.))
                .bg(Theme::BG)
                .child(kv(true, "This PC", div().child(host))),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .mt(px(14.))
                .child(tbtn(child_id(id, "close"), CLOSE, false, !m.closing, move |_, w, cx| on_close(w, cx))),
        )
}

/// The settings hero strip (`.sethero`): 26 40 20 padding, the background gradient with a
/// blue glow on the right and the dot grid, the eyebrow over a 700 28 title and a dim line;
/// actions on the right, at the bottom. `width` is the pane's (for the background).
pub fn strip_hero(
    width: f32,
    eyebrow_text: &str,
    title: impl Into<SharedString>,
    sub: impl Into<SharedString>,
    acts: Option<AnyElement>,
) -> Div {
    let (glow, glow_w) = art::strip_glow(width);
    div()
        .relative()
        .flex()
        .flex_none()
        .items_end()
        .gap(px(16.))
        .w_full()
        .pt(px(26.))
        .pb(px(20.))
        .px(px(40.))
        .overflow_hidden()
        .bg(linear_gradient(
            180.,
            linear_color_stop(Theme::BG, 0.),
            linear_color_stop(Theme::SURFACE, 1.),
        ))
        .border_b_1()
        .border_color(Theme::LINE)
        .child(img(glow).absolute().top_0().left_0().w(px(glow_w)).h(px(art::STRIP_H)))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .child(eyebrow(None, eyebrow_text, Ink::Dim))
                .child(
                    div()
                        .mt(px(6.))
                        .font_family(Theme::FONT_DISPLAY)
                        .text_size(px(28.))
                        .line_height(px(32.))
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(title.into()),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .text_size(px(13.))
                        .text_color(Theme::TEXT_DIM)
                        .truncate()
                        .child(sub.into()),
                ),
        )
        .children(acts.map(|a| div().relative().flex().flex_none().gap(px(8.)).child(a)))
}

/// An empty state (`.empty`): 48 px of air, a 15 px white line over a dim one.
pub fn empty_state(title: &str, body: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .py(px(48.))
        .text_color(Theme::TEXT_DIM)
        .text_size(px(13.))
        .child(
            div()
                .mb(px(4.))
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::TEXT)
                .child(title.to_owned()),
        )
        .child(body.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_knob_slides_18_px() {
        assert_eq!(switch_knob_x(0.), 2.);
        assert_eq!(switch_knob_x(1.) - switch_knob_x(0.), 18.);
        // 1 px border on each side: the knob stops 2 px short of the inner edge.
        assert_eq!(switch_knob_x(1.) + SWITCH_KNOB + 2., SWITCH_W - 2.);
    }

    #[test]
    fn matches_are_case_insensitive_and_repeat() {
        assert_eq!(match_ranges("HDR and hdr", "hdr"), [0..3, 8..11]);
        assert!(match_ranges("Frame rate", "").is_empty());
        assert!(match_ranges("Frame rate", "zz").is_empty());
    }

    #[test]
    fn matches_stay_on_character_boundaries() {
        // Accented text keeps its byte lengths when lowercased: marked, on whole characters.
        let r = match_ranges("Pantalla Ñandú y ñandú", "ñandú");
        assert_eq!(r.len(), 2);
        for x in &r {
            assert!("Pantalla Ñandú y ñandú".is_char_boundary(x.start));
            assert!("Pantalla Ñandú y ñandú".is_char_boundary(x.end));
        }
        // A character whose lowercase is longer (İ): nothing is marked rather than a cut.
        assert!(match_ranges("İstanbul HDR", "hdr").is_empty());
    }

    #[test]
    fn the_pill_sits_on_its_row() {
        let h = [GROUP_H, ROW_H, GROUP_H, ROW_H, ROW_H];
        assert_eq!(row_top(&h, 0), LIST_PAD_TOP);
        assert_eq!(row_top(&h, 1), LIST_PAD_TOP + GROUP_H);
        assert_eq!(row_top(&h, 4), LIST_PAD_TOP + 2. * GROUP_H + 2. * ROW_H);
    }
}
