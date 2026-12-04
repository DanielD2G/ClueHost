//! Apps page: the apps the host offers to Clue, as a grid of tiles with the cover on top,
//! the name and command under it, and a "⋯" menu (Edit, Move up, Move down, Delete) on hover.
//! "Add app" and Edit open the editor in place of the grid; Delete asks in a coral popover.
//! `apps.changed` reloads the list.

pub mod model;

use crate::form::text_input;
use crate::motion::{
    child_id, ease_to, fade, hovered, menu_presence, mix, rise, track_hover, MenuMotion, HOVER_MS,
};
use crate::theme::Theme;
use crate::widgets::{
    alert, button, centered_state, confirm_popover, field_frame, group_rows, header_actions, icon,
    icon_button, menu_item, menu_panel, page_header, page_title, row, shadow, Icon, Kind, Size,
    StateLead,
};
use cluehost_client::{ClientHandle, SLOW_CALL_TIMEOUT};
use cluehost_proto::ErrorBody;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::*;
use gpui::{
    anchored, deferred, div, img, px, Anchor, AnyElement, App, Context, Entity, Focusable, Image,
    ImageFormat, KeyDownEvent, ObjectFit, PathPromptOptions, SharedString, StyledImage,
    Subscription, Window,
};
use model::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const THUMB: f32 = 48.;
const LABEL_WIDTH: f32 = 132.;
/// The grid's tiles: at least this wide, this far apart, the cover art this tall.
const TILE_MIN: f32 = 200.;
const TILE_GAP: f32 = 16.;
const ART_HEIGHT: f32 = 116.;
/// What the window spends beside the grid: the rail and the page's side padding.
const CHROME_WIDTH: f32 = 64. + 2. * 40.;

/// Test-only (with `CLUEHOST_PIPE` set): light this tile (a uuid, or `first`) as if the
/// pointer were on it. For the capture of the hover state without input automation.
const TEST_HOVER_ENV: &str = "CLUEHOST_TEST_APPS_HOVER";

/// Test-only (with `CLUEHOST_PIPE` set): open the edit panel for this uuid, or `new`,
/// once the list is in. For captures without input automation.
const TEST_EDIT_ENV: &str = "CLUEHOST_TEST_APPS_EDIT";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowseTarget {
    Command,
    Folder,
}

/// The open edit panel.
struct Editor {
    /// Tells apart a panel from the one a late answer was meant for.
    token: u64,
    uuid: Option<String>,
    name: Entity<InputState>,
    cmd: Entity<InputState>,
    working_dir: Entity<InputState>,
    /// The name was edited: its error shows from then on.
    name_touched: bool,
    cover: Option<PendingCover>,
    cover_preview: Option<Arc<Image>>,
    error: Option<&'static str>,
    saving: bool,
    /// Counts saves, so a late answer only settles the save it belongs to.
    save_seq: u64,
    _subscriptions: Vec<Subscription>,
}

impl Editor {
    fn form(&self, cx: &App) -> EditForm {
        EditForm {
            uuid: self.uuid.clone(),
            name: self.name.read(cx).value().to_string(),
            cmd: self.cmd.read(cx).value().to_string(),
            working_dir: self.working_dir.read(cx).value().to_string(),
        }
    }
}

pub struct AppsView {
    client: ClientHandle,
    connected: bool,
    apps: Vec<AppEntry>,
    loaded: bool,
    covers: HashMap<String, Arc<Image>>,
    /// Stale `apps.list` and `apps.get_cover` answers are dropped.
    list_generation: u64,
    cover_generation: u64,
    /// A delete or reorder is on its way.
    busy: bool,
    /// Tags delete and reorder calls: only the latest one clears `busy`, even across a
    /// reconnect.
    call_generation: u64,
    /// The last delete or reorder failed.
    message: Option<&'static str>,
    menu_for: Option<String>,
    /// The menu closed on the same press that reaches its "⋯": don't reopen it.
    menu_closed: Option<(String, Instant)>,
    confirm_delete: Option<String>,
    editor: Option<Editor>,
    editor_tokens: u64,
    test_edit: Option<String>,
    test_hover: Option<String>,
}

