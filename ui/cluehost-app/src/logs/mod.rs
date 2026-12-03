//! Logs page: the host log, read with `logs.read` every second while the page is shown,
//! the window is on screen and the host is connected. Level chips, a search field, a
//! virtualized list that follows the end, and "Export…" to a file the app writes.

pub mod model;

use crate::theme::Theme;
use crate::widgets::{alert, button, icon, Icon, Kind, Size};
use cluehost_client::ClientHandle;
use cluehost_proto::ErrorBody;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::component::tooltip::Tooltip;
use gpui::prelude::*;
use gpui::{
    div, px, uniform_list, AnyElement, AnyWindowHandle, Context, Entity, Focusable, SharedString,
    Subscription, Task, UniformListScrollHandle, Window,
};
use model::*;
use serde_json::Value;
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(1);
const FONT_MONO: &str = "Cascadia Mono";
const ROW_HEIGHT: f32 = 22.;
const LEVEL_WIDTH: f32 = 64.;
const SEARCH_WIDTH: f32 = 260.;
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
    query: String,
    /// Indices into the model of the lines that pass the filter and the search.
    shown: Vec<usize>,
    scroll: UniformListScrollHandle,
    poll: Option<Task<()>>,
    /// The last export: done, or the error.
    export_result: Option<Result<(), ()>>,
    export_generation: u64,
    read_errors: ErrorLog,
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
            query: String::new(),
            shown: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            poll: None,
            export_result: None,
            export_generation: 0,
            read_errors: ErrorLog::default(),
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

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .min_h(px(40.))
            .mb(px(16.))
            .child(
                div()
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(24.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(TITLE),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .when_some(self.export_result, |d, result| {
                        d.child(match result {
                            Ok(()) => div()
                                .text_size(px(15.))
                                .text_color(Theme::TEXT_DIM)
                                .child(EXPORTED),
                            Err(()) => div().text_size(px(15.)).child(alert(EXPORT_FAILED)),
                        })
                    })
                    .child(button(
                        "export-log",
                        EXPORT,
                        Kind::Secondary,
                        Size::Small,
                        !self.shown.is_empty(),
                        cx.listener(|this, _, _, cx| this.export(cx)),
                    )),
            )
    }

    fn render_toolbar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .mb(px(12.))
            .children(LevelFilter::ALL.map(|f| self.render_chip(f, cx)))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(px(SEARCH_WIDTH))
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
                    .child(Input::new(&self.search).appearance(false)),
            )
    }

    fn render_chip(&self, filter: LevelFilter, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.filter == filter;
        div()
            .id(SharedString::from(format!("filter-{}", filter.label())))
            .flex()
            .flex_none()
            .items_center()
            .h(px(32.))
            .px(px(14.))
            .rounded(Theme::CHIP_RADIUS)
            .text_size(px(14.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .cursor_pointer()
            .map(|d| {
                if selected {
                    d.bg(Theme::CHIP).text_color(Theme::TEXT)
                } else {
                    d.bg(Theme::ROW)
                        .text_color(Theme::TEXT_DIM)
                        .hover(|d| d.bg(Theme::ROW_HOVER))
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| this.set_filter(filter, cx)))
            .child(filter.label())
    }

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let frame = div()
            .relative()
            .flex_1()
            .min_h_0()
            .py(px(8.))
            .rounded(Theme::CARD_RADIUS)
            .bg(Theme::ROW_DIM)
            .overflow_hidden()
            .font_family(FONT_MONO)
            .text_size(px(13.));
        if self.shown.is_empty() {
            let text = if self.model.is_empty() {
                EMPTY_LOG
            } else {
                NO_MATCHES
            };
            return frame
                .flex()
                .items_center()
                .justify_center()
                .font_family(Theme::FONT_TEXT)
                .text_size(px(15.))
                .text_color(Theme::TEXT_DIM)
                .child(text)
                .into_any_element();
        }
        let list = uniform_list(
            "log-lines",
            self.shown.len(),
            cx.processor(|this, range: Range<usize>, _, _| {
                range.map(|i| this.render_line(i)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
        // The "Jump to latest" chip depends on where the list is.
        .on_scroll(cx.listener(|_, _, _, cx| cx.notify()));
        frame
            .child(list)
            .when(!self.at_end(), |d| d.child(self.render_jump(cx)))
            .into_any_element()
    }

    fn render_line(&self, i: usize) -> AnyElement {
        let Some(line) = self.shown.get(i).and_then(|&ix| self.model.line(ix)) else {
            return div().h(px(ROW_HEIGHT)).into_any_element();
        };
        let lead = if line.level.is_problem() {
            icon(Icon::Warning, px(14.), Theme::TEXT_DIM).into_any_element()
        } else {
            div().flex_none().w(px(14.)).into_any_element()
        };
        let full = line.text.clone();
        div()
            .id(("log-line", i))
            .flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .h(px(ROW_HEIGHT))
            .px(px(14.))
            .whitespace_nowrap()
            // A long line is cut with "…": hovering any row shows it whole.
            .tooltip(move |window, cx| {
                Tooltip::new(SharedString::from(full.clone())).build(window, cx)
            })
            .child(lead)
            .child(
                div()
                    .flex_none()
                    .w(px(LEVEL_WIDTH))
                    .text_color(Theme::TEXT_FAINT)
                    .child(line.level.label()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(Theme::TEXT)
                    .child(line.text.clone()),
            )
            .into_any_element()
    }

    fn render_jump(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Opaque under the translucent chip, so the lines don't show through.
        div()
            .id("jump-latest")
            .absolute()
            .bottom(px(14.))
            .right(px(18.))
            .rounded(Theme::CHIP_RADIUS)
            .bg(Theme::SURFACE)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.scroll.scroll_to_bottom();
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .px(px(14.))
                    .rounded(Theme::CHIP_RADIUS)
                    .bg(Theme::CHIP)
                    .hover(|d| d.bg(Theme::CHIP_HOVER))
                    .font_family(Theme::FONT_TEXT)
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(Theme::TEXT)
                    .child(JUMP_TO_LATEST),
            )
    }
}

impl Render for LogsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("logs")
            .flex()
            .flex_col()
            .size_full()
            .child(self.render_header(cx))
            .child(self.render_toolbar(window, cx))
            .when(!self.connected, |d| {
                d.child(
                    div()
                        .flex_none()
                        .mb(px(8.))
                        .text_size(px(14.))
                        .text_color(Theme::TEXT_DIM)
                        .child(DISCONNECTED_HINT),
                )
            })
            .child(self.render_list(cx))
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
