//! Motion, the DroidDeck way (`Motion` in DroidDeck's `FrontEndScreen.kt`): one easing,
//! a few base durations and springs. Everything here is state-driven: a value moves only
//! when its target changes and stops asking for frames once it lands, so nothing animates
//! while the app is idle (the pairing pulse and caret are the only loops, and they stop
//! with the window inactive).
//!
//! The tweens and springs come from `gpui::base::motion`, which keeps their state per
//! element id across frames and retargets from wherever a value is.

use crate::theme::Theme;
use gpui::base::{Easing, Presence, PresencePhase, Spring, Transition, TransitionId};
use gpui::prelude::*;
use gpui::{px, Animation, AnimationExt, App, ElementId, Pixels, Rgba, Window};
use std::time::Duration;

/// DroidDeck's `Motion.Ease`: cubic-bezier(0.2, 0.8, 0.2, 1).
pub const EASE: (f32, f32, f32, f32) = (0.2, 0.8, 0.2, 1.0);

/// Hover and fill colors.
pub const HOVER_MS: u64 = 210;
/// A toggle's track color.
pub const TRACK_MS: u64 = 180;
/// A menu opening (fade, and the drop that stands in for the scale).
pub const MENU_OPEN_MS: u64 = 180;
/// A menu closing.
pub const MENU_CLOSE_MS: u64 = 140;
/// Page content entering ("Rise").
pub const RISE_MS: u64 = 450;
/// Delay between two rising groups.
pub const RISE_STAGGER_MS: u64 = 60;
/// How far rising content travels up.
pub const RISE_FROM: f32 = 8.;
/// The highlight bar fading in ("shownBar").
pub const BAR_IN_MS: u64 = 140;
/// The highlight bar fading out.
pub const BAR_OUT_MS: u64 = 100;
/// How far a menu drops while it opens, in place of DroidDeck's scale from 0.94.
pub const MENU_DROP: f32 = 6.;
/// Horizontal nudge of a menu item under the pointer.
pub const MENU_NUDGE: f32 = 2.;

/// The leading edge of the rail pill: DroidDeck's `Motion.sp(0.62, 700)`.
pub const GLIDE_LEAD: Spring = spring_of(0.62, 237).with_epsilon(0.25);
/// The trailing edge: `Motion.sp(0.78, 360)`, which also lags the lead (DroidDeck delays it
/// 40 ms; a softer spring gives the same stretch without a timer).
pub const GLIDE_TRAIL: Spring = spring_of(0.78, 363).with_epsilon(0.25);
/// The toggle knob, in pixels: `Motion.sp(0.7)`, a touch bouncier so the overshoot shows.
pub const KNOB: Spring = spring_of(0.62, 314).with_epsilon(0.1);
/// A rotating caret (0..1 of a half turn): `Motion.sp(0.6)`.
pub const CARET: Spring = spring_of(0.6, 314);
/// A menu item's nudge, in pixels: `Motion.sp(0.5)`.
pub const NUDGE: Spring = spring_of(0.5, 314).with_epsilon(0.05);

/// A Compose spring as a base `Spring`: its damping ratio and its undamped period
/// `2π / √stiffness` in ms (237 ms ≈ stiffness 700, 314 ≈ 400, 363 ≈ 300).
const fn spring_of(damping: f32, period_ms: u64) -> Spring {
    Spring::new(Duration::from_millis(period_ms)).with_damping(damping)
}

/// A tween of `ms` on the shared easing.
pub fn tween(ms: u64) -> Transition {
    let (x1, y1, x2, y2) = EASE;
    let easing = Easing::cubic_bezier(x1, y1, x2, y2).unwrap_or(Easing::EaseOut);
    Transition::new(Duration::from_millis(ms)).easing(easing)
}

/// 0 → 1 while `on`, tweened over `ms` (and back). Keyed by `id` within the current view.
pub fn ease_to(
    id: impl Into<TransitionId>,
    on: bool,
    ms: u64,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    gpui::base::transition(id, if on { 1f32 } else { 0. }, tween(ms), window, cx)
}

/// `target` approached by `policy`, keyed by `id`.
pub fn spring_to(
    id: impl Into<TransitionId>,
    target: f32,
    policy: Spring,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    gpui::base::spring(id, target, policy, window, cx)
}

/// `target` approached by a tween of `ms` on the shared easing, keyed by `id` (the nav
/// underline's `left .26s var(--ease)`).
pub fn tween_to(
    id: impl Into<TransitionId>,
    target: f32,
    ms: u64,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    gpui::base::transition(id, target, tween(ms), window, cx)
}

/// The nav underline gliding to the current section.
pub const NAV_GLIDE_MS: u64 = 260;

/// `a` mixed toward `b` by `t` (0..=1), channel by channel.
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0., 1.);
    let l = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: l(a.r, b.r),
        g: l(a.g, b.g),
        b: l(a.b, b.b),
        a: l(a.a, b.a),
    }
}

/// `c` with its alpha scaled by `k`.
pub fn fade(c: Rgba, k: f32) -> Rgba {
    Rgba {
        a: c.a * k.clamp(0., 1.),
        ..c
    }
}