impl AppsView {
    pub fn new(client: ClientHandle, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        let test_edit = std::env::var_os("CLUEHOST_PIPE")
            .and_then(|_| std::env::var(TEST_EDIT_ENV).ok())
            .filter(|v| !v.is_empty());
        AppsView {
            client,
            connected: false,
            apps: Vec::new(),
            loaded: false,
            covers: HashMap::new(),
            list_generation: 0,
            cover_generation: 0,
            busy: false,
            call_generation: 0,
            message: None,
            menu_for: None,
            menu_closed: None,
            confirm_delete: None,
            editor: None,
            editor_tokens: 0,
            test_edit,
            test_hover: std::env::var_os("CLUEHOST_PIPE")
                .and_then(|_| std::env::var(TEST_HOVER_ENV).ok())
                .filter(|v| !v.is_empty()),
        }
    }

    /// Leaving the page closes its menu and delete popover: a pairing request can switch
    /// pages without a click.
    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        if !selected && (self.menu_for.is_some() || self.confirm_delete.is_some()) {
            self.menu_for = None;
            self.confirm_delete = None;
            cx.notify();
        }
    }

    /// Pipe connection changes. Connecting loads the list; an open panel keeps its edits
    /// and can't save until the host is back.
    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        self.connected = connected;
        if connected {
            self.refresh_list(cx);
        } else {
            self.menu_for = None;
            self.confirm_delete = None;
            self.busy = false;
            self.call_generation += 1;
            if let Some(editor) = &mut self.editor {
                editor.saving = false;
            }
        }
        cx.notify();
    }

    pub fn focus_filter(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_list(cx);
    }
    pub fn edit_selected(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    pub fn remove_selected(&mut self, _cx: &mut Context<Self>) {}
    pub fn step(&mut self, _mv: crate::selection::Move, _cx: &mut Context<Self>) {}
    pub fn escape(&mut self, _cx: &mut Context<Self>) -> bool {
        false
    }

    pub fn on_host_event(&mut self, name: &str, cx: &mut Context<Self>) {
        if name == "apps.changed" {
            self.refresh_list(cx);
        }
    }

    fn refresh_list(&mut self, cx: &mut Context<Self>) {
        self.list_generation += 1;
        let generation = self.list_generation;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("apps.list", json!({})).await;
            this.update(cx, |this, cx| {
                if this.list_generation != generation {
                    return;
                }
                match result.map(|v| parse_apps(&v)) {
                    Ok(Some(apps)) => {
                        this.apps = apps;
                        this.loaded = true;
                        if let Some(uuid) = &this.confirm_delete {
                            if !this.apps.iter().any(|a| &a.uuid == uuid) {
                                this.confirm_delete = None;
                            }
                        }
                        this.refresh_covers(cx);
                        cx.notify();
                    }
                    Ok(None) => eprintln!("apps.list: unexpected response"),
                    Err(e) => log_error("apps.list", &e),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Fetches every cover again, one at a time; the old ones stay until replaced.
    fn refresh_covers(&mut self, cx: &mut Context<Self>) {
        self.cover_generation += 1;
        let generation = self.cover_generation;
        let wanted: Vec<String> = self
            .apps
            .iter()
            .filter(|a| a.has_cover)
            .map(|a| a.uuid.clone())
            .collect();
        self.covers.retain(|uuid, _| wanted.contains(uuid));
        if wanted.is_empty() {
            return;
        }
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            for uuid in wanted {
                let result = client.call("apps.get_cover", json!({ "uuid": uuid })).await;
                let stale = this
                    .update(cx, |this, cx| {
                        if this.cover_generation != generation {
                            return true;
                        }
                        match result {
                            Ok(v) => match parse_cover(&v) {
                                Some(bytes) => {
                                    this.covers.insert(uuid, Arc::new(to_image(bytes)));
                                }
                                None => {
                                    this.covers.remove(&uuid);
                                }
                            },
                            Err(e) => log_error("apps.get_cover", &e),
                        }
                        cx.notify();
                        false
                    })
                    .unwrap_or(true);
                if stale {
                    break;
                }
            }
        })
        .detach();
    }

    /// A delete or reorder. One at a time; returns whether it started.
    fn list_call(&mut self, cmd: &'static str, args: Value, cx: &mut Context<Self>) -> bool {
        if self.busy || !self.connected {
            return false;
        }
        self.busy = true;
        self.message = None;
        self.call_generation += 1;
        let call = self.call_generation;
        // An `apps.list` already on its way predates this change (and the optimistic
        // reorder): drop its answer.
        self.list_generation += 1;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call(cmd, args).await;
            this.update(cx, |this, cx| {
                if this.call_generation != call {
                    return; // from before a reconnect; a newer call owns `busy`
                }
                this.busy = false;
                if let Err(e) = &result {
                    log_error(cmd, e);
                    this.message = Some(error_text(&e.code));
                }
                this.refresh_list(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
        true
    }

    fn toggle_menu(&mut self, uuid: &str, cx: &mut Context<Self>) {
        let just_closed = self
            .menu_closed
            .take()
            .is_some_and(|(u, at)| u == uuid && at.elapsed() < Duration::from_millis(500));
        self.menu_for = if just_closed || self.menu_for.as_deref() == Some(uuid) {
            None
        } else {
            Some(uuid.to_owned())
        };
        self.confirm_delete = None;
        cx.notify();
    }

    fn on_menu(
        &mut self,
        uuid: &str,
        action: MenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_for = None;
        match action {
            MenuAction::Edit => {
                let form = self
                    .apps
                    .iter()
                    .find(|a| a.uuid == uuid)
                    .and_then(EditForm::for_app);
                if let Some(form) = form {
                    self.open_editor(form, window, cx);
                }
            }
            MenuAction::MoveUp | MenuAction::MoveDown => {
                let dir = if action == MenuAction::MoveUp {
                    Direction::Up
                } else {
                    Direction::Down
                };
                if let Some(order) = moved_order(&self.apps, uuid, dir) {
                    if self.list_call("apps.reorder", json!({ "uuids": order }), cx) {
                        // Seen right away; the reload after the answer settles it.
                        self.apps
                            .sort_by_key(|a| order.iter().position(|u| *u == a.uuid));
                    }
                }
            }
            MenuAction::Delete => self.confirm_delete = Some(uuid.to_owned()),
        }
        cx.notify();
    }

    fn delete(&mut self, uuid: String, cx: &mut Context<Self>) {
        if self.list_call("apps.delete", json!({ "uuid": uuid }), cx) {
            self.confirm_delete = None;
        }
        cx.notify();
    }

    fn open_editor(&mut self, form: EditForm, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_for = None;
        self.confirm_delete = None;
        self.editor_tokens += 1;
        let name = text_input(&form.name, window, cx);
        let cmd = text_input(&form.cmd, window, cx);
        let working_dir = text_input(&form.working_dir, window, cx);
        let on_name =
            cx.subscribe_in(
                &name,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => {
                        if let Some(editor) = &mut this.editor {
                            editor.name_touched = true;
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.save(cx),
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                },
            );
        let others = [&cmd, &working_dir].map(|state| {
            cx.subscribe_in(
                state,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => this.save(cx),
                    _ => cx.notify(),
                },
            )
        });
        name.update(cx, |s, cx| s.focus(window, cx));
        let mut subscriptions = vec![on_name];
        subscriptions.extend(others);
        self.editor = Some(Editor {
            token: self.editor_tokens,
            uuid: form.uuid,
            name,
            cmd,
            working_dir,
            name_touched: false,
            cover: None,
            cover_preview: None,
            error: None,
            saving: false,
            save_seq: 0,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn close_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        cx.notify();
    }

    fn can_save(&self, cx: &App) -> bool {
        self.connected
            && self
                .editor
                .as_ref()
                .is_some_and(|e| !e.saving && e.form(cx).validate().is_ok())
    }

    /// `apps.save`, then `apps.set_cover` when a new cover was picked. The panel closes when
    /// both went through; on an error it stays open with the message.
    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            if let Some(editor) = &mut self.editor {
                editor.name_touched = true;
                cx.notify();
            }
            return;
        }
        let Some(editor) = &mut self.editor else {
            return;
        };
        let form = editor.form(cx);
        let Some(args) = form.save_args() else {
            return;
        };
        editor.saving = true;
        editor.error = None;
        // A save that outlives a reconnect must not settle a newer save of the same panel.
        editor.save_seq += 1;
        let (token, seq) = (editor.token, editor.save_seq);
        let cover = editor.cover.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let saved = client.call("apps.save", args).await;
            let uuid = match &saved {
                Ok(v) => parse_saved_uuid(v).or(form.uuid.clone()),
                Err(_) => None,
            };
            let covered = match (&saved, &uuid, cover) {
                (Ok(_), Some(uuid), Some(cover)) => {
                    let args = json!({ "uuid": uuid, "png_or_jpeg_base64": cover.base64 });
                    client
                        .call_with_timeout("apps.set_cover", args, SLOW_CALL_TIMEOUT)
                        .await
                        .map(|_| ())
                }
                // Saved, but with no uuid to put the cover on.
                (Ok(_), None, Some(_)) => Err(ErrorBody {
                    code: NO_UUID.to_owned(),
                    message: "apps.save answered without a uuid".to_owned(),
                }),
                _ => Ok(()),
            };
            this.update(cx, |this, cx| {
                this.on_saved((token, seq), saved.map(|_| uuid), covered, cx)
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn on_saved(
        &mut self,
        (token, seq): (u64, u64),
        saved: Result<Option<String>, ErrorBody>,
        covered: Result<(), ErrorBody>,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .editor
            .as_mut()
            .filter(|e| e.token == token && e.save_seq == seq);
        match (saved, covered) {
            (Ok(_), Ok(())) => {
                if current.is_some() {
                    self.editor = None;
                }
            }
            (Ok(uuid), Err(e)) => {
                log_error("apps.set_cover", &e);
                if let Some(editor) = current {
                    // The app exists now: Save again edits it and retries the cover.
                    editor.uuid = uuid.or(editor.uuid.take());
                    editor.saving = false;
                    editor.error = Some(error_text(&e.code));
                }
            }
            (Err(e), _) => {
                log_error("apps.save", &e);
                if let Some(editor) = current {
                    editor.saving = false;
                    editor.error = Some(save_error_text(&e.code, &e.message));
                }
            }
        }
        self.refresh_list(cx);
        cx.notify();
    }

    fn browse(&mut self, target: BrowseTarget, window: &mut Window, cx: &mut Context<Self>) {
        let Some(token) = self.editor.as_ref().map(|e| e.token) else {
            return;
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: target == BrowseTarget::Command,
            directories: target == BrowseTarget::Folder,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let text = path.to_string_lossy().into_owned();
            this.update_in(cx, |this, window, cx| {
                let Some(editor) = this.editor.as_ref().filter(|e| e.token == token) else {
                    return;
                };
                let (state, value) = match target {
                    BrowseTarget::Command => (editor.cmd.clone(), command_from_path(&text)),
                    BrowseTarget::Folder => (editor.working_dir.clone(), text),
                };
                state.update(cx, |s, cx| s.set_value(value, window, cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// "Choose image…": the app reads the file and checks it; nothing is sent until Save.
    fn choose_cover(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.editor.as_ref().map(|e| e.token) else {
            return;
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn(async move { read_cover(&path) })
                .await;
            this.update(cx, |this, cx| {
                let Some(editor) = this.editor.as_mut().filter(|e| e.token == token) else {
                    return;
                };
                match read {
                    Ok(cover) => {
                        editor.cover_preview = Some(Arc::new(to_image(cover.bytes.clone())));
                        editor.cover = Some(cover);
                        editor.error = None;
                    }
                    Err(text) => editor.error = Some(text),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------- Render ----------

    /// The header: the title and "Add app"; while the editor is open, its title with Cancel
    /// and Save (one primary per screen).
    fn render_header(&self, cx: &mut Context<Self>) -> gpui::Div {
        if let Some(editor) = &self.editor {
            return page_header()
                .child(page_title(if editor.uuid.is_some() {
                    EDIT_APP_TITLE
                } else {
                    NEW_APP_TITLE
                }))
                .child(
                    header_actions()
                        .child(button(
                            "editor-cancel",
                            CANCEL,
                            Kind::Secondary,
                            Size::Large,
                            true,
                            cx.listener(|this, _, _, cx| this.close_editor(cx)),
                        ))
                        .child(
                            button(
                                "editor-save",
                                SAVE,
                                Kind::Primary,
                                Size::Large,
                                self.can_save(cx),
                                cx.listener(|this, _, _, cx| this.save(cx)),
                            )
                            .icon(Icon::Check),
                        ),
                );
        }
        page_header().child(page_title(TITLE)).child(
            header_actions().child(
                button(
                    "add-app",
                    ADD_APP,
                    Kind::Primary,
                    Size::Large,
                    self.connected,
                    cx.listener(|this, _, window, cx| {
                        this.open_editor(EditForm::new_app(), window, cx)
                    }),
                )
                .icon(Icon::Add),
            ),
        )
    }

    /// DroidDeck's tile grid (`15.webp`), as many columns as the window holds.
    fn render_grid(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.apps.is_empty() {
            if !self.loaded {
                return if self.connected {
                    centered_state(StateLead::Loading(1), crate::settings::LOADING, None, None)
                } else {
                    centered_state(
                        StateLead::Glyph(Icon::CloudOff, Theme::TEXT_DIM),
                        crate::pairing::model::OFFLINE_TITLE,
                        None,
                        None,
                    )
                }
                .into_any_element();
            }
            return centered_state(
                StateLead::Glyph(Icon::Apps, Theme::TEXT_DIM),
                EMPTY_LIST,
                None,
                Some(
                    button(
                        "add-app-empty",
                        ADD_APP,
                        Kind::Secondary,
                        Size::Regular,
                        self.connected,
                        cx.listener(|this, _, window, cx| {
                            this.open_editor(EditForm::new_app(), window, cx)
                        }),
                    )
                    .icon(Icon::Add)
                    .into_any_element(),
                ),
            )
            .into_any_element();
        }
        let width = f32::from(window.viewport_size().width) - CHROME_WIDTH;
        let cols = grid_columns(width, TILE_MIN, TILE_GAP);
        let tile_w =
            ((width - TILE_GAP * (cols - 1) as f32) / cols as f32).max(TILE_MIN.min(width));
        div()
            .flex()
            .flex_wrap()
            .gap(px(TILE_GAP))
            .children(
                self.apps
                    .iter()
                    .enumerate()
                    .map(|(i, app)| self.render_tile(i, app, tile_w, window, cx)),
            )
            .into_any_element()
    }

    fn render_tile(
        &self,
        index: usize,
        app: &AppEntry,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = self.connected;
        let open = self.menu_for.as_deref() == Some(app.uuid.as_str());
        let asking = self.confirm_delete.as_deref() == Some(app.uuid.as_str());
        let id = SharedString::from(format!("tile-{}", app.uuid));
        let hover = hovered(id.clone(), window, cx);
        let forced = self.test_hover.as_deref() == Some(app.uuid.as_str());
        let lit = enabled && (hover.on || open || asking || forced);
        let t = ease_to(child_id(id.clone(), "lift"), lit, HOVER_MS, window, cx);
        let tile = div()
            .id(id)
            .relative()
            .top(px(-3. * t))
            .flex()
            .flex_col()
            .w(px(width))
            .rounded(Theme::GROUP_RADIUS)
            .bg(Theme::SURFACE)
            .border_1()
            .border_color(mix(Theme::LINE, Theme::ACCENT, t * 0.8))
            .when(t > 0., |d| d.shadow(vec![glow(t)]))
            .when(!enabled, |d| d.opacity(Theme::DISABLED))
            .child(cover_art(self.covers.get(&app.uuid)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .px(px(16.))
                    .pt(px(12.))
                    .pb(px(16.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(16.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(Theme::TEXT)
                            .child(app.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .min_h(px(20.))
                            .text_size(px(14.))
                            .text_color(Theme::TEXT_DIM)
                            .child(app.cmd.clone()),
                    ),
            )
            .when(app.system, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(10.))
                        .right(px(10.))
                        .flex()
                        .items_center()
                        .h(px(28.))
                        .px(px(12.))
                        .rounded_full()
                        .bg(Theme::ACCENT)
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(Theme::ON_ACCENT)
                        .child(SYSTEM_CHIP),
                )
            })
            .when(lit, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(10.))
                        .left(px(10.))
                        .opacity(t)
                        .child(self.render_more(index, app, open, asking, enabled, window, cx)),
                )
            });
        track_hover(tile, &hover).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_more(
        &self,
        index: usize,
        app: &AppEntry,
        open: bool,
        asking: bool,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let uuid = app.uuid.clone();
        let more_id = SharedString::from(format!("more-{}", app.uuid));
        let enabled = enabled && !self.busy;
        let m = menu_presence(
            child_id(more_id.clone(), "menu"),
            open && enabled,
            window,
            cx,
        );
        let p = menu_presence(
            child_id(more_id.clone(), "confirm"),
            asking && self.connected,
            window,
            cx,
        );
        let below = |el: AnyElement| {
            div().absolute().left_0().top_full().child(deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .snap_to_window_with_margin(px(8.))
                    .child(el),
            ))
        };
        let popover = p.shown.then(|| {
            let (uuid, closed_uuid) = (app.uuid.clone(), app.uuid.clone());
            confirm_popover(
                SharedString::from(format!("delete-confirm-{}", app.uuid)),
                delete_confirm(&app.name),
                DELETE,
                self.connected && !self.busy,
                p,
                cx.listener(|this, _, _, cx| {
                    this.confirm_delete = None;
                    cx.notify();
                }),
                cx.listener(move |this, _, _, cx| this.delete(uuid.clone(), cx)),
                cx.listener(move |this, _, _, cx| {
                    this.confirm_delete = None;
                    // The press may be on this tile's "⋯": don't open its menu on the click.
                    this.menu_closed = Some((closed_uuid.clone(), Instant::now()));
                    cx.notify();
                }),
                window,
                cx,
            )
            .into_any_element()
        });
        div()
            .relative()
            .flex_none()
            .child(
                icon_button(
                    more_id,
                    Icon::More,
                    open || asking,
                    enabled,
                    cx.listener(move |this, _, _, cx| this.toggle_menu(&uuid, cx)),
                )
                .tooltip(MORE),
            )
            .when(m.shown, |d| {
                d.child(below(
                    self.render_menu(index, app, m, cx).into_any_element(),
                ))
            })
            .children(popover.map(below))
    }

    fn render_menu(
        &self,
        index: usize,
        app: &AppEntry,
        m: MenuMotion,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let closed_uuid = app.uuid.clone();
        let live = !m.closing;
        let items = menu_actions(&self.apps, index).into_iter().map(|action| {
            let (id, glyph, text) = match action {
                MenuAction::Edit => ("menu-edit", Icon::Edit, EDIT),
                MenuAction::MoveUp => ("menu-up", Icon::ArrowUp, MOVE_UP),
                MenuAction::MoveDown => ("menu-down", Icon::ArrowDown, MOVE_DOWN),
                MenuAction::Delete => ("menu-delete", Icon::Delete, DELETE),
            };
            let uuid = app.uuid.clone();
            menu_item(
                id,
                text,
                cx.listener(move |this, _, window, cx| this.on_menu(&uuid, action, window, cx)),
            )
            .icon(glyph)
            .when(action == MenuAction::Delete, |i| i.destructive())
            .enabled(live)
        });
        menu_panel(SharedString::from(format!("app-menu-{}", app.uuid)), m)
            .when(live, |d| {
                d.on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                    this.menu_for = None;
                    this.menu_closed = Some((closed_uuid.clone(), Instant::now()));
                    cx.notify();
                }))
            })
            .children(items)
    }

    /// The editor in place of the grid: the fields as grouped rows (Save and Cancel are in
    /// the header).
    fn render_editor(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = &self.editor else {
            return div().into_any_element();
        };
        let name_error = editor
            .name_touched
            .then(|| name_error(editor.name.read(cx).value().as_ref()))
            .flatten();
        let cover = editor
            .cover_preview
            .as_ref()
            .or_else(|| editor.uuid.as_ref().and_then(|uuid| self.covers.get(uuid)));
        let fields = group_rows([
            field_line(NAME_LABEL, &editor.name, window, cx).into_any_element(),
            field_line(COMMAND_LABEL, &editor.cmd, window, cx)
                .child(button(
                    "browse-command",
                    BROWSE,
                    Kind::Secondary,
                    Size::Regular,
                    true,
                    cx.listener(|this, _, window, cx| {
                        this.browse(BrowseTarget::Command, window, cx)
                    }),
                ))
                .into_any_element(),
            field_line(WORKING_DIR_LABEL, &editor.working_dir, window, cx)
                .child(button(
                    "browse-folder",
                    BROWSE,
                    Kind::Secondary,
                    Size::Regular,
                    true,
                    cx.listener(|this, _, window, cx| {
                        this.browse(BrowseTarget::Folder, window, cx)
                    }),
                ))
                .into_any_element(),
        ]);
        let cover_card = group_rows([row()
            .gap(px(14.))
            .child(label(COVER_LABEL))
            .child(thumb(cover))
            .when(cover.is_none(), |d| {
                d.child(
                    div()
                        .text_size(px(14.))
                        .text_color(Theme::TEXT_DIM)
                        .child(NO_COVER),
                )
            })
            .child(div().flex_1())
            .child(
                button(
                    "choose-cover",
                    CHOOSE_IMAGE,
                    Kind::Secondary,
                    Size::Regular,
                    true,
                    cx.listener(|this, _, _, cx| this.choose_cover(cx)),
                )
                .icon(Icon::Image),
            )
            .into_any_element()]);
        div()
            .id("app-editor")
            .flex()
            .flex_col()
            .gap(px(14.))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.close_editor(cx);
                    cx.stop_propagation();
                }
            }))
            .child(fields)
            .when_some(name_error, |d, e| {
                d.child(
                    div()
                        .px(px(4.))
                        .text_size(px(14.))
                        .child(alert(e).gap(px(6.))),
                )
            })
            .child(cover_card)
            .when_some(editor.error, |d, e| {
                d.child(div().px(px(4.)).text_size(px(14.)).child(alert(e)))
            })
            .into_any_element()
    }
}

impl Render for AppsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.loaded {
            if let Some(target) = self.test_edit.take() {
                let form = if target == "new" {
                    Some(EditForm::new_app())
                } else {
                    self.apps
                        .iter()
                        .find(|a| a.uuid == target)
                        .and_then(EditForm::for_app)
                };
                if let Some(form) = form {
                    self.open_editor(form, window, cx);
                }
            }
            if self.test_hover.as_deref() == Some("first") {
                self.test_hover = self.apps.first().map(|a| a.uuid.clone());
            }
        }
        let body = if self.editor.is_some() {
            self.render_editor(window, cx)
        } else {
            self.render_grid(window, cx)
        };
        div()
            .id("apps")
            .flex()
            .flex_col()
            .w_full()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape"
                    && (this.menu_for.is_some() || this.confirm_delete.is_some())
                {
                    this.menu_for = None;
                    this.confirm_delete = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(rise("apps-header", 0, self.render_header(cx)))
            .when_some(self.message, |d, m| {
                d.child(
                    div()
                        .mb(px(12.))
                        .mx(px(2.))
                        .text_size(px(14.))
                        .child(alert(m)),
                )
            })
            .child(rise("apps-list", 1, div().pt(px(4.)).child(body)))
    }
}

/// Reads a picked cover off the UI thread: over 2 MiB is refused before reading.
fn read_cover(path: &Path) -> Result<PendingCover, &'static str> {
    let len = std::fs::metadata(path).map_err(|_| COVER_UNREADABLE)?.len();
    if len > COVER_MAX_BYTES as u64 {
        return Err(COVER_ERROR);
    }
    let bytes = std::fs::read(path).map_err(|_| COVER_UNREADABLE)?;
    let format = check_cover(&bytes)?;
    let base64 = base64_encode(&bytes);
    Ok(PendingCover {
        format,
        bytes,
        base64,
    })
}

fn to_image(bytes: Vec<u8>) -> Image {
    let format = match sniff_image(&bytes) {
        Some(CoverFormat::Jpeg) => ImageFormat::Jpeg,
        _ => ImageFormat::Png,
    };
    Image::from_bytes(format, bytes)
}

/// The 48 px cover, radius 12, or a placeholder glyph on a graphite tile.
fn thumb(cover: Option<&Arc<Image>>) -> AnyElement {
    match cover {
        Some(image) => img(image.clone())
            .flex_none()
            .size(px(THUMB))
            .rounded(Theme::ROW_RADIUS)
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(THUMB))
            .rounded(Theme::ROW_RADIUS)
            .bg(Theme::SURFACE_VARIANT)
            .border_1()
            .border_color(Theme::LINE2)
            .child(icon(Icon::Image, px(22.), Theme::TEXT_DIM))
            .into_any_element(),
    }
}

fn label(text: &'static str) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(LABEL_WIDTH - 12.))
        .text_size(px(14.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(Theme::TEXT_DIM)
        .child(text)
}

/// A label and a text field that takes the rest of the line (a button can follow).
fn field_line(
    text: &'static str,
    state: &Entity<InputState>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    row().gap(px(14.)).child(label(text)).child(
        field_frame(focused, 12.)
            .flex_1()
            .min_w_0()
            .h(px(40.))
            .child(Input::new(state).appearance(false)),
    )
}

fn log_error(cmd: &str, e: &ErrorBody) {
    eprintln!("{cmd}: {}: {}", e.code, e.message);
}

/// The tile's accent halo under the pointer, `t` of the way in.
fn glow(t: f32) -> gpui::BoxShadow {
    shadow(fade(Theme::ACCENT, 0.28 * t), px(26.), px(0.))
}

/// The cover filling the top of a tile, or the image glyph on graphite.
fn cover_art(cover: Option<&Arc<Image>>) -> AnyElement {
    let frame = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w_full()
        .h(px(ART_HEIGHT))
        .overflow_hidden()
        .rounded_t(Theme::GROUP_RADIUS - px(1.))
        .bg(Theme::SURFACE_VARIANT);
    match cover {
        Some(image) => frame
            .child(img(image.clone()).size_full().object_fit(ObjectFit::Cover))
            .into_any_element(),
        None => frame
            .child(icon(Icon::Image, px(32.), Theme::TEXT_DIM))
            .into_any_element(),
    }
}
