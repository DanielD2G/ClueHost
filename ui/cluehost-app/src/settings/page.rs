//! The Settings page: the list column (the "Search all settings" filter, the five categories
//! with their counts, the selected category's "On this page" groups, and a hint at the foot)
//! and the detail (the selected [`SettingsView`], or the search results of every category).
//! It fetches `settings.schema` once per connection and hands it to the views.

use super::{empty_search_state, SchemaLoad, SettingsView};
use crate::keys;
use crate::library::{
    btn, caps_label, empty_state, filter_frame, kbds, list_column, sel_pill, strip_hero, BtnKind,
    LIST_PAD_TOP, LIST_W, ROW_H,
};
use crate::motion::{self, child_id, ease_to, fade, hovered, mix, rise, track_hover};
use crate::selection::{step, Move};
use crate::theme::Theme;
use crate::widgets::{icon, Icon};
use cluehost_client::ClientHandle;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, App, Context, Entity, EventEmitter, Focusable, FontWeight, SharedString,
    Subscription, Window,
};
use serde_json::Value;

pub const FILTER_PLACEHOLDER: &str = "Search all settings";
pub const ON_THIS_PAGE: &str = "On this page";
pub const NO_MATCHES_TITLE: &str = "No settings match";
pub const NO_MATCHES_HINT: &str = "Try a shorter word, like \u{201c}hdr\u{201d} or \u{201c}bitrate\u{201d}.";
pub const CLEAR: &str = "Clear";
pub const HINT_TITLE: &str = "Changes apply to the next stream";
pub const HINT_BODY: &str = "Save them from the bar below. A running stream keeps its current values.";

/// Test-only (with `CLUEHOST_PIPE` set): open the settings search with this query.
const TEST_QUERY_ENV: &str = "CLUEHOST_TEST_SETTINGS_QUERY";

/// The categories, top to bottom: schema section id, name and glyph.
pub const CATS: [(&str, &str, Icon); 5] = [
    ("video", "Video", Icon::Videocam),
    ("display", "Display", Icon::Monitor),
    ("input", "Input", Icon::Esports),
    ("audio", "Audio", Icon::Volume),
    ("advanced", "Advanced", Icon::Tune),
];

/// The category a `CLUEHOST_TEST_SECTION` id (or a link) names, if any.
pub fn cat_index(id: &str) -> Option<usize> {
    CATS.iter().position(|(c, _, _)| *c == id)
}

/// "N settings in M categories".
pub fn results_line(total: usize, categories: usize) -> String {
    format!(
        "{total} setting{} in {categories} categor{}",
        if total == 1 { "" } else { "s" },
        if categories == 1 { "y" } else { "ies" }
    )
}

/// The search query changed here (the list's filter); the nav search follows it.
#[derive(Debug, Clone)]
pub enum SettingsEvent {
    Query(String),
}

