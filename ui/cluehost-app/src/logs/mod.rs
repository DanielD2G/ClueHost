//! Logs page: the host log, read with `logs.read` every second while the page is shown,
//! the window is on screen and the host is connected. Level pills, a search button, a
//! virtualized list that follows the end, and "Export…" to a file the app writes.

pub mod model;

use crate::motion::{child_id, ease_to, fade, hovered, mix, rise, track_hover, HOVER_MS};
use crate::theme::Theme;
use crate::widgets::{
    alert, centered_state, field_frame, group, header_actions, icon, icon_button, page_header,
    page_title, pill_tabs, soft_shadow, tab, Icon, StateLead,
};
use cluehost_client::ClientHandle;
use cluehost_proto::ErrorBody;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::component::tooltip::Tooltip;
use gpui::prelude::*;
use gpui::{
    div, px, uniform_list, AnyElement, AnyWindowHandle, Context, Entity, Focusable, KeyDownEvent,
    SharedString, Subscription, Task, UniformListScrollHandle, Window,
};
use model::*;
use serde_json::Value;
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(1);
/// Test-only (with `CLUEHOST_PIPE` set): open the search with this query, for captures.
const TEST_SEARCH_ENV: &str = "CLUEHOST_TEST_LOGS_SEARCH";
const FONT_MONO: &str = "Cascadia Mono";
const ROW_HEIGHT: f32 = 22.;
const LEVEL_WIDTH: f32 = 64.;
/// The floating "Jump to latest" pill, centered over the end of the list.
const JUMP_WIDTH: f32 = 180.;
/// How long "Log saved." stays up.
const EXPORTED_FOR: Duration = Duration::from_secs(4);

