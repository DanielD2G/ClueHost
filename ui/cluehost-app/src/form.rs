//! Form rows for the settings pages. Each is a 56 px `pref_row`: the label with a dim
//! description underneath on the left, the control on the right, and a "Requires restart"
//! chip after the label when the setting only applies after a restart. The rows are
//! stateless: the page owns the values, the open select and the input entities.

use crate::settings::schema::Field;
use crate::theme::Theme;
use crate::widgets::{chip, icon, pref_row, Icon};
use gpui::component::input::{Input, InputState};
use gpui::component::switch::Switch;
use gpui::component::{Disableable, Sizable};
use gpui::prelude::*;
use gpui::{
    anchored, deferred, div, px, Anchor, AnyElement, App, Context, Div, Entity, Focusable,
    MouseButton, Pixels, SharedString, Stateful, Window,
};

pub const REQUIRES_RESTART: &str = "Requires restart";
/// What an empty device value means: the host picks.
pub const AUTOMATIC: &str = "Automatic";

const NUMBER_WIDTH: Pixels = px(150.);
const TEXT_WIDTH: Pixels = px(240.);
const SELECT_MAX_WIDTH: Pixels = px(260.);
const MENU_MAX_HEIGHT: Pixels = px(320.);

/// The left side of a row.
#[derive(Debug, Clone)]
pub struct RowText {
    pub label: SharedString,
    pub description: SharedString,
    pub restart: bool,
}

impl RowText {
    pub fn of(field: &Field) -> Self {
        RowText {
            label: field.label.clone().into(),
            description: field.description.clone().into(),
            restart: field.restart,
        }
    }
}

/// On/off row with a gpui-component `Switch` (track in the accent while on).
pub fn toggle_row(
    key: &str,
    text: RowText,
    checked: bool,
    enabled: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    row(key, &text, None).child(
        Switch::new(SharedString::from(format!("switch-{key}")))
            .checked(checked)
            .disabled(!enabled)
            .color(Theme::ACCENT)
            .with_size(gpui::component::Size::Large)
            .accessibility_label(text.label.clone())
            .on_change(on_change),
    )
}

/// Row with a pill that opens a list in the menu style of the "⋯" menu. The page keeps
/// which select is open (see [`OpenSelect`]). A press on the closed pill calls
/// `on_open(key)`; any press outside the open list (the pill included) calls
/// `on_close(key)`, so the pill has no handler while open and one press never closes and
/// reopens. Both get this row's key, so pressing pill B while A is open ends with B open
/// whichever handler runs first, as long as closing only closes that key. `on_pick` gets the
/// chosen value and the page closes the list.
#[allow(clippy::too_many_arguments)]
pub fn select_row(
    key: &str,
    text: RowText,
    options: &[(String, String)],
    current: &str,
    open: bool,
    enabled: bool,
    on_open: impl Fn(&str, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&str, &mut Window, &mut App) + 'static,
    on_pick: impl Fn(&str, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let shown = option_label(options, current).to_string();
    let (open_key, close_key) = (key.to_string(), key.to_string());
    let pill = div()
        .id(SharedString::from(format!("select-{key}")))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(40.))
        .max_w(SELECT_MAX_WIDTH)
        .pl(px(16.))
        .pr(px(10.))
        .rounded(Theme::FIELD_RADIUS)
        .bg(if open { Theme::CHIP } else { Theme::ROW })
        .text_size(px(15.))
        .text_color(Theme::TEXT)
        .child(div().min_w_0().truncate().child(shown))
        .child(icon(Icon::Expand, px(20.), Theme::TEXT_DIM))
        .map(|d| {
            if enabled && open {
                d.cursor_pointer()
            } else if enabled {
                d.cursor_pointer()
                    .hover(|d| d.bg(Theme::ROW_HOVER))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        on_open(&open_key, window, cx)
                    })
            } else {
                d.opacity(0.55)
            }
        });
    let list = (open && enabled).then(|| {
        let items = options.iter().map(|(value, label)| {
            let pick = on_pick.clone();
            let picked = value.clone();
            option_item(key, value, label, value == current, move |window, cx| {
                pick(&picked, window, cx)
            })
        });
        div().absolute().right_0().top_full().child(deferred(
            anchored()
                .anchor(Anchor::TopRight)
                .snap_to_window_with_margin(px(8.))
                .child(
                    div()
                        .id(SharedString::from(format!("select-list-{key}")))
                        .occlude()
                        .flex()
                        .flex_col()
                        .min_w(px(210.))
                        .max_h(MENU_MAX_HEIGHT)
                        .overflow_y_scroll()
                        .mt(px(4.))
                        .p(px(6.))
                        .rounded(Theme::CARD_RADIUS)
                        .bg(Theme::SURFACE_95)
                        .border_1()
                        .border_color(Theme::DIALOG_BORDER)
                        .on_mouse_down_out(move |_, window, cx| on_close(&close_key, window, cx))
                        .children(items),
                ),
        ))
    });
    row(key, &text, None).child(div().relative().flex_none().child(pill).children(list))
}