pub struct SettingsPage {
    client: ClientHandle,
    connected: bool,
    selected: bool,
    cat: usize,
    views: Vec<Entity<SettingsView>>,
    filter: Entity<InputState>,
    /// Drops a `settings.schema` answer from an earlier connection.
    schema_generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

impl SettingsPage {
    pub fn new(
        client: ClientHandle,
        category: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let views: Vec<Entity<SettingsView>> = CATS
            .iter()
            .map(|(id, title, _)| cx.new(|cx| SettingsView::new(client.clone(), *id, *title, cx)))
            .collect();
        let test_query = std::env::var_os("CLUEHOST_PIPE")
            .and_then(|_| std::env::var(TEST_QUERY_ENV).ok())
            .filter(|v| !v.is_empty());
        let filter = cx.new(|cx| {
            let s = InputState::new(window, cx).placeholder(FILTER_PLACEHOLDER);
            match &test_query {
                Some(q) => s.default_value(q.clone()),
                None => s,
            }
        });
        let mut subs = vec![cx.subscribe_in(
            &filter,
            window,
            |page, state, event: &InputEvent, _, cx| match event {
                InputEvent::Change => {
                    let q = state.read(cx).value().to_string();
                    page.apply_query(&q, cx);
                    cx.emit(SettingsEvent::Query(q));
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                _ => {}
            },
        )];
        // The counts and "On this page" follow the views.
        subs.extend(views.iter().map(|v| cx.observe(v, |_, _, cx| cx.notify())));
        let mut page = SettingsPage {
            client,
            connected: false,
            selected: false,
            cat: category.as_deref().and_then(cat_index).unwrap_or(0),
            views,
            filter,
            schema_generation: 0,
            _subscriptions: subs,
        };
        if let Some(q) = test_query {
            page.apply_query(&q, cx);
        }
        page
    }

    fn apply_query(&mut self, q: &str, cx: &mut Context<Self>) {
        for v in &self.views {
            let q = q.to_string();
            v.update(cx, |v, cx| v.set_query(q, cx));
        }
        cx.notify();
    }

    /// The search, as typed.
    pub fn query_text(&self, cx: &App) -> String {
        self.filter.read(cx).value().to_string()
    }

    /// Sets the search from the nav row (or clears it).
    pub fn set_query_text(&mut self, q: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.query_text(cx) != q {
            let value = q.clone();
            self.filter.update(cx, |s, cx| s.set_value(value, window, cx));
        }
        self.apply_query(&q, cx);
    }

    fn searching(&self, cx: &App) -> bool {
        !self.query_text(cx).trim().is_empty()
    }

    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        if self.connected == connected {
            return;
        }
        self.connected = connected;
        for v in &self.views {
            v.update(cx, |v, cx| v.set_connected(connected, cx));
        }
        if connected {
            self.load_schema(cx);
        } else {
            self.schema_generation += 1;
        }
        cx.notify();
    }

