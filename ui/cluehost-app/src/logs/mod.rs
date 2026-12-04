//! The Logs page, in the Library's language: the 280 px column holds the search and the
//! level filters with their counts; the detail has a hero strip (the line counts, Jump to
//! latest and Export) over the monospace log card, a virtualized list that follows the end
//! until scrolled up. The log is read with `logs.read` every second while the page is
//! shown, the window is on screen and the host is connected.

pub mod model;

use crate::keys;
use crate::library::{
    btn, foot_hint, caps_label, card, filter_frame, highlighted, kbds, list_column, sel_pill, status_chip,
    strip_hero, toast, ChipTone, LIST_PAD_TOP, LIST_W, ROW_H,
};
use crate::motion::{child_id, ease_to, fade, hovered, rise, track_hover, HOVER_MS};
use crate::selection::{step, Move};
use crate::theme::Theme;
use crate::widgets::{centered_state, icon, Icon, StateLead};
use cluehost_client::ClientHandle;
use cluehost_proto::ErrorBody;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::component::tooltip::Tooltip;
use gpui::prelude::*;
use gpui::{
    div, px, uniform_list, AnyElement, AnyWindowHandle, Context, Entity, Focusable,
    FontWeight, Rgba, ScrollStrategy, ScrollEvent, SharedString, Subscription, Task,
    UniformListScrollHandle, Window,
};
use model::*;
use serde_json::Value;
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(1);
/// Test-only (with `CLUEHOST_PIPE` set): search the log for this, for captures.
const TEST_SEARCH_ENV: &str = "CLUEHOST_TEST_LOGS_SEARCH";
const ROW_HEIGHT: f32 = 22.;
const LEVEL_WIDTH: f32 = 64.;
/// How long "Log saved." stays up.
const EXPORTED_FOR: Duration = Duration::from_secs(4);

pub const FILTER_PLACEHOLDER: &str = "Search the log";
pub const LEVELS: &str = "Levels";
pub const FOLLOWING: &str = "Following";
pub const HINT_TITLE: &str = "Read live";
pub const HINT_BODY: &str = "New lines come in every second while this page is open.";

/// A filter's glyph and its color.
fn filter_look(f: LevelFilter) -> (Icon, Rgba) {
    match f {
        LevelFilter::All => (Icon::Description, Theme::TEXT_DIM),
        LevelFilter::Info => (Icon::Info, Theme::ACCENT),
        LevelFilter::Warnings => (Icon::Warning, Theme::WARNING),
        LevelFilter::Errors => (Icon::Warning, Theme::ERROR),
    }
}

/// A line's level color: amber warnings, coral errors, dim the rest.
pub fn level_color(level: Level) -> Rgba {
    match level {
        Level::Warning => Theme::WARNING,
        Level::Error | Level::Fatal => Theme::ERROR,
        _ => Theme::TEXT_DIM,
    }
}

/// The strip's summary from the level filters' own counts (`LogModel::counts`), so each
/// number is the one beside its filter: "1,204 lines · 3 warnings or worse · 1 error".
pub fn summary(counts: [usize; 4]) -> String {
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    let [lines, _, warnings, errors] = counts;
    format!(
        "{} \u{b7} {} \u{b7} {}",
        plural(lines, "line", "lines"),
        plural(warnings, "warning or worse", "warnings or worse"),
        plural(errors, "error", "errors")
    )
}

/// Whether the list follows the end after a wheel turn of `dy` (up is positive): up stops
/// it; down starts it again once the list is at its end (`at_end`, read the frame after).
pub fn follow_after_wheel(follow: bool, dy: f32, at_end: Option<bool>) -> bool {
    if dy > 0. {
        false
    } else if dy < 0. && at_end != Some(false) && at_end.is_some() {
        true
    } else {
        follow
    }
}

