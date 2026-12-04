//! Shared pieces under the Library vocabulary: the icon set, tracked UPPERCASE, the
//! centered state (empty, loading, error) and the close guard of popovers.

use crate::theme::Theme;
use gpui::prelude::*;
use gpui::{div, px, svg, AnyElement, Div, Pixels, Rgba, SharedString, Svg};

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
    Power,
    Info,
    Tick,
    Videocam,
    Volume,
    Keyboard,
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
            Icon::Power => "icons/power.svg",
            Icon::Info => "icons/info.svg",
            Icon::Tick => "icons/tick.svg",
            Icon::Videocam => "icons/videocam.svg",
            Icon::Volume => "icons/volume.svg",
            Icon::Keyboard => "icons/keyboard.svg",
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
}