/// Fully transparent `c`: the start of a fill that fades in without shifting hue.
pub fn clear(c: Rgba) -> Rgba {
    fade(c, 0.)
}

/// `id`'s labeled child: a key for state that belongs to the element `id`.
pub fn child_id(id: impl Into<ElementId>, name: &'static str) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(id.into()), name.into())
}

/// Whether the element keyed `id` is under the pointer, for hover tweens. Pair it with
/// [`track_hover`] on that element.
pub fn hovered(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> HoverState {
    let state = window.use_keyed_state(child_id(id, "hover"), cx, |_, _| false);
    HoverState {
        on: *state.read(cx),
        state,
    }
}

pub struct HoverState {
    pub on: bool,
    state: gpui::Entity<bool>,
}

/// Records the pointer entering and leaving `el` in `hover`, which re-renders the view.
pub fn track_hover<E: StatefulInteractiveElement>(el: E, hover: &HoverState) -> E {
    let state = hover.state.clone();
    el.on_hover(move |on, _, cx| {
        state.update(cx, |v, cx| {
            if *v != *on {
                *v = *on;
                cx.notify();
            }
        })
    })
}

/// DroidDeck's `Rise`: the element fades in and slides up into place, `index` steps of the
/// stagger late. Runs once per mount: switching pages mounts it again.
pub fn rise<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    index: usize,
    el: E,
) -> impl IntoElement {
    let delay = (index as u64 * RISE_STAGGER_MS) as f32;
    let total = RISE_MS as f32 + delay;
    let (x1, y1, x2, y2) = EASE;
    let curve = Easing::cubic_bezier(x1, y1, x2, y2).unwrap_or(Easing::EaseOut);
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(total as u64)),
        move |el, t| {
            // The animation runs on linear time; the delay and the curve are applied here.
            let local = ((t * total - delay) / RISE_MS as f32).clamp(0., 1.);
            let e = curve.sample(local);
            el.relative().top(px(RISE_FROM * (1. - e))).opacity(0.35 + 0.65 * e)
        },
    )
}

/// How far a menu has opened (1) or closed (0), and whether it still shows. Keep the menu
/// rendered while `should_render`; while it closes it shouldn't take input.
pub fn menu_presence(
    id: impl Into<TransitionId>,
    open: bool,
    window: &mut Window,
    cx: &mut App,
) -> MenuMotion {
    let ms = if open { MENU_OPEN_MS } else { MENU_CLOSE_MS };
    let sample = Presence::new(id, open)
        .transition(tween(ms))
        .sample(window, cx);
    MenuMotion {
        shown: sample.should_render(),
        closing: matches!(sample.phase, PresencePhase::Exiting),
        progress: match sample.phase {
            PresencePhase::Present => 1.,
            PresencePhase::Absent => 0.,
            _ => sample.progress,
        },
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MenuMotion {
    pub shown: bool,
    pub closing: bool,
    pub progress: f32,
}

impl MenuMotion {
    /// The menu's offset from its resting place.
    pub fn drop(&self) -> Pixels {
        px(-MENU_DROP * (1. - self.progress))
    }
}

/// DroidDeck's `shownBar`: a 3 px accent bar that fades in under (or beside) what it marks.
/// `t` comes from [`ease_to`] with [`BAR_IN_MS`] / [`BAR_OUT_MS`].
pub fn shown_bar(t: f32, vertical: bool) -> gpui::Div {
    let bar = gpui::div()
        .absolute()
        .rounded(px(2.))
        .bg(fade(Theme::ACCENT, t));
    if vertical {
        bar.left_0()
            .top(gpui::relative(0.25))
            .h(gpui::relative(0.5))
            .w(px(3.))
    } else {
        bar.bottom_0()
            .left(gpui::relative(0.32))
            .w(gpui::relative(0.36))
            .h(px(3.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_and_fade() {
        let a = Theme::SURFACE_VARIANT;
        let b = Theme::ACCENT;
        assert_eq!(mix(a, b, 0.), a);
        assert_eq!(mix(a, b, 1.), b);
        // Out of range clamps: a spring's overshoot never paints past the target color.
        assert_eq!(mix(a, b, 1.3), b);
        assert_eq!(fade(b, 0.5).a, 0.5);
        assert_eq!(clear(b).a, 0.);
        assert_eq!(clear(b).r, b.r);
    }

    #[test]
    fn the_shared_easing_is_droiddecks() {
        assert_eq!(EASE, (0.2, 0.8, 0.2, 1.0));
        let (x1, y1, x2, y2) = EASE;
        let curve = Easing::cubic_bezier(x1, y1, x2, y2).unwrap();
        assert!((curve.sample(0.) - 0.).abs() < 1e-4);
        assert!((curve.sample(1.) - 1.).abs() < 1e-4);
        // Fast out of the gate: well past halfway at a quarter of the time.
        assert!(curve.sample(0.25) > 0.6);
    }

    #[test]
    fn durations() {
        assert_eq!((MENU_OPEN_MS, MENU_CLOSE_MS), (180, 140));
        assert_eq!((RISE_MS, RISE_STAGGER_MS), (450, 60));
        assert_eq!(TRACK_MS, 180);
        assert!((200..=220).contains(&HOVER_MS));
    }
}