/// Which select of a page is open. `close` only closes the given key, so a close and an
/// open from the same press land on the open one in either order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenSelect(Option<String>);

impl OpenSelect {
    pub fn open(&mut self, key: &str) {
        self.0 = Some(key.to_string());
    }

    pub fn close(&mut self, key: &str) {
        if self.is_open(key) {
            self.0 = None;
        }
    }

    pub fn close_all(&mut self) {
        self.0 = None;
    }

    pub fn is_open(&self, key: &str) -> bool {
        self.0.as_deref() == Some(key)
    }
}

fn option_item(
    key: &str,
    value: &str,
    label: &str,
    selected: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("option-{key}-{value}")))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .h(px(44.))
        .px(px(12.))
        .rounded(px(10.))
        .text_size(px(15.))
        .text_color(Theme::TEXT)
        .cursor_pointer()
        .hover(|d| d.bg(Theme::ROW))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(div().flex_1().min_w_0().truncate().child(label.to_string()))
        .when(selected, |d| {
            d.child(icon(Icon::Check, px(18.), Theme::ACCENT))
        })
}

/// Whole-number row. Make its state with [`number_input`], so only digits get typed;
/// `error` (from `SettingsModel::edit_error`) replaces the description while it holds.
pub fn number_row(
    key: &str,
    text: RowText,
    state: &Entity<InputState>,
    error: Option<&'static str>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    row(key, &text, error).child(field_box(state, NUMBER_WIDTH, true, window, cx))
}

/// Free-text row.
pub fn text_row(
    key: &str,
    text: RowText,
    state: &Entity<InputState>,
    error: Option<&'static str>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    row(key, &text, error).child(field_box(state, TEXT_WIDTH, false, window, cx))
}

/// Input state for [`number_row`]: rejects any keystroke that wouldn't leave a whole number
/// (or its start) in the field. A minus is allowed only when the range has negatives.
pub fn number_input<T: 'static>(
    value: &str,
    allow_negative: bool,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Entity<InputState> {
    let value = value.to_string();
    cx.new(move |cx| {
        InputState::new(window, cx)
            .validate(move |s, _| is_partial_int(s, allow_negative))
            .default_value(value)
    })
}

/// Input state for [`text_row`].
pub fn text_input<T: 'static>(
    value: &str,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Entity<InputState> {
    let value = value.to_string();
    cx.new(move |cx| InputState::new(window, cx).default_value(value))
}

/// Text that is a whole number or on its way to one: empty, a lone minus, or digits.
pub fn is_partial_int(s: &str, allow_negative: bool) -> bool {
    let digits = match s.strip_prefix('-') {
        Some(rest) if allow_negative => rest,
        Some(_) => return false,
        None => s,
    };
    digits.len() <= 18 && digits.bytes().all(|b| b.is_ascii_digit())
}

/// The label of `current` among `options`; an unlisted empty value reads "Automatic", and
/// any other unlisted value shows as itself (a device that isn't connected right now).
pub fn option_label<'a>(options: &'a [(String, String)], current: &'a str) -> &'a str {
    match options.iter().find(|(v, _)| v == current) {
        Some((_, label)) => label,
        None if current.is_empty() => AUTOMATIC,
        None => current,
    }
}