    /// `settings.schema`, once per connection, handed to every category.
    fn load_schema(&mut self, cx: &mut Context<Self>) {
        self.schema_generation += 1;
        let generation = self.schema_generation;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("settings.schema", serde_json::json!({})).await;
            this.update(cx, |page, cx| {
                if page.schema_generation != generation {
                    return;
                }
                let load = SchemaLoad::from_result(result);
                for v in &page.views {
                    v.update(cx, |v, cx| v.set_schema(load.clone(), cx));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// F5: the schema and the values again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.connected {
            self.load_schema(cx);
        }
    }

    /// Settings is shown (or hidden). Only the selected category counts as shown.
    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        self.selected = selected;
        self.sync_selected(cx);
    }

    fn sync_selected(&mut self, cx: &mut Context<Self>) {
        for (i, v) in self.views.iter().enumerate() {
            let on = self.selected && i == self.cat;
            v.update(cx, |v, cx| v.set_selected(on, cx));
        }
    }

    pub fn on_host_event(&mut self, name: &str, data: &Value, cx: &mut Context<Self>) {
        for v in &self.views {
            v.update(cx, |v, cx| v.on_host_event(name, data, cx));
        }
    }

    pub fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn select_cat(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching(cx) {
            // A category picked from the results opens it whole.
            self.set_query_text(String::new(), window, cx);
            cx.emit(SettingsEvent::Query(String::new()));
        }
        if self.cat != index {
            self.views[self.cat].update(cx, |v, cx| {
                v.close_select(cx);
            });
            self.cat = index;
            self.sync_selected(cx);
        }
        cx.notify();
    }

    /// The arrows, Home and End move between the categories.
    pub fn step(&mut self, mv: Move, cx: &mut Context<Self>) {
        if self.searching(cx) {
            return;
        }
        if let Some(i) = step(CATS.len(), Some(self.cat), mv) {
            if i != self.cat {
                self.views[self.cat].update(cx, |v, cx| {
                    v.close_select(cx);
                });
                self.cat = i;
                self.sync_selected(cx);
                cx.notify();
            }
        }
    }

    /// Esc: closes an open select.
    pub fn escape(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.views
            .iter()
            .any(|v| v.update(cx, |v, cx| v.close_select(cx)))
    }

    fn render_cats(&self, searching: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = CATS
            .iter()
            .enumerate()
            .map(|(i, (id, title, glyph))| {
                let view = self.views[i].read(cx);
                let n = if searching {
                    view.search_hits(cx)
                } else {
                    view.setting_count()
                };
                let sel = !searching && i == self.cat;
                cat_row(id, title, *glyph, n, sel, searching, window, cx)
                    .on_click(cx.listener(move |page, _, w, cx| page.select_cat(i, w, cx)))
                    .into_any_element()
            })
            .collect();
        let pill = sel_pill(
            "cat-pill",
            (!searching).then(|| LIST_PAD_TOP + self.cat as f32 * ROW_H),
            window,
            cx,
        );
        div()
            .relative()
            .flex()
            .flex_col()
            .pt(px(LIST_PAD_TOP))
            .px(px(8.))
            .children(pill)
            .children(rows)
            .into_any_element()
    }

    fn render_toc(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let view = self.views[self.cat].read(cx);
        let toc = view.toc();
        if toc.is_empty() {
            return div().into_any_element();
        }
        let on = view.toc_on().min(toc.len() - 1);
        let links: Vec<AnyElement> = toc
            .into_iter()
            .enumerate()
            .map(|(i, (label, n))| {
                let id = SharedString::from(format!("toc-{}-{i}", CATS[self.cat].0));
                let hover = hovered(id.clone(), window, cx);
                let t = ease_to(child_id(id.clone(), "hot"), hover.on, motion::HOVER_MS, window, cx);
                let lit = ease_to(child_id(id.clone(), "on"), i == on, motion::HOVER_MS, window, cx);
                let ink = mix(Theme::TEXT_DIM, Theme::TEXT, t.max(lit));
                let el = div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(30.))
                    .ml(px(10.))
                    .pl(px(12.))
                    .pr(px(10.))
                    .border_l_2()
                    .border_color(mix(Theme::LINE, Theme::ACCENT, lit))
                    .rounded_r(px(6.))
                    .bg(fade(Theme::HOVER, t))
                    .text_size(px(12.5))
                    .text_color(ink)
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(div().flex_none().text_size(px(11.)).child(n.to_string()))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        let v = page.views[page.cat].clone();
                        v.update(cx, |v, cx| v.scroll_to_group(i, cx));
                    }));
                track_hover(el, &hover).into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .pt(px(8.))
            .px(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .pt(px(10.))
                    .pl(px(18.))
                    .child(caps_label(ON_THIS_PAGE, 11., FontWeight::SEMIBOLD, Theme::TEXT_DIM)),
            )
            .children(links)
            .into_any_element()
    }

