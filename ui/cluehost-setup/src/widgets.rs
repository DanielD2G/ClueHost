//! The few controls the installer needs, drawn like the app's (`cluehost-app/src/library.rs`):
//! the same tokens (`theme.rs`), the same hover tweens and knob spring (`motion.rs`), the same
//! 8 px control radius and Material Symbols icons.

use crate::motion::{self, child_id, clear, ease_to, hovered, mix, spring_to, track_hover};
use crate::theme::Theme;
use gpui::prelude::*;
use gpui::{
    div, point, px, svg, App, AssetSource, BoxShadow, ClickEvent, ElementId, FontWeight, Hsla, Pixels, Result,
    Rgba, SharedString, Svg, Window, WindowControlArea,
};
use std::borrow::Cow;
use std::rc::Rc;

// ---------- Assets ----------

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$((concat!("icons/", $name, ".svg"),
             include_bytes!(concat!("../../cluehost-app/assets/icons/", $name, ".svg")) as &[u8])),*]
    };
}

static FILES: &[(&str, &[u8])] = icons!["close", "minimize", "tick", "warning", "info", "power"];

/// The Clue mark, as the app's title bar shows it.
pub static MARK_PNG: &[u8] = include_bytes!("../../cluehost-app/assets/clue.png");

pub struct SetupAssets;

impl AssetSource for SetupAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match FILES.iter().find(|(p, _)| *p == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> =
            FILES.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)).collect();
        out.extend(gpui::assets::Assets.list(path)?);
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Close,
    Minimize,
    Tick,
    Warning,
    Info,

    Power,
}

impl Icon {
    pub fn path(self) -> &'static str {
        match self {
            Icon::Close => "icons/close.svg",
            Icon::Minimize => "icons/minimize.svg",
            Icon::Tick => "icons/tick.svg",
            Icon::Warning => "icons/warning.svg",
            Icon::Info => "icons/info.svg",
            Icon::Power => "icons/power.svg",
        }
    }
}

pub fn icon(which: Icon, size: Pixels, color: Rgba) -> Svg {
    svg().path(which.path()).flex_none().size(px(f32::from(size))).text_color(color)
}

/// A solid ring around an element (the focus ring and the done glyph's halo).
pub fn ring(color: Rgba, spread: f32) -> BoxShadow {
    BoxShadow {
        color: Hsla::from(color),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset: false,
    }
}

// ---------- Buttons ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Ghost,
    Danger,
}

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The app's `.btn`: 40 px (large) or 32 px, 8 px radius, a 210 ms hover tween.
#[derive(IntoElement)]
pub struct Btn {
    id: ElementId,
    label: SharedString,
    kind: BtnKind,
    large: bool,
    on_click: Click,
}

pub fn btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Btn {
    Btn { id: id.into(), label: label.into(), kind, large: true, on_click: Rc::new(on_click) }
}

impl Btn {
    pub fn small(mut self) -> Self {
        self.large = false;
        self
    }
}

impl RenderOnce for Btn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = hovered(self.id.clone(), window, cx);
        let t = ease_to(child_id(self.id.clone(), "hot"), hover.on, motion::HOVER_MS, window, cx);
        let (bg, bg_hot, line, line_hot, ink, ink_hot) = match self.kind {
            BtnKind::Primary => (Theme::ACCENT, Theme::ACCENT_2, Theme::ACCENT, Theme::ACCENT_2, Theme::ON_ACCENT, Theme::ON_ACCENT),
            BtnKind::Ghost => (
                clear(Theme::HOVER_STRONG),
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
        };
        let on_click = self.on_click.clone();
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(if self.large { 40. } else { 32. }))
            .px(px(if self.large { 20. } else { 14. }))
            .min_w(px(if self.large { 112. } else { 0. }))
            .rounded(Theme::CTL_RADIUS)
            .bg(mix(bg, bg_hot, t))
            .border_1()
            .border_color(mix(line, line_hot, t))
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(mix(ink, ink_hot, t))
            .whitespace_nowrap()
            .cursor_pointer()
            .child(self.label)
            .on_click(move |e, w, cx| on_click(e, w, cx));
        track_hover(el, &hover)
    }
}

// ---------- Switch ----------

type Change = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// The app's `.switch`: 40×22, a 16 px knob that springs 18 px, the track tweened 180 ms.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    label: SharedString,
    on_change: Change,
}

pub fn switch(
    id: impl Into<ElementId>,
    checked: bool,
    label: impl Into<SharedString>,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Switch {
    Switch { id: id.into(), checked, label: label.into(), on_change: Rc::new(on_change) }
}

const SWITCH_W: f32 = 40.;
const SWITCH_H: f32 = 22.;
const SWITCH_KNOB: f32 = 16.;

fn knob_x(on: f32) -> f32 {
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
        let h = ease_to(child_id(self.id.clone(), "hot"), hover.on, motion::HOVER_MS, window, cx);
        let track = ease_to(child_id(self.id.clone(), "track"), self.checked, motion::TRACK_MS, window, cx);
        let x = spring_to(
            child_id(self.id.clone(), "knob"),
            knob_x(if self.checked { 1. } else { 0. }),
            motion::KNOB,
            window,
            cx,
        );
        let on_change = self.on_change.clone();
        let line = mix(mix(Theme::LINE2, Theme::TEXT_DIM, h), Theme::ACCENT, track);
        let el = gpui::base::Switch::new(self.id.clone())
            .checked(self.checked)
            .accessibility_label(self.label)
            .track_focus(&focus)
            .on_change(move |next, _, w, cx| on_change(&next, w, cx))
            .flex_none()
            .rounded_full()
            .cursor_pointer()
            .when(focused, |d| d.shadow(vec![ring(Theme::ACCENT, 2.)]))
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

// ---------- Caption buttons ----------

/// Minimize or close in the title bar: 46×40, white 7 % (close: coral) under the pointer.
pub fn caption_button(close: bool, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let id: &'static str = if close { "caption-close" } else { "caption-min" };
    let hover = hovered(id, window, cx);
    let t = ease_to(child_id(id, "hot"), hover.on, motion::HOVER_MS, window, cx);
    let (bg, ink) = if close { (Theme::ERROR, Theme::ON_ACCENT) } else { (Theme::HOVER_STRONG, Theme::TEXT) };
    let el = div()
        .id(id)
        .occlude()
        .window_control_area(if close { WindowControlArea::Close } else { WindowControlArea::Min })
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h(px(40.))
        .bg(mix(clear(bg), bg, t))
        .child(icon(if close { Icon::Close } else { Icon::Minimize }, px(15.), mix(Theme::TEXT_DIM, ink, t)));
    track_hover(el, &hover)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_embedded() {
        for i in [Icon::Close, Icon::Minimize, Icon::Tick, Icon::Warning, Icon::Info, Icon::Power] {
            let svg = SetupAssets.load(i.path()).unwrap().expect("embedded");
            assert!(svg.starts_with(b"<svg"));
        }
        assert!(MARK_PNG.starts_with(b"\x89PNG"));
    }

    #[test]
    fn knob_travels_18px() {
        assert_eq!(knob_x(0.), 2.);
        assert_eq!(knob_x(1.), 20.);
    }
}