pub struct LogsView {
    client: ClientHandle,
    window: AnyWindowHandle,
    connected: bool,
    selected: bool,
    model: LogModel,
    filter: LevelFilter,
    search: Entity<InputState>,
    /// The search field is up (the header button toggles it).
    search_open: bool,
    query: String,
    /// Indices into the model of the lines that pass the filter and the search.
    shown: Vec<usize>,
    scroll: UniformListScrollHandle,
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
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH_PLACEHOLDER));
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
            search_open: false,
            query: String::new(),
            shown: Vec::new(),
            scroll: UniformListScrollHandle::new(),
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

    pub fn focus_filter(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    pub fn refresh(&mut self, _cx: &mut Context<Self>) {}
    pub fn escape(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        false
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
        self.scroll.0.borrow().deferred_scroll_to_item.is_some()
            || self.scroll.is_scrolled_to_end().unwrap_or(true)
    }

    /// Recomputes the shown lines. `jump` goes to the end (a new filter or search);
    /// otherwise the list stays put unless it was following the end.
    fn refilter(&mut self, jump: bool) {
        let follow = jump || self.at_end();
        self.shown = self.model.filtered(self.filter, &self.query);
        if follow && !self.shown.is_empty() {
            self.scroll.scroll_to_bottom();
        }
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

    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = true;
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// Closing the search clears it, so every line shows again.
    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        // `set_value` sends no change event: clear the filter here too, or the list (and
        // Export) would stay filtered with no field showing it.
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.query.clear();
        self.refilter(true);
        cx.notify();
    }

    /// DroidDeck's page header: the title, the level pills, then on the right the search
    /// (a field while open) and the square Export button.
    fn render_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let tabs: Vec<_> = LevelFilter::ALL
            .map(|f| {
                tab(
                    SharedString::from(format!("filter-{}", f.label())),
                    f.label(),
                    self.filter == f,
                    cx.listener(move |this, _, _, cx| this.set_filter(f, cx)),
                )
            })
            .into_iter()
            .collect();
        page_header()
            .id("logs-header")
            .flex_none()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && this.search_open {
                    this.close_search(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(page_title(TITLE).mr(px(10.)))
            // While searching, the field takes the pills' place, as on Settings.
            .child(if self.search_open {
                field_frame(focused, 14.)
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .child(icon(Icon::Search, px(20.), Theme::TEXT_DIM))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.search).appearance(false)),
                    )
                    .into_any_element()
            } else {
                pill_tabs("log-filters", tabs, window, cx).into_any_element()
            })
            .child(
                header_actions()
                    .when_some(self.export_result, |d, result| {
                        d.child(match result {
                            Ok(()) => div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(14.))
                                .text_color(Theme::TEXT_DIM)
                                .child(icon(Icon::Check, px(18.), Theme::GOOD))
                                .child(EXPORTED),
                            Err(()) => div().text_size(px(14.)).child(alert(EXPORT_FAILED)),
                        })
                    })
                    .child(
                        icon_button(
                            "logs-search",
                            if self.search_open {
                                Icon::Close
                            } else {
                                Icon::Search
                            },
                            self.search_open,
                            true,
                            cx.listener(|this, _, window, cx| {
                                if this.search_open {
                                    this.close_search(window, cx)
                                } else {
                                    this.open_search(window, cx)
                                }
                            }),
                        )
                        .large()
                        .tooltip(SEARCH_PLACEHOLDER),
                    )
                    .child(
                        icon_button(
                            "export-log",
                            Icon::Download,
                            false,
                            !self.shown.is_empty(),
                            cx.listener(|this, _, _, cx| this.export(cx)),
                        )
                        .large()
                        .tooltip(EXPORT),
                    ),
            )
    }

    fn render_list(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let frame = group()
            .relative()
            .flex_1()
            .min_h_0()
            .py(px(8.))
            .font_family(FONT_MONO)
            .text_size(px(12.5));
        if self.shown.is_empty() {
            let (glyph, text) = if self.model.is_empty() {
                (Icon::Description, EMPTY_LOG)
            } else {
                (Icon::Search, NO_MATCHES)
            };
            return frame
                .items_center()
                .justify_center()
                .font_family(Theme::FONT_TEXT)
                .child(centered_state(
                    StateLead::Glyph(glyph, Theme::TEXT_DIM),
                    text,
                    None,
                    None,
                ))
                .into_any_element();
        }
        let list = uniform_list(
            "log-lines",
            self.shown.len(),
            cx.processor(|this, range: Range<usize>, window, cx| {
                range
                    .map(|i| this.render_line(i, window, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
        // The "Jump to latest" chip depends on where the list is.
        .on_scroll(cx.listener(|_, _, _, cx| cx.notify()));
        frame
            .child(list)
            .when(!self.at_end(), |d| d.child(self.render_jump(window, cx)))
            .into_any_element()
    }

    fn render_line(&self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.shown.get(i).and_then(|&ix| self.model.line(ix)) else {
            return div().h(px(ROW_HEIGHT)).into_any_element();
        };
        let lead = if line.level.is_problem() {
            icon(Icon::Warning, px(14.), Theme::WARNING).into_any_element()
        } else {
            div().flex_none().w(px(14.)).into_any_element()
        };
        let full = line.text.clone();
        let id = gpui::ElementId::from(("log-line", i));
        let hover = hovered(id.clone(), window, cx);
        let hot = ease_to(child_id(id.clone(), "hot"), hover.on, HOVER_MS, window, cx);
        let row = div()
            .id(id)
            .flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .h(px(ROW_HEIGHT))
            .px(px(14.))
            .whitespace_nowrap()
            .bg(fade(Theme::HOVER, hot))
            // A long line is cut with "…": hovering any row shows it whole.
            .tooltip(move |window, cx| {
                Tooltip::new(SharedString::from(full.clone())).build(window, cx)
            })
            .child(lead)
            .child(
                div()
                    .flex_none()
                    .w(px(LEVEL_WIDTH))
                    .text_color(if line.level.is_problem() {
                        Theme::WARNING
                    } else {
                        Theme::TEXT_DIM
                    })
                    .child(line.level.label()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(Theme::TEXT)
                    .child(line.text.clone()),
            );
        track_hover(row, &hover).into_any_element()
    }

    fn render_jump(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = hovered("jump-latest", window, cx);
        let hot = ease_to(
            child_id("jump-latest", "hot"),
            hover.on,
            HOVER_MS,
            window,
            cx,
        );
        let chip = div()
            .id("jump-latest")
            .absolute()
            .bottom(px(18.))
            .left_0()
            .right_0()
            .mx_auto()
            .w(px(JUMP_WIDTH))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .h(px(40.))
            .rounded_full()
            .bg(mix(Theme::ACCENT, Theme::ACCENT_2, hot))
            .shadow(vec![soft_shadow()])
            .font_family(Theme::FONT_TEXT)
            .text_size(px(14.))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(Theme::ON_ACCENT)
            .cursor_pointer()
            .child(icon(Icon::ArrowDown, px(18.), Theme::ON_ACCENT))
            .on_click(cx.listener(|this, _, _, cx| {
                this.scroll.scroll_to_bottom();
                cx.notify();
            }))
            .child(JUMP_TO_LATEST);
        track_hover(chip, &hover)
    }
}

impl Render for LogsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(q) = self.test_search.take() {
            self.open_search(window, cx);
            self.search
                .update(cx, |s, cx| s.set_value(q.clone(), window, cx));
            self.query = q;
            self.refilter(true);
        }
        div()
            .id("logs")
            .flex()
            .flex_col()
            .size_full()
            .child(rise("logs-header", 0, self.render_header(window, cx)))
            .when(!self.connected, |d| {
                d.child(
                    div()
                        .flex_none()
                        .mb(px(8.))
                        .text_size(px(13.))
                        .text_color(Theme::TEXT_DIM)
                        .child(DISCONNECTED_HINT),
                )
            })
            .child(rise(
                "logs-list",
                2,
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_list(window, cx)),
            ))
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