    fn render_list(&self, searching: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.filter.read(cx).focus_handle(cx).is_focused(window);
        let head = filter_frame(focused)
            .id("set-filter")
            .cursor_text()
            .on_click(cx.listener(|p, _, w, cx| p.focus_filter(w, cx)))
            .child(div().flex_1().min_w_0().child(Input::new(&self.filter).appearance(false)))
            .when(self.query_text(cx).is_empty(), |d| d.child(kbds(keys::FILTER_KEYS)));
        let cats = self.render_cats(searching, window, cx);
        let toc = (!searching).then(|| self.render_toc(window, cx));
        let body = div()
            .id("set-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(12.))
            .child(cats)
            .children(toc);
        list_column(head, body, Some(foot_hint().into_any_element())).into_any_element()
    }

    fn render_results(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = (f32::from(window.viewport_size().width) - LIST_W).max(320.);
        let q = self.query_text(cx).trim().to_string();
        let hits: Vec<usize> = self.views.iter().map(|v| v.read(cx).search_hits(cx)).collect();
        let total: usize = hits.iter().sum();
        let categories = hits.iter().filter(|n| **n > 0).count();
        let clear = btn(
            "set-clear",
            CLEAR,
            cx.listener(|p, _, w, cx| {
                p.set_query_text(String::new(), w, cx);
                cx.emit(SettingsEvent::Query(String::new()));
            }),
        )
        .kind(BtnKind::Ghost)
        .key(keys::ESC_KEYS);
        let strip = strip_hero(
            width,
            "Search",
            format!("Results for \u{201c}{q}\u{201d}"),
            results_line(total, categories),
            Some(clear.into_any_element()),
        );
        let mut blocks: Vec<AnyElement> = Vec::new();
        if total == 0 {
            let blockers: Vec<_> = self.views.iter().map(|v| v.read(cx).blocker()).collect();
            blocks.push(match empty_search_state(&blockers) {
                Some(b) => b.render().min_h(px(240.)).into_any_element(),
                None => empty_state(NO_MATCHES_TITLE, NO_MATCHES_HINT).into_any_element(),
            });
        }
        for (i, v) in self.views.iter().enumerate() {
            let shows = hits[i] > 0 || v.read(cx).has_bar();
            if shows {
                blocks.push(v.clone().into_any_element());
            }
        }
        div()
            .id("set-results")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .child(strip)
            .child(
                rise(
                    "set-results-rise",
                    0,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(22.))
                        .pt(px(20.))
                        .px(px(40.))
                        .pb(px(40.))
                        .children(blocks),
                ),
            )
            .into_any_element()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = self.searching(cx);
        let list = self.render_list(searching, window, cx);
        let detail = if searching {
            self.render_results(window, cx)
        } else {
            self.views[self.cat].clone().into_any_element()
        };
        div()
            .id("settings-page")
            .flex()
            .size_full()
            .child(list)
            .child(div().flex_1().min_w_0().h_full().child(detail))
    }
}

/// A category row (`.cat`): 40 px, the glyph (blue while selected), the name, the count on
/// the right; in search results the count is a blue badge, and a category without hits fades.
#[allow(clippy::too_many_arguments)]
fn cat_row(
    id: &str,
    title: &str,
    glyph: Icon,
    count: usize,
    selected: bool,
    searching: bool,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Stateful<gpui::Div> {
    let id = SharedString::from(format!("cat-{id}"));
    let hover = hovered(id.clone(), window, cx);
    let t = ease_to(child_id(id.clone(), "hot"), hover.on && !selected, motion::HOVER_MS, window, cx);
    let hit = searching && count > 0;
    let el = div()
        .id(id)
        .relative()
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
        .when(searching && count == 0, |d| d.opacity(0.45))
        .child(icon(glyph, px(18.), if selected { Theme::ACCENT } else { Theme::TEXT_DIM }))
        .child(div().flex_1().min_w_0().truncate().child(title.to_owned()))
        .child(
            div()
                .flex_none()
                .text_size(px(11.5))
                .line_height(px(18.))
                .font_weight(if hit { FontWeight::BOLD } else { FontWeight::MEDIUM })
                .text_color(if hit { Theme::ON_ACCENT } else { Theme::TEXT_DIM })
                .when(hit, |d| d.px(px(6.)).rounded(px(9.)).bg(Theme::ACCENT))
                .child(count.to_string()),
        );
    track_hover(el, &hover)
}

/// The list's foot (`.foothint`): an info glyph, what applies when, in a line-bordered box.
fn foot_hint() -> gpui::Div {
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
                        .child(HINT_TITLE),
                )
                .child(HINT_BODY),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_follow_the_schema_sections() {
        assert_eq!(
            CATS.map(|(id, _, _)| id),
            ["video", "display", "input", "audio", "advanced"]
        );
        assert_eq!(cat_index("display"), Some(1));
        assert_eq!(cat_index("logs"), None);
    }

    #[test]
    fn results_line_counts_settings_and_categories() {
        assert_eq!(results_line(1, 1), "1 setting in 1 category");
        assert_eq!(results_line(5, 2), "5 settings in 2 categories");
        assert_eq!(results_line(0, 0), "0 settings in 0 categories");
    }

    #[test]
    fn the_hint_is_honest_about_saving() {
        assert!(HINT_BODY.contains("Save"));
        assert!(!HINT_BODY.contains("as you go"));
    }
}