pub struct LogsView {
    client: ClientHandle,
    window: AnyWindowHandle,
    connected: bool,
    selected: bool,
    model: LogModel,
    filter: LevelFilter,
    search: Entity<InputState>,
    query: String,
    /// Indices into the model of the lines that pass the filter and the search.
    shown: Vec<usize>,
    scroll: UniformListScrollHandle,
    /// The list sticks to the newest line. Scrolling up stops it; scrolling back down to the
    /// end, a new filter or search, or Jump to latest starts it again.
    follow: bool,
    /// A wheel turn down happened: the next frame checks whether it reached the end.
    wheel_down: bool,
    poll: Option<Task<()>>,
    /// The last export: done, or the error.
    export_result: Option<Result<(), ()>>,
    export_generation: u64,
    read_errors: ErrorLog,
    test_search: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl LogsView {
    pub fn new(client: ClientHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(FILTER_PLACEHOLDER));
        let on_search =
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.query = state.read(cx).value().to_string();
                    this.refilter(true);
                }
                cx.notify();
            });
        LogsView {
            client,
            window: window.window_handle(),
            connected: false,
            selected: false,
            model: LogModel::default(),
            filter: LevelFilter::All,
            search,
            query: String::new(),
            shown: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            follow: true,
            wheel_down: false,
            poll: None,
            export_result: None,
            export_generation: 0,
            read_errors: ErrorLog::default(),
            test_search: std::env::var_os("CLUEHOST_PIPE")
                .and_then(|_| std::env::var(TEST_SEARCH_ENV).ok())
                .filter(|q| !q.is_empty()),
            _subscriptions: vec![on_search],
        }
    }

    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        self.selected = selected;
        if !selected && matches!(self.export_result, Some(Ok(()))) {
            self.export_result = None;
            self.export_generation += 1;
            cx.notify();
        }
        self.sync_poll(cx);
    }

    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        self.connected = connected;
        if !connected {
            // The poll task (and any answer on its way) is dropped below, so nothing can put
            // the old position back.
            self.model.forget_position();
        }
        self.sync_poll(cx);
        cx.notify();
    }

    /// Ctrl+F: the search.
    pub fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// F5: read now (the loop starts over).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.poll = None;
        self.sync_poll(cx);
    }

    /// Esc: clears the search.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.query.is_empty() {
            return false;
        }
        // `set_value` sends no change event: clear the filter here too.
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.query.clear();
        self.refilter(true);
        cx.notify();
        true
    }

    /// The arrows, Home and End move between the level filters.
    pub fn step(&mut self, mv: Move, cx: &mut Context<Self>) {
        let at = LevelFilter::ALL.iter().position(|f| *f == self.filter);
        if let Some(i) = step(LevelFilter::ALL.len(), at, mv) {
            self.set_filter(LevelFilter::ALL[i], cx);
        }
    }

    /// Runs the poll loop while the page is selected and the host connected; the loop
    /// itself skips reads while the window is hidden or minimized. Dropping the task stops
    /// it, and an answer on its way is dropped with it.
    fn sync_poll(&mut self, cx: &mut Context<Self>) {
        if !(self.selected && self.connected) {
            self.poll = None;
            return;
        }
        if self.poll.is_some() {
            return;
        }
        let (client, window) = (self.client.clone(), self.window);
        self.poll = Some(cx.spawn(async move |this, cx| loop {
            if crate::window_handle_shown(window, cx) {
                let Ok(args) = this.update(cx, |this, _| this.model.read_args()) else {
                    break;
                };
                let result = client.call("logs.read", args).await;
                if this
                    .update(cx, |this, cx| this.on_read(result, cx))
                    .is_err()
                {
                    break;
                }
            }
            cx.background_executor().timer(POLL).await;
        }));
    }

    fn on_read(&mut self, result: Result<Value, ErrorBody>, cx: &mut Context<Self>) {
        match result {
            Ok(v) => {
                self.read_errors.clear();
                match self.model.apply(&v) {
                    Some(true) => {
                        self.refilter(false);
                        cx.notify();
                    }
                    Some(false) => {}
                    None => {
                        if self.read_errors.should_log("unexpected response") {
                            eprintln!("logs.read: unexpected response");
                        }
                    }
                }
            }
            Err(e) => {
                let text = format!("{}: {}", e.code, e.message);
                if self.read_errors.should_log(&text) {
                    eprintln!("logs.read: {text}");
                }
            }
        }
    }

    /// The list follows the end unless the user scrolled up.
    fn at_end(&self) -> bool {
        self.follow
    }

    /// Recomputes the shown lines. `jump` goes to the end (a new filter or search);
    /// otherwise the list stays put unless it was following the end.
    fn refilter(&mut self, jump: bool) {
        if jump {
            self.follow = true;
        }
        self.shown = self.model.filtered(self.filter, &self.query);
    }

    fn set_filter(&mut self, filter: LevelFilter, cx: &mut Context<Self>) {
        if self.filter != filter {
            self.filter = filter;
            self.refilter(true);
            cx.notify();
        }
    }

    /// "Export…": the shown lines, written by the app to the path the user picks.
    fn export(&mut self, cx: &mut Context<Self>) {
        let text = self.model.export_text(&self.shown);
        let rx = cx.prompt_for_new_path(&export_dir(), Some(EXPORT_FILE_NAME));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(&path, text) })
                .await;
            this.update(cx, |this, cx| {
                if let Err(e) = &written {
                    eprintln!("log export: {e}");
                }
                let saved = written.is_ok();
                this.export_result = Some(written.map_err(|_| ()));
                if saved {
                    this.clear_export_later(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// "Log saved." goes away after 4 s; a newer export or leaving the page cancels it.
    fn clear_export_later(&mut self, cx: &mut Context<Self>) {
        self.export_generation += 1;
        let generation = self.export_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EXPORTED_FOR).await;
            this.update(cx, |this, cx| {
                if this.export_generation == generation {
                    this.export_result = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }


    // ---------- Render ----------

    fn render_list_column(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let counts = self.model.counts(&self.query);
        let rows: Vec<AnyElement> = LevelFilter::ALL
            .iter()
            .zip(counts)
            .map(|(f, n)| {
                let f = *f;
                let (glyph, ink) = filter_look(f);
                let selected = self.filter == f;
                let id = SharedString::from(format!("lvl-{}", f.label()));
                let hover = hovered(id.clone(), window, cx);
                let t = ease_to(child_id(id.clone(), "hot"), hover.on && !selected, HOVER_MS, window, cx);
                let el = div()
                    .id(id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .h(px(ROW_H))
                    .px(px(10.))
                    .rounded(Theme::CTL_RADIUS)
                    .bg(fade(Theme::HOVER, t))
                    .cursor_pointer()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon(glyph, px(18.), if selected { Theme::ACCENT } else { ink }))
                    .child(div().flex_1().min_w_0().truncate().child(f.label()))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::TEXT_DIM)
                            .child(n.to_string()),
                    )
                    .on_click(cx.listener(move |t, _, _, cx| t.set_filter(f, cx)));
                track_hover(el, &hover).into_any_element()
            })
            .collect();
        let at = LevelFilter::ALL.iter().position(|f| *f == self.filter).unwrap_or(0);
        let pill = sel_pill("lvl-pill", Some(LIST_PAD_TOP + 32. + at as f32 * ROW_H), window, cx);
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let head = filter_frame(focused)
            .id("log-filter")
            .cursor_text()
            .on_click(cx.listener(|t, _, w, cx| t.focus_filter(w, cx)))
            .child(div().flex_1().min_w_0().child(Input::new(&self.search).appearance(false)))
            .when(self.query.is_empty(), |d| d.child(kbds(keys::FILTER_KEYS)));
        let body = div().id("lvl-list").flex_1().min_h_0().overflow_y_scroll().child(
            div()
                .relative()
                .flex()
                .flex_col()
                .pt(px(LIST_PAD_TOP))
                .px(px(8.))
                .pb(px(12.))
                .children(pill)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(32.))
                        .pt(px(10.))
                        .px(px(8.))
                        .child(caps_label(LEVELS, 11., FontWeight::SEMIBOLD, Theme::TEXT_DIM)),
                )
                .children(rows),
        );
        list_column(head, body, Some(foot_hint(HINT_TITLE, HINT_BODY).into_any_element())).into_any_element()
    }

    fn render_detail(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = (f32::from(window.viewport_size().width) - LIST_W).max(320.);
        // The same counts as the filters in the column, the search included.
        let counts = self.model.counts(&self.query);
        let sub = if self.connected {
            summary(counts)
        } else {
            DISCONNECTED_HINT.to_owned()
        };
        let following = self.at_end();
        let follow: AnyElement = if following || self.shown.is_empty() {
            status_chip(ChipTone::Good, true, FOLLOWING).into_any_element()
        } else {
            btn("log-jump", JUMP_TO_LATEST, cx.listener(|t, _, _, cx| {
                t.follow = true;
                cx.notify();
            }))
            .icon(Icon::ArrowDown)
            .into_any_element()
        };
        let acts = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(follow)
            .child(
                btn("log-export", EXPORT, cx.listener(|t, _, _, cx| t.export(cx)))
                    .icon(Icon::Download)
                    .enabled(!self.shown.is_empty())
                    .tip("Save the shown lines to a file", None),
            );
        let strip = strip_hero(width, "Logs", "Host log", sub, Some(acts.into_any_element()));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(strip)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .pt(px(20.))
                    .px(px(40.))
                    .pb(px(24.))
                    .child(rise("logs-card", 0, div().flex().flex_col().flex_1().min_h_0().child(self.render_card(window, cx)))),
            )
            .into_any_element()
    }

    fn render_card(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let frame = card().relative().flex_1().min_h_0().py(px(8.));
        if self.shown.is_empty() {
            let (glyph, text) = if self.model.is_empty() {
                (Icon::Description, EMPTY_LOG)
            } else {
                (Icon::Search, NO_MATCHES)
            };
            return frame
                .items_center()
                .justify_center()
                .child(centered_state(StateLead::Glyph(glyph, Theme::TEXT_DIM), text, None, None))
                .into_any_element();
        }
        let list = uniform_list(
            "log-lines",
            self.shown.len(),
            cx.processor(|this, range: Range<usize>, window, cx| {
                range.map(|i| this.render_line(i, window, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
        // Scrolling up leaves the end; down may come back to it.
        .on_scroll(cx.listener(|t, e: &ScrollEvent, _, cx| {
            let dy = f32::from(e.delta.pixel_delta(px(ROW_HEIGHT)).y);
            t.follow = follow_after_wheel(t.follow, dy, None);
            t.wheel_down |= dy < 0.;
            cx.notify();
        }));
        frame
            .font_family(Theme::FONT_MONO)
            .text_size(px(12.5))
            .child(list)
            .into_any_element()
    }

    fn render_line(&self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.shown.get(i).and_then(|&ix| self.model.line(ix)) else {
            return div().h(px(ROW_HEIGHT)).into_any_element();
        };
        let full = line.text.clone();
        let id = gpui::ElementId::from(("log-line", i));
        let hover = hovered(id.clone(), window, cx);
        let hot = ease_to(child_id(id.clone(), "hot"), hover.on, HOVER_MS, window, cx);
        let color = level_color(line.level);
        let row = div()
            .id(id)
            .flex()
            .w_full()
            .items_center()
            .gap(px(10.))
            .h(px(ROW_HEIGHT))
            .px(px(16.))
            .whitespace_nowrap()
            .bg(fade(Theme::HOVER, hot))
            // A long line is cut with "…": hovering any row shows it whole.
            .tooltip(move |window, cx| Tooltip::new(SharedString::from(full.clone())).build(window, cx))
            .child(
                div()
                    .flex_none()
                    .w(px(LEVEL_WIDTH))
                    .text_color(color)
                    .when(line.level.is_problem(), |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(line.level.label()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(Theme::TEXT)
                    .child(highlighted(&line.text, &self.query)),
            );
        track_hover(row, &hover).into_any_element()
    }
}

impl Render for LogsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(q) = self.test_search.take() {
            self.search.update(cx, |s, cx| s.set_value(q.clone(), window, cx));
            self.query = q;
            self.refilter(true);
        }
        if std::mem::take(&mut self.wheel_down) {
            self.follow = follow_after_wheel(self.follow, -1., self.scroll.is_scrolled_to_end());
        }
        if self.follow && !self.shown.is_empty() {
            // Every frame: a no-op while the last line is in view, a jump when lines arrive.
            self.scroll.scroll_to_item(self.shown.len() - 1, ScrollStrategy::Bottom);
        }
        let list = self.render_list_column(window, cx);
        let detail = self.render_detail(window, cx);
        let saved = match self.export_result {
            Some(Ok(())) => Some(toast(EXPORTED, true).bottom(px(12.))),
            Some(Err(())) => Some(toast(EXPORT_FAILED, false).bottom(px(12.))),
            None => None,
        };
        div()
            .id("logs")
            .relative()
            .flex()
            .size_full()
            .child(list)
            .child(detail)
            .children(saved)
    }
}

/// Where the save dialog opens: Documents, else the user folder.
fn export_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    match home {
        Some(home) if home.join("Documents").is_dir() => home.join("Documents"),
        Some(home) => home,
        None => PathBuf::from("."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_counts_in_words() {
        assert_eq!(summary([1, 1, 1, 1]), "1 line \u{b7} 1 warning or worse \u{b7} 1 error");
        assert_eq!(summary([12, 9, 3, 2]), "12 lines \u{b7} 3 warnings or worse \u{b7} 2 errors");
    }


    #[test]
    fn the_wheel_starts_and_stops_following() {
        assert!(!follow_after_wheel(true, 30., Some(false)), "up leaves the end");
        assert!(follow_after_wheel(true, 0., Some(false)), "no turn, no change");
        assert!(!follow_after_wheel(false, -30., None), "down, end not known yet");
        assert!(!follow_after_wheel(false, -30., Some(false)), "down, not at the end");
        assert!(follow_after_wheel(false, -30., Some(true)), "down to the end follows again");
    }

    #[test]
    fn every_summary_number_is_a_filter_count() {
        let mut m = LogModel::default();
        for level in [Level::Info, Level::Warning, Level::Warning, Level::Error] {
            m.push(LogLine::new(level, "x"));
        }
        let c = m.counts("");
        assert_eq!(c[2], 3, "the Warnings filter counts warnings and errors");
        assert_eq!(
            summary(c),
            format!("{} lines \u{b7} {} warnings or worse \u{b7} {} error", c[0], c[2], c[3])
        );
    }

    #[test]
    fn problems_take_their_tone() {
        assert_eq!(level_color(Level::Warning), Theme::WARNING);
        assert_eq!(level_color(Level::Fatal), Theme::ERROR);
        assert_eq!(level_color(Level::Debug), Theme::TEXT_DIM);
    }
}
