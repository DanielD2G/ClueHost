//! Form rows of the settings pages, as the Library mockup's `.srow`: the label (600 14) over a
//! dim description of two lines at most on the left, the control on the right; a crumb
//! ("Video › Codecs") over the label in search results, and the matches marked. A "Restart"
//! tag follows the label of settings that only apply after a restart. The rows are stateless:
//! the page owns the values, the open select and the input entities.

use crate::library::{field, highlighted, menu, mi, select_chip, switch, tag};
use crate::motion::{self, hovered, menu_presence, track_hover};
use crate::settings::schema::Field;
use crate::theme::Theme;
use crate::widgets::{icon, Icon};
use gpui::component::input::{Input, InputState};
use gpui::prelude::*;
use gpui::{
    anchored, deferred, div, px, Anchor, AnyElement, App, Context, Div, ElementId, Entity,
    Focusable, FontWeight, MouseButton, Pixels, SharedString, Stateful, Window,
};
use std::rc::Rc;

pub const REQUIRES_RESTART: &str = "Restart";
/// What an empty device value means: the host picks.
pub const AUTOMATIC: &str = "Automatic";

const FIELD_WIDTH: Pixels = px(200.);
const MENU_MAX_HEIGHT: Pixels = px(320.);

/// The left side of a row.
#[derive(Debug, Clone)]
pub struct RowText {
    pub label: SharedString,
    pub description: SharedString,
    pub restart: bool,
    /// "Video › Codecs" in search results.
    pub crumb: Option<SharedString>,
    /// The search, marked in the label and the description.
    pub query: SharedString,
}

impl RowText {
    pub fn of(field: &Field) -> Self {
        RowText {
            label: field.label.clone().into(),
            description: field.description.clone().into(),
            restart: field.restart,
            crumb: None,
            query: SharedString::default(),
        }
    }
}

/// On/off row with the switch.
pub fn toggle_row(
    key: &str,
    text: RowText,
    checked: bool,
    enabled: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    row_frame(key, &text, None, window, cx).child(ctl(switch(
        SharedString::from(format!("switch-{key}")),
        checked,
        enabled,
        text.label.clone(),
        on_change,
    )))
}

type KeyHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Row with a select chip that opens a menu of options. The page keeps which select is open
/// (see [`OpenSelect`]). A press on the closed chip calls `on_open(key)`; any press outside
/// the open menu (the chip included) calls `on_close(key)`, so the chip has no handler while
/// open and one press never closes and reopens. `on_pick` gets the chosen value and the page
/// closes the menu.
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
    window: &mut Window,
    cx: &mut App,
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
    row_frame(key, &text, None, window, cx).child(ctl(select))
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
        let shown = option_label(&self.options, &self.current).to_string();
        let on_open = self.on_open.clone();
        let chip = select_chip(chip_id.clone(), shown, open, self.enabled, window, cx);
        let chip = if self.enabled && !open {
            chip.on_mouse_down(MouseButton::Left, move |_, window, cx| on_open(&key, window, cx))
        } else {
            chip
        };
        let m = menu_presence(motion::child_id(chip_id.clone(), "menu"), open, window, cx);
        let list = m.shown.then(|| {
            let items = self.options.iter().map(|(value, label)| {
                let pick = self.on_pick.clone();
                let picked = value.clone();
                mi(
                    SharedString::from(format!("option-{}-{value}", self.key)),
                    Icon::Tick,
                    label.clone(),
                    None,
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
                        menu(SharedString::from(format!("select-list-{}", self.key)), m)
                            .mt(px(6.))
                            .max_h(MENU_MAX_HEIGHT)
                            .overflow_y_scroll()
                            .when(!m.closing, |d| {
                                d.on_mouse_down_out(move |_, window, cx| on_close(&close_key, window, cx))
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
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let input = field_box(state, true, error.is_some(), window, cx);
    row_frame(key, &text, error, window, cx).child(ctl(input))
}

/// Free-text row.
pub fn text_row(
    key: &str,
    text: RowText,
    state: &Entity<InputState>,
    error: Option<&'static str>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let input = field_box(state, false, false, window, cx);
    row_frame(key, &text, error, window, cx).child(ctl(input))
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

/// The control column (`.ctl`): 200 px at least, right-aligned.
fn ctl(el: impl IntoElement) -> Div {
    div().flex().flex_none().justify_end().min_w(px(200.)).child(el)
}

/// The shared frame (`.srow`): crumb, label (plus the restart tag) over the description or
/// the error; white 5 % under the pointer.
fn row_frame(
    key: &str,
    text: &RowText,
    error: Option<&'static str>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id = ElementId::from(SharedString::from(format!("row-{key}")));
    let hover = hovered(id.clone(), window, cx);
    let t = motion::ease_to(motion::child_id(id.clone(), "hot"), hover.on, motion::HOVER_MS, window, cx);
    let under: Option<AnyElement> = match error {
        Some(e) => Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mt(px(2.))
                .text_size(px(12.5))
                .text_color(Theme::TEXT)
                .child(icon(Icon::Warning, px(14.), Theme::WARNING))
                .child(div().min_w_0().truncate().child(e))
                .into_any_element(),
        ),
        None if !text.description.is_empty() => Some(
            div()
                .mt(px(2.))
                .max_w(px(640.))
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(Theme::TEXT_DIM)
                .line_clamp(2)
                .text_ellipsis()
                .child(highlighted(&text.description, &text.query))
                .into_any_element(),
        ),
        None => None,
    };
    let el = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(24.))
        .pt(px(13.))
        .pb(px(13.))
        .pl(px(18.))
        .pr(px(16.))
        .bg(motion::fade(Theme::HOVER, t))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .when_some(text.crumb.clone(), |d, c| {
                    d.child(div().mb(px(1.)).text_size(px(11.)).text_color(Theme::TEXT_DIM).child(c))
                })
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
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(highlighted(&text.label, &text.query)),
                        )
                        .when(text.restart, |d| d.child(tag(REQUIRES_RESTART))),
                )
                .children(under),
        );
    track_hover(el, &hover)
}

/// A text field (`.field`, 32 px in a row): graphite, line border, signal blue while focused.
fn field_box(state: &Entity<InputState>, right_aligned: bool, invalid: bool, window: &Window, cx: &App) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let input = Input::new(state).appearance(false);
    field(focused, invalid)
        .h(px(32.))
        .w(FIELD_WIDTH)
        .child(div().flex_1().min_w_0().child(if right_aligned { input.text_right() } else { input }))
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
        assert_eq!(REQUIRES_RESTART, "Restart");
    }
}
