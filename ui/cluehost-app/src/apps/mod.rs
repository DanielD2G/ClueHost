//! Apps page: the apps the host offers to Clue, each a row with its cover, name, command
//! and a "⋯" menu (Edit, Move up, Move down, Delete). "Add app" and Edit open an inline
//! panel in the dialog style; Delete asks inline. `apps.changed` reloads the list.

pub mod model;

use crate::form::text_input;
use crate::theme::Theme;
use crate::widgets::{alert, button, chip, icon, pref_row, Icon, Kind, Size};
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
}

impl AppsView {
    pub fn new(client: ClientHandle) -> Self {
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

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // One primary per screen: while the panel (with Save) is open, "Add app" steps aside.
        let show_add = self.editor.is_none();
        div()
            .flex()
            .items_center()
            .justify_between()
            .min_h(px(40.))
            .mb(px(20.))
            .child(
                div()
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(24.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(TITLE),
            )
            .when(show_add, |d| {
                d.child(button(
                    "add-app",
                    ADD_APP,
                    Kind::Primary,
                    Size::Small,
                    self.connected,
                    cx.listener(|this, _, window, cx| {
                        this.open_editor(EditForm::new_app(), window, cx)
                    }),
                ))
            })
    }

    fn render_rows(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let list = div().flex().flex_col().gap(px(8.));
        // A new app, or an app that isn't in the list (deleted elsewhere, or just made and
        // not reloaded yet): the panel goes on top instead of in a row, so it never vanishes.
        let adding = self
            .editor
            .as_ref()
            .is_some_and(|e| !panel_in_row(e.uuid.as_deref(), &self.apps));
        let list = list.when(adding, |d| d.child(self.render_editor(window, cx)));
        if self.apps.is_empty() {
            return list
                .when(self.loaded && !adding, |d| {
                    d.child(
                        pref_row()
                            .bg(Theme::ROW_DIM)
                            .text_color(Theme::TEXT_DIM)
                            .child(EMPTY_LIST),
                    )
                })
                .into_any_element();
        }
        let rows: Vec<AnyElement> = self
            .apps
            .iter()
            .enumerate()
            .map(|(i, app)| self.render_row(i, app, window, cx))
            .collect();
        list.children(rows).into_any_element()
    }

    fn render_row(
        &self,
        index: usize,
        app: &AppEntry,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editing = self
            .editor
            .as_ref()
            .is_some_and(|e| e.uuid.as_deref() == Some(app.uuid.as_str()));
        if editing {
            return self.render_editor(window, cx);
        }
        if self.confirm_delete.as_deref() == Some(app.uuid.as_str()) {
            return self.render_confirm(app, cx);
        }
        let enabled = self.connected;
        let open = self.menu_for.as_deref() == Some(app.uuid.as_str());
        pref_row()
            .pl(px(4.))
            .when(!enabled, |d| d.opacity(0.55))
            .child(thumb(self.covers.get(&app.uuid)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(app.name.clone()))
                    .when(!app.cmd.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(Theme::TEXT_DIM)
                                .child(app.cmd.clone()),
                        )
                    }),
            )
            .when(app.system, |d| d.child(chip(None, SYSTEM_CHIP)))
            .child(self.render_more(index, app, open, enabled && !self.busy, cx))
            .into_any_element()
    }

    fn render_more(
        &self,
        index: usize,
        app: &AppEntry,
        open: bool,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let uuid = app.uuid.clone();
        let more = div()
            .id(SharedString::from(format!("more-{}", app.uuid)))
            .flex()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded_full()
            .when(open, |d| d.bg(Theme::CHIP))
            .map(|d| {
                if enabled {
                    d.cursor_pointer()
                        .hover(|d| d.bg(Theme::ROW))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(&uuid, cx)))
                        .child(icon(
                            Icon::More,
                            px(24.),
                            if open { Theme::TEXT } else { Theme::TEXT_DIM },
                        ))
                } else {
                    d.child(icon(Icon::More, px(24.), Theme::TEXT_DIM))
                }
            });
        div()
            .relative()
            .flex_none()
            .child(more)
            .when(open && enabled, |d| {
                d.child(
                    div().absolute().right_0().top_full().child(deferred(
                        anchored()
                            .anchor(Anchor::TopRight)
                            .snap_to_window_with_margin(px(8.))
                            .child(self.render_menu(index, app, cx)),
                    )),
                )
            })
    }

    fn render_menu(
        &self,
        index: usize,
        app: &AppEntry,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let closed_uuid = app.uuid.clone();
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
                glyph,
                text,
                cx.listener(move |this, _, window, cx| this.on_menu(&uuid, action, window, cx)),
            )
        });
        div()
            .id("app-menu")
            .occlude()
            .flex()
            .flex_col()
            .min_w(px(210.))
            .p(px(6.))
            .rounded(Theme::CARD_RADIUS)
            .bg(Theme::SURFACE_95)
            .border_1()
            .border_color(Theme::DIALOG_BORDER)
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                this.menu_for = None;
                this.menu_closed = Some((closed_uuid.clone(), Instant::now()));
                cx.notify();
            }))
            .children(items)
    }

    fn render_confirm(&self, app: &AppEntry, cx: &mut Context<Self>) -> AnyElement {
        let uuid = app.uuid.clone();
        pref_row()
            .gap(px(8.))
            .bg(Theme::ROW_DIM)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(delete_confirm(&app.name)),
            )
            .child(button(
                "delete-cancel",
                CANCEL,
                Kind::Secondary,
                Size::Small,
                true,
                cx.listener(|this, _, _, cx| {
                    this.confirm_delete = None;
                    cx.notify();
                }),
            ))
            // Destructive, so never the primary button.
            .child(button(
                "delete-confirm",
                DELETE,
                Kind::Secondary,
                Size::Small,
                self.connected && !self.busy,
                cx.listener(move |this, _, _, cx| this.delete(uuid.clone(), cx)),
            ))
            .into_any_element()
    }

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
        let can_save = self.can_save(cx);
        div()
            .id("app-editor")
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(20.))
            .rounded(Theme::CARD_RADIUS)
            .bg(Theme::SURFACE_95)
            .border_1()
            .border_color(Theme::DIALOG_BORDER)
            .child(
                div()
                    .mb(px(4.))
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(18.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(if editor.uuid.is_some() {
                        EDIT_APP_TITLE
                    } else {
                        NEW_APP_TITLE
                    }),
            )
            .child(field_line(NAME_LABEL, &editor.name, window, cx))
            .when_some(name_error, |d, e| {
                d.child(
                    div()
                        .pl(px(LABEL_WIDTH))
                        .text_size(px(13.))
                        .child(alert(e).gap(px(6.))),
                )
            })
            .child(
                field_line(COMMAND_LABEL, &editor.cmd, window, cx).child(button(
                    "browse-command",
                    BROWSE,
                    Kind::Secondary,
                    Size::Small,
                    true,
                    cx.listener(|this, _, window, cx| {
                        this.browse(BrowseTarget::Command, window, cx)
                    }),
                )),
            )
            .child(
                field_line(WORKING_DIR_LABEL, &editor.working_dir, window, cx).child(button(
                    "browse-folder",
                    BROWSE,
                    Kind::Secondary,
                    Size::Small,
                    true,
                    cx.listener(|this, _, window, cx| {
                        this.browse(BrowseTarget::Folder, window, cx)
                    }),
                )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(label(COVER_LABEL))
                    .child(thumb(cover))
                    .when(cover.is_none(), |d| {
                        d.child(
                            div()
                                .text_size(px(15.))
                                .text_color(Theme::TEXT_DIM)
                                .child(NO_COVER),
                        )
                    })
                    .child(div().flex_1())
                    .child(button(
                        "choose-cover",
                        CHOOSE_IMAGE,
                        Kind::Secondary,
                        Size::Small,
                        true,
                        cx.listener(|this, _, _, cx| this.choose_cover(cx)),
                    )),
            )
            .when_some(editor.error, |d, e| {
                d.child(div().text_size(px(15.)).child(alert(e)))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(12.))
                    .mt(px(8.))
                    .child(button(
                        "editor-cancel",
                        CANCEL,
                        Kind::Secondary,
                        Size::Small,
                        true,
                        cx.listener(|this, _, _, cx| this.close_editor(cx)),
                    ))
                    .child(button(
                        "editor-save",
                        SAVE,
                        Kind::Primary,
                        Size::Small,
                        can_save,
                        cx.listener(|this, _, _, cx| this.save(cx)),
                    )),
            )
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
        }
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
            .child(self.render_header(cx))
            .when_some(self.message, |d, m| {
                d.child(
                    div()
                        .mb(px(12.))
                        .mx(px(2.))
                        .text_size(px(15.))
                        .child(alert(m)),
                )
            })
            .child(self.render_rows(window, cx))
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

/// The 48 px cover, radius 8, or a placeholder glyph.
fn thumb(cover: Option<&Arc<Image>>) -> AnyElement {
    match cover {
        Some(image) => img(image.clone())
            .flex_none()
            .size(px(THUMB))
            .rounded(px(8.))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(THUMB))
            .rounded(px(8.))
            .bg(Theme::ROW)
            .child(icon(Icon::Image, px(24.), Theme::TEXT_FAINT))
            .into_any_element(),
    }
}

fn label(text: &'static str) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(LABEL_WIDTH - 12.))
        .text_size(px(15.))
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
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(label(text))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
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
                .child(Input::new(state).appearance(false)),
        )
}

fn menu_item(
    id: &'static str,
    glyph: Icon,
    text: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .h(px(44.))
        .px(px(12.))
        .rounded(px(10.))
        .text_size(px(15.))
        .text_color(Theme::TEXT)
        .cursor_pointer()
        .hover(|d| d.bg(Theme::ROW))
        .on_click(on_click)
        .child(icon(glyph, px(20.), Theme::TEXT_DIM))
        .child(text)
}

fn log_error(cmd: &str, e: &ErrorBody) {
    eprintln!("{cmd}: {}: {}", e.code, e.message);
}