/// The shared frame: label (plus restart chip) over the description or the error.
fn row(key: &str, text: &RowText, error: Option<&'static str>) -> Stateful<Div> {
    let under: Option<AnyElement> = match error {
        Some(e) => Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(Theme::TEXT)
                .child(icon(Icon::Warning, px(14.), Theme::TEXT_DIM))
                .child(div().min_w_0().truncate().child(e))
                .into_any_element(),
        ),
        None if !text.description.is_empty() => Some(
            div()
                .min_w_0()
                .truncate()
                .text_color(Theme::TEXT_DIM)
                .child(text.description.clone())
                .into_any_element(),
        ),
        None => None,
    };
    pref_row()
        .id(SharedString::from(format!("row-{key}")))
        .pr(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .min_w_0()
                        .child(div().min_w_0().truncate().child(text.label.clone()))
                        .when(text.restart, |d| d.child(chip(None, REQUIRES_RESTART))),
                )
                .children(under.map(|u| div().text_size(px(13.)).child(u))),
        )
}

/// Text field in the rename style: radius 16, white 8 %, accent border while focused.
fn field_box(
    state: &Entity<InputState>,
    width: Pixels,
    right_aligned: bool,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let input = Input::new(state).appearance(false);
    div()
        .flex()
        .flex_none()
        .items_center()
        .w(width)
        .h(px(40.))
        .px(px(12.))
        .rounded(Theme::FIELD_RADIUS)
        .bg(Theme::ROW)
        .border_2()
        .border_color(if focused {
            Theme::ACCENT
        } else {
            Theme::FIELD_BORDER
        })
        .text_size(px(15.))
        .text_color(Theme::TEXT)
        .child(if right_aligned {
            input.text_right()
        } else {
            input
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_field_takes_digits_only() {
        assert!(is_partial_int("", false));
        assert!(is_partial_int("150000", false));
        assert!(!is_partial_int("12a", false));
        assert!(!is_partial_int("1.5", false));
        assert!(!is_partial_int(" 1", false));
        assert!(!is_partial_int("-", false));
        assert!(!is_partial_int("-3", false));
        assert!(is_partial_int("-", true));
        assert!(is_partial_int("-3", true));
        assert!(!is_partial_int("3-", true));
        assert!(!is_partial_int("--3", true));
        // Longer than an i64 can hold.
        assert!(!is_partial_int("1234567890123456789", false));
    }

    #[test]
    fn open_select_is_order_independent() {
        let mut a_then_b = OpenSelect::default();
        a_then_b.open("a");
        // Pressing pill B while A is open: close(a) and open(b), in either order.
        a_then_b.close("a");
        a_then_b.open("b");
        let mut b_then_a = OpenSelect::default();
        b_then_a.open("a");
        b_then_a.open("b");
        b_then_a.close("a");
        assert_eq!(a_then_b, b_then_a);
        assert!(b_then_a.is_open("b") && !b_then_a.is_open("a"));
        b_then_a.close("b");
        assert!(!b_then_a.is_open("b"));
        b_then_a.open("c");
        b_then_a.close_all();
        assert!(!b_then_a.is_open("c"));
    }

    #[test]
    fn option_label_falls_back() {
        let options = vec![
            ("0".to_string(), "Automatic".to_string()),
            ("1".into(), "Off".into()),
        ];
        assert_eq!(option_label(&options, "1"), "Off");
        assert_eq!(option_label(&[], ""), AUTOMATIC);
        assert_eq!(option_label(&options, "7"), "7");
        let devices = vec![(String::new(), "Default".to_string())];
        assert_eq!(option_label(&devices, ""), "Default");
    }

    #[test]
    fn row_text_copies_the_field() {
        let field = Field {
            key: "port".into(),
            kind: crate::settings::schema::FieldKind::Text,
            label: "Port".into(),
            description: "Base port.".into(),
            default: "47989".into(),
            restart: true,
            visible_when: None,
        };
        let text = RowText::of(&field);
        assert_eq!(text.label.as_ref(), "Port");
        assert_eq!(text.description.as_ref(), "Base port.");
        assert!(text.restart);
        assert_eq!(REQUIRES_RESTART, "Requires restart");
    }
}
