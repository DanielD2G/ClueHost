//! Form rows for the settings pages, as DroidDeck's `SettingsRow`: the label with a dim
//! description underneath on the left, the control on the right, and a "Requires restart"
//! badge after the label when the setting only applies after a restart. The rows are
//! stateless: the page owns the values, the open select and the input entities.

use crate::motion::{self, ease_to, hovered, menu_presence, mix, track_hover};
use crate::settings::schema::Field;
use crate::theme::Theme;
use crate::widgets::{badge, caret, field_frame, icon, menu_item, menu_panel, row, toggle, Icon};
use gpui::component::input::{Input, InputState};
use gpui::prelude::*;
use gpui::{
    anchored, deferred, div, px, Anchor, AnyElement, App, Context, Div, ElementId, Entity,
    Focusable, MouseButton, Pixels, SharedString, Stateful, Window,
};
use std::rc::Rc;

pub const REQUIRES_RESTART: &str = "Requires restart";
/// What an empty device value means: the host picks.
pub const AUTOMATIC: &str = "Automatic";

const NUMBER_WIDTH: Pixels = px(150.);
const TEXT_WIDTH: Pixels = px(240.);
const SELECT_MIN_WIDTH: Pixels = px(150.);
const SELECT_MAX_WIDTH: Pixels = px(280.);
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

/// On/off row with DroidDeck's toggle.
pub fn toggle_row(
    key: &str,
    text: RowText,
    checked: bool,
    enabled: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    row_frame(key, &text, None).child(toggle(
        SharedString::from(format!("switch-{key}")),
        checked,
        enabled,
        text.label.clone(),
        on_change,
    ))
}

type KeyHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Row with a value chip that opens a menu (DroidDeck's `ValueChip` and `AnchoredMenu`).
/// The page keeps which select is open (see [`OpenSelect`]). A press on the closed chip
/// calls `on_open(key)`; any press outside the open menu (the chip included) calls
/// `on_close(key)`, so the chip has no handler while open and one press never closes and
/// reopens. Both get this row's key, so pressing chip B while A is open ends with B open
/// whichever handler runs first, as long as closing only closes that key. `on_pick` gets the
/// chosen value and the page closes the menu.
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
    on_pick: impl Fn(&str, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let select = Select {
        key: key.to_string(),
        options: options.to_vec(),
        current: current.to_string(),
        open,
        enabled,
        on_open: Rc::new(on_open),
        on_close: Rc::new(on_close),
        on_pick: Rc::new(on_pick),
    };
    row_frame(key, &text, None).child(select)
}

#[derive(IntoElement)]
struct Select {
    key: String,
    options: Vec<(String, String)>,
    current: String,
    open: bool,
    enabled: bool,
    on_open: KeyHandler,
    on_close: KeyHandler,
    on_pick: KeyHandler,
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = self.key.clone();
        let chip_id = ElementId::from(SharedString::from(format!("select-{key}")));
        let open = self.open && self.enabled;
        let hover = hovered(chip_id.clone(), window, cx);
        let hot = ease_to(
            motion::child_id(chip_id.clone(), "hot"),
            self.enabled && (open || hover.on),
            motion::HOVER_MS,
            window,
            cx,
        );
        let shown = option_label(&self.options, &self.current).to_string();
        let on_open = self.on_open.clone();
        let chip = div()
            .id(chip_id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .min_h(Theme::CONTROL_HEIGHT)
            .min_w(SELECT_MIN_WIDTH)
            .max_w(SELECT_MAX_WIDTH)
            .pl(px(12.))
            .pr(px(10.))
            .rounded(Theme::FIELD_RADIUS)
            .bg(Theme::SURFACE_VARIANT)
            .border_1()
            .border_color(mix(Theme::LINE2, Theme::ACCENT, hot))
            .text_size(px(13.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(Theme::TEXT)
            .child(div().flex_1().min_w_0().truncate().child(shown))
            .child(caret(chip_id.clone(), open, px(16.), window, cx));
        let chip = track_hover(chip, &hover);
        let chip = if self.enabled && open {
            chip.cursor_pointer()
        } else if self.enabled {
            chip.cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    on_open(&key, window, cx)
                })
        } else {
            chip.opacity(Theme::DISABLED)
        };
        let m = menu_presence(
            motion::child_id(chip_id.clone(), "menu"),
            open,
            window,
            cx,
        );
        let list = m.shown.then(|| {
            let items = self.options.iter().map(|(value, label)| {
                let pick = self.on_pick.clone();
                let picked = value.clone();
                menu_item(
                    SharedString::from(format!("option-{}-{value}", self.key)),
                    label.clone(),
                    move |_, window, cx| pick(&picked, window, cx),
                )
                .checked(*value == self.current)
                .enabled(!m.closing)
            });
            let close_key = self.key.clone();
            let on_close = self.on_close.clone();
            div().absolute().right_0().top_full().child(deferred(
                anchored()
                    .anchor(Anchor::TopRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        menu_panel(SharedString::from(format!("select-list-{}", self.key)), m)
                            .max_h(MENU_MAX_HEIGHT)
                            .overflow_y_scroll()
                            .when(!m.closing, |d| {
                                d.on_mouse_down_out(move |_, window, cx| {
                                    on_close(&close_key, window, cx)
                                })
                            })
                            .children(items),
                    ),
            ))
        });
        div().relative().flex_none().child(chip).children(list)
    }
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
    row_frame(key, &text, error).child(field_box(state, NUMBER_WIDTH, true, window, cx))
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
    row_frame(key, &text, error).child(field_box(state, TEXT_WIDTH, false, window, cx))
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

/// The shared frame: label (plus restart badge) over the description or the error.
fn row_frame(key: &str, text: &RowText, error: Option<&'static str>) -> Stateful<Div> {
    let under: Option<AnyElement> = match error {
        Some(e) => Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(Theme::TEXT)
                .child(icon(Icon::Warning, px(14.), Theme::WARNING))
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
    row()
        .id(SharedString::from(format!("row-{key}")))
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
                        .gap(px(8.))
                        .min_w_0()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(text.label.clone()),
                        )
                        .when(text.restart, |d| d.child(badge(REQUIRES_RESTART))),
                )
                .children(under.map(|u| div().text_size(px(12.5)).child(u))),
        )
}

/// A text field: graphite, line border, radius 10, a 2 px signal-blue ring while focused.
fn field_box(
    state: &Entity<InputState>,
    width: Pixels,
    right_aligned: bool,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let input = Input::new(state).appearance(false);
    field_frame(focused, 12.).w(width).child(if right_aligned {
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
