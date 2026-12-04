//! The Apps page, a Steam library: the 280 px list of the apps the host offers to Clue (the
//! cover, the name, a SYSTEM tag) with "Add app" at its foot, and the selected app's page:
//! the hero with its cover capsule, the play bar (EDIT APP, Delete, the type and the cover)
//! and the Launch card. Edit turns the Launch card into the form in place; "Add app" opens
//! the same form for a new app. Right-click on a row opens its menu (Edit, Move up, Move
//! down, Delete); Delete ends in the coral confirm popover. `apps.changed` reloads the list.

pub mod model;

use crate::art::{self, Cover, Tone, HERO_H};
use crate::form::text_input;
use crate::keys::{DELETE_KEYS, RENAME_KEYS};
use crate::library::{
    add_button, at_point, below_left, btn, card, confirm, field, filter_frame, group_header,
    list_column, menu, menu_head, menu_sep, mi, play, play_bar, row_top, sel_pill, sh, stat,
    stats, tag, toast, BtnKind, Ink, Lead, ListRow, RowLook, GROUP_H, LIST_PAD_TOP, LIST_W, ROW_H,
};
use crate::motion::{menu_presence, rise};
use crate::selection::{step, Move};
use crate::theme::Theme;
use crate::widgets::{centered_state, icon, just_closed, Icon, StateLead};
use cluehost_client::{ClientHandle, SLOW_CALL_TIMEOUT};
use cluehost_proto::ErrorBody;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::*;
use gpui::{
    div, img, linear_color_stop, linear_gradient, point, px, AnyElement, App, BoxShadow, Context,
    Entity, Focusable, FontWeight, Hsla, Image, ImageFormat, MouseButton, MouseDownEvent,
    ObjectFit, PathPromptOptions, Pixels, Point, SharedString, StyledImage, Subscription, Window,
};
use model::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const FILTER_PLACEHOLDER: &str = "Filter apps";
pub const ALL_APPS: &str = "All apps";
pub const NEW_APP: &str = "New app";
pub const EDIT_APP: &str = "Edit app";
pub const LAUNCH: &str = "Launch";
pub const SAVED: &str = "App saved";
pub const NO_MATCH: &str = "No apps match";
pub const DELETE_BODY: &str =
    "It disappears from Clue on every device. The game itself stays installed.";
pub const APP_SUB: &str = "Launches on this PC when a paired device picks it in Clue.";
pub const SYSTEM_SUB: &str = "Comes with ClueHost. It can't be edited here.";
pub const NEW_SUB: &str = "Name it and point it at a program. It shows up in Clue on every paired device.";
pub const MANAGED: &str = "Managed by ClueHost";
pub const SAME_AS_COMMAND: &str = "Same as the command";

/// How long a toast stays.
const TOAST_FOR: Duration = Duration::from_millis(2400);
/// The hero's cover capsule.
const CAPSULE: (f32, f32) = (132., 176.);
/// The Launch card's key column.
const KEY_W: f32 = 160.;

/// Test-only (with `CLUEHOST_PIPE` set): select this app (a uuid, or its 1-based place in the
/// list) once the list is in. For captures without input automation.
const TEST_HOVER_ENV: &str = "CLUEHOST_TEST_APPS_HOVER";

/// Test-only (with `CLUEHOST_PIPE` set): open the edit form for this uuid (or 1-based place),
/// or `new`, once the list is in.
const TEST_EDIT_ENV: &str = "CLUEHOST_TEST_APPS_EDIT";

/// Test-only: `delete` opens the selected app's delete confirm.
const TEST_CONFIRM_ENV: &str = "CLUEHOST_TEST_CONFIRM";

fn test_var(name: &str) -> Option<String> {
    std::env::var_os("CLUEHOST_PIPE")
        .and_then(|_| std::env::var(name).ok())
        .filter(|v| !v.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowseTarget {
    Command,
    Folder,
}

/// Where a menu or the delete confirm opens: under Delete in the play bar, or at the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    PlayBar,
    Point(Point<Pixels>),
}

/// The open edit form.
struct Editor {
    /// Tells apart a form from the one a late answer was meant for.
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
    /// The toast a delete shows once it went through.
    done_toast: Option<String>,
    sel: Option<String>,
    filter: Entity<InputState>,
    list_open: bool,
    menu: Option<(String, Spot)>,
    menu_closed: Option<Instant>,
    ask: Option<(String, Spot)>,
    ask_closed: Option<Instant>,
    editor: Option<Editor>,
    editor_tokens: u64,
    toast: Option<(SharedString, bool, u64)>,
    toast_generation: u64,
    test_select: Option<String>,
    test_edit: Option<String>,
    test_menu: bool,
    test_confirm: bool,
    pending_test_edit: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl AppsView {
    pub fn new(client: ClientHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(FILTER_PLACEHOLDER));
        let subs = vec![cx.subscribe_in(&filter, window, |_, _, _: &InputEvent, _, cx| cx.notify())];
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
            done_toast: None,
            sel: None,
            filter,
            list_open: true,
            menu: None,
            menu_closed: None,
            ask: None,
            ask_closed: None,
            editor: None,
            editor_tokens: 0,
            toast: None,
            toast_generation: 0,
            test_select: test_var(TEST_HOVER_ENV),
            test_edit: test_var(TEST_EDIT_ENV),
            test_menu: test_var(crate::pairing::TEST_MENU_ENV).is_some_and(|v| v == "1"),
            test_confirm: test_var(TEST_CONFIRM_ENV).is_some_and(|v| v == "delete"),
            pending_test_edit: None,
            _subscriptions: subs,
        }
    }

    /// Leaving the page closes its menu and delete confirm: a pairing request can switch
    /// pages without a click.
    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        if !selected && (self.menu.is_some() || self.ask.is_some()) {
            self.close_floating();
            cx.notify();
        }
    }

    /// Pipe connection changes. Connecting loads the list; an open form keeps its edits and
    /// can't save until the host is back.
    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        self.connected = connected;
        if connected {
            self.refresh_list(cx);
        } else {
            self.close_floating();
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

    pub fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// F5.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_list(cx);
    }

    /// The app F2 and Del act on: the menu's, else the selected one.
    fn key_app(&self) -> Option<String> {
        key_target(self.menu.as_ref().map(|(u, _)| u.as_str()), self.selected_uuid().as_deref()).map(str::to_owned)
    }

    /// F2: the form of the app whose menu is open, else of the selected app. A form already
    /// open stays as typed.
    pub fn edit_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(uuid) = self.key_app() else { return };
        if can_open_editor(self.app(&uuid), self.editor_for()) {
            self.edit(&uuid, window, cx);
        }
    }

    /// Del: the delete confirm of the app whose menu is open, else of the selected app. Not
    /// for a system app, and not during an edit.
    pub fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let Some(uuid) = self.key_app() else { return };
        if can_ask_delete(self.app(&uuid), self.editor_for()) && self.connected {
            self.ask_delete(uuid, Spot::PlayBar, cx);
        }
    }

    /// The arrows, Home and End move the selection through the shown apps, unless a menu, a
    /// confirm or a form is open.
    pub fn step(&mut self, mv: Move, cx: &mut Context<Self>) {
        if !arrows_free(self.menu.is_some(), self.ask.is_some(), self.editor_for()) {
            return;
        }
        let f = self.filter_text(cx);
        let rows: Vec<String> = filtered(&self.apps, &f).iter().map(|a| a.uuid.clone()).collect();
        let at = self.selected_uuid().and_then(|u| rows.iter().position(|r| *r == u));
        if let Some(i) = step(rows.len(), at, mv) {
            let uuid = rows[i].clone();
            self.select(uuid, cx);
        }
    }

    /// Esc: a menu or the confirm, then the form.
    pub fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.menu.is_some() || self.ask.is_some() {
            self.close_floating();
            cx.notify();
            return true;
        }
        if self.editor.is_some() {
            self.close_editor(cx);
            return true;
        }
        false
    }

    fn filter_text(&self, cx: &App) -> String {
        self.filter.read(cx).value().to_string()
    }

    fn editor_for(&self) -> EditorFor<'_> {
        self.editor.as_ref().map(|e| e.uuid.as_deref())
    }

    fn detail(&self) -> Detail {
        detail_for(&self.apps, self.sel.as_deref(), self.editor_for())
    }

    /// The app on the page (not while adding one).
    fn selected_uuid(&self) -> Option<String> {
        match self.detail() {
            Detail::View(u) | Detail::Edit(u) => Some(u),
            _ => None,
        }
    }

    fn app(&self, uuid: &str) -> Option<&AppEntry> {
        self.apps.iter().find(|a| a.uuid == uuid)
    }

    fn select(&mut self, uuid: String, cx: &mut Context<Self>) {
        if !editor_survives(self.editor_for(), &uuid) {
            self.editor = None;
        }
        self.close_floating();
        self.sel = Some(uuid);
        cx.notify();
    }

    fn edit(&mut self, uuid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let form = self.app(uuid).and_then(EditForm::for_app);
        if let Some(form) = form {
            self.sel = Some(uuid.to_owned());
            self.open_editor(form, window, cx);
        }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.connected {
            self.open_editor(EditForm::new_app(), window, cx);
        }
    }

    fn close_floating(&mut self) {
        self.menu = None;
        self.ask = None;
    }

    fn show_toast(&mut self, text: String, ok: bool, cx: &mut Context<Self>) {
        self.toast_generation += 1;
        let generation = self.toast_generation;
        self.toast = Some((text.into(), ok, generation));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_FOR).await;
            this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.2 == generation) {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn open_menu(&mut self, uuid: String, at: Spot, cx: &mut Context<Self>) {
        self.close_floating();
        self.menu = Some((uuid, at));
        cx.notify();
    }

    fn ask_delete(&mut self, uuid: String, at: Spot, cx: &mut Context<Self>) {
        if just_closed(&mut self.ask_closed) {
            return;
        }
        self.close_floating();
        self.ask = Some((uuid, at));
        cx.notify();
    }

    fn move_app(&mut self, uuid: &str, dir: Direction, cx: &mut Context<Self>) {
        self.menu = None;
        if let Some(order) = moved_order(&self.apps, uuid, dir) {
            if self.list_call("apps.reorder", json!({ "uuids": order }), cx) {
                // Seen right away; the reload after the answer settles it.
                self.apps.sort_by_key(|a| order.iter().position(|u| *u == a.uuid));
            }
        }
        cx.notify();
    }

    fn delete(&mut self, uuid: String, cx: &mut Context<Self>) {
        let name = self.app(&uuid).map(|a| a.name.clone()).unwrap_or_default();
        self.done_toast = Some(format!("{name} deleted"));
        if self.list_call("apps.delete", json!({ "uuid": uuid }), cx) {
            self.ask = None;
        } else {
            self.done_toast = None;
        }
        cx.notify();
    }

    /// The test switches, once the list is in.
    fn apply_test_switches(&mut self, cx: &mut Context<Self>) {
        let pick = |apps: &[AppEntry], v: &str| -> Option<String> {
            match v.parse::<usize>() {
                Ok(n) if n >= 1 => apps.get(n - 1).map(|a| a.uuid.clone()),
                _ => apps.iter().find(|a| a.uuid == v).map(|a| a.uuid.clone()),
            }
        };
        if let Some(v) = self.test_select.take() {
            self.sel = pick(&self.apps, &v).or(self.sel.take());
        }
        if self.test_confirm {
            self.test_confirm = false;
            if let Some(uuid) = self.selected_uuid() {
                self.ask = Some((uuid, Spot::PlayBar));
            }
        }
        if self.test_menu {
            self.test_menu = false;
            if let Some(uuid) = self.selected_uuid() {
                let index = self.apps.iter().position(|a| a.uuid == uuid).unwrap_or(0);
                // Over the row, as a right-click there would.
                let y = 40. + 48. + 52. + LIST_PAD_TOP + GROUP_H + ROW_H * index as f32 + 24.;
                self.menu = Some((uuid, Spot::Point(point(px(150.), px(y)))));
            }
        }
        if let Some(v) = self.test_edit.take() {
            // Needs a window for the inputs: on the next render.
            self.pending_test_edit = Some(v);
        }
        cx.notify();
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
                        this.sel = keep_selection(&this.apps, this.sel.as_deref());
                        if let Some((uuid, _)) = &this.ask {
                            if !this.apps.iter().any(|a| &a.uuid == uuid) {
                                this.ask = None;
                            }
                        }
                        this.apply_test_switches(cx);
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
                let done = this.done_toast.take();
                match &result {
                    Err(e) => {
                        log_error(cmd, e);
                        this.show_toast(error_text(&e.code).to_owned(), false, cx);
                    }
                    Ok(_) => {
                        if let Some(text) = done {
                            this.show_toast(text, true, cx);
                        }
                    }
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


    fn open_editor(&mut self, form: EditForm, window: &mut Window, cx: &mut Context<Self>) {
        self.close_floating();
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
            (Ok(uuid), Ok(())) => {
                if current.is_some() {
                    self.editor = None;
                    if let Some(uuid) = uuid {
                        self.sel = Some(uuid);
                    }
                    self.show_toast(SAVED.to_owned(), true, cx);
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

    fn render_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let detail = self.detail();
        let f = self.filter_text(cx);
        let shown: Vec<AppEntry> = filtered(&self.apps, &f).into_iter().cloned().collect();
        let mut items: Vec<AnyElement> = Vec::new();
        let mut heights: Vec<f32> = Vec::new();
        let mut pill: Option<f32> = None;
        items.push(
            group_header(
                "grp-apps",
                ALL_APPS,
                self.apps.len(),
                self.list_open,
                false,
                cx.listener(|t, _, _, cx| {
                    t.list_open = !t.list_open;
                    cx.notify();
                }),
                window,
                cx,
            )
            .into_any_element(),
        );
        heights.push(GROUP_H);
        if self.list_open {
            for app in &shown {
                let selected = matches!(&detail, Detail::View(u) | Detail::Edit(u) if *u == app.uuid);
                if selected {
                    pill = Some(row_top(&heights, heights.len()));
                }
                let (uuid, menu_uuid) = (app.uuid.clone(), app.uuid.clone());
                items.push(
                    ListRow {
                        id: SharedString::from(format!("app-row-{}", app.uuid)).into(),
                        lead: Lead::Custom(cover_el(app, self.covers.get(&app.uuid), (26., 26.), 6., false)),
                        name: app.name.clone().into(),
                        meta: app.system.then(|| tag(SYSTEM_CHIP).into_any_element()),
                        selected,
                        dim: !self.connected,
                        look: RowLook::Normal,
                    }
                    .render(window, cx)
                    .on_click(cx.listener(move |t, _, _, cx| t.select(uuid.clone(), cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                            // As in Explorer: the row under the pointer is selected first.
                            t.select(menu_uuid.clone(), cx);
                            t.open_menu(menu_uuid.clone(), Spot::Point(e.position), cx)
                        }),
                    )
                    .into_any_element(),
                );
                heights.push(ROW_H);
            }
            if detail == Detail::New {
                pill = Some(row_top(&heights, heights.len()));
                let blank = AppEntry {
                    uuid: String::new(),
                    name: NEW_APP.into(),
                    cmd: String::new(),
                    working_dir: String::new(),
                    has_cover: false,
                    system: false,
                };
                items.push(
                    ListRow {
                        id: "app-row-new".into(),
                        lead: Lead::Custom(cover_el(&blank, None, (26., 26.), 6., false)),
                        name: NEW_APP.into(),
                        meta: None,
                        selected: true,
                        dim: false,
                        look: RowLook::Normal,
                    }
                    .render(window, cx)
                    .into_any_element(),
                );
                heights.push(ROW_H);
            }
            if shown.is_empty() && !self.apps.is_empty() {
                items.push(
                    div()
                        .px(px(12.))
                        .py(px(10.))
                        .text_size(px(12.5))
                        .text_color(Theme::TEXT_DIM)
                        .child(format!("{NO_MATCH} \u{201c}{}\u{201d}", f.trim()))
                        .into_any_element(),
                );
            }
        }
        let focused = self.filter.read(cx).focus_handle(cx).is_focused(window);
        let head = filter_frame(focused)
            .id("app-filter")
            .cursor_text()
            .on_click(cx.listener(|t, _, w, cx| t.focus_filter(w, cx)))
            .child(div().flex_1().min_w_0().child(Input::new(&self.filter).appearance(false)));
        let pill = sel_pill("app-pill", pill, window, cx);
        let body = div().id("app-list").flex_1().min_h_0().overflow_y_scroll().child(
            div()
                .relative()
                .flex()
                .flex_col()
                .pt(px(LIST_PAD_TOP))
                .px(px(8.))
                .pb(px(12.))
                .children(pill)
                .children(items),
        );
        let foot = add_button("app-add", ADD_APP, cx.listener(|t, _, w, cx| t.add(w, cx)), window, cx);
        list_column(head, body, Some(foot.into_any_element())).into_any_element()
    }

    fn render_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (uuid, Spot::Point(p)) = self.menu.clone()? else {
            return None;
        };
        let m = menu_presence("app-menu", true, window, cx);
        let index = self.apps.iter().position(|a| a.uuid == uuid)?;
        let app = self.apps[index].clone();
        let actions = menu_actions(&self.apps, index);
        let live = !m.closing && self.connected && !self.busy;
        let has = |a: MenuAction| actions.contains(&a);
        let (u1, u2, u3, u4) = (uuid.clone(), uuid.clone(), uuid.clone(), uuid.clone());
        let panel = menu("app-menu-panel", m)
            .on_mouse_down_out(cx.listener(|t, _, _, cx| {
                t.menu = None;
                t.menu_closed = Some(Instant::now());
                cx.notify();
            }))
            .child(menu_head(&app.name))
            .child(
                mi("am-edit", Icon::Edit, EDIT, Some(RENAME_KEYS), cx.listener(move |t, _, w, cx| {
                    t.menu = None;
                    t.edit(&u1, w, cx);
                }))
                .enabled(live && has(MenuAction::Edit)),
            )
            .child(
                mi("am-up", Icon::ArrowUp, MOVE_UP, None, cx.listener(move |t, _, _, cx| t.move_app(&u2, Direction::Up, cx)))
                    .enabled(live && has(MenuAction::MoveUp)),
            )
            .child(
                mi("am-down", Icon::ArrowDown, MOVE_DOWN, None, cx.listener(move |t, _, _, cx| t.move_app(&u3, Direction::Down, cx)))
                    .enabled(live && has(MenuAction::MoveDown)),
            )
            .child(menu_sep())
            .child(
                mi("am-delete", Icon::Delete, DELETE, Some(DELETE_KEYS), cx.listener(move |t, _, _, cx| {
                    let at = match &t.menu {
                        Some((_, s)) => *s,
                        None => Spot::PlayBar,
                    };
                    t.menu = None;
                    t.ask_delete(u4.clone(), at, cx);
                }))
                .danger()
                .enabled(live && !app.system),
            );
        Some(at_point(p, panel.into_any_element()))
    }

    fn render_ask(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (uuid, _) = self.ask.clone()?;
        let m = menu_presence("app-ask", true, window, cx);
        let name = self.app(&uuid).map(|a| a.name.clone()).unwrap_or_default();
        let del = uuid.clone();
        Some(
            confirm(
                "app-ask-panel",
                delete_confirm(&name),
                DELETE_BODY,
                DELETE,
                self.connected && !self.busy,
                m,
                {
                    let me = cx.weak_entity();
                    move |_, cx| {
                        me.update(cx, |t, cx| {
                            t.ask = None;
                            cx.notify();
                        })
                        .ok();
                    }
                },
                {
                    let me = cx.weak_entity();
                    move |_, cx| {
                        me.update(cx, |t, cx| t.delete(del.clone(), cx)).ok();
                    }
                },
                cx.listener(|t, _, _, cx| {
                    t.ask = None;
                    t.ask_closed = Some(Instant::now());
                    cx.notify();
                }),
                window,
                cx,
            )
            .into_any_element(),
        )
    }

    fn render_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = (f32::from(window.viewport_size().width) - LIST_W).max(320.);
        let detail = self.detail();
        let content = match &detail {
            Detail::Empty => self.render_empty(cx),
            Detail::New => self.render_app(None, width, window, cx),
            Detail::View(u) | Detail::Edit(u) => match self.app(u).cloned() {
                Some(app) => self.render_app(Some(app), width, window, cx),
                None => self.render_empty(cx),
            },
        };
        let key = match &detail {
            Detail::Empty => "empty".to_owned(),
            Detail::New => "new".to_owned(),
            Detail::View(u) | Detail::Edit(u) => u.clone(),
        };
        div()
            .id(SharedString::from(format!("app-detail-{key}")))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(content)
            .into_any_element()
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.loaded {
            return if self.connected {
                centered_state(StateLead::Loading(1), crate::settings::LOADING, None, None)
            } else {
                centered_state(
                    StateLead::Glyph(Icon::CloudOff, Theme::TEXT_DIM),
                    crate::settings::NOT_CONNECTED,
                    None,
                    None,
                )
            }
            .size_full()
            .into_any_element();
        }
        centered_state(
            StateLead::Glyph(Icon::Apps, Theme::TEXT_DIM),
            EMPTY_LIST,
            None,
            Some(
                btn("add-app-empty", ADD_APP, cx.listener(|t, _, w, cx| t.add(w, cx)))
                    .icon(Icon::Add)
                    .enabled(self.connected)
                    .into_any_element(),
            ),
        )
        .size_full()
        .into_any_element()
    }

    /// An app's page (`None`: the new app's form).
    fn render_app(
        &mut self,
        app: Option<AppEntry>,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editing = self.editor.is_some() && matches!(self.detail(), Detail::Edit(_) | Detail::New);
        let shown = app.clone().unwrap_or_else(|| AppEntry {
            uuid: String::new(),
            name: NEW_APP.into(),
            cmd: String::new(),
            working_dir: String::new(),
            has_cover: false,
            system: false,
        });
        let preview = self.editor.as_ref().and_then(|e| e.cover_preview.clone());
        let image = preview.clone().or_else(|| self.covers.get(&shown.uuid).cloned());
        let title: SharedString = match (&app, &self.editor) {
            (None, Some(e)) => {
                let typed = e.name.read(cx).value().trim().to_string();
                if typed.is_empty() { NEW_APP.into() } else { typed.into() }
            }
            _ => shown.name.clone().into(),
        };
        let eb: AnyElement = if app.is_none() {
            crate::library::eyebrow(None, "New app", Ink::Acc).into_any_element()
        } else if shown.system {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(tag(SYSTEM_CHIP))
                .child(crate::library::caps_label("Built-in app", 11., FontWeight::BOLD, Theme::TEXT_DIM))
                .into_any_element()
        } else {
            crate::library::eyebrow(None, "App", Ink::Dim).into_any_element()
        };
        let sub = if app.is_none() {
            NEW_SUB
        } else if shown.system {
            SYSTEM_SUB
        } else {
            APP_SUB
        };
        let (glow, glow_w) = art::hero_glow(Tone::Accent, width);
        let hero = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(HERO_H))
            .overflow_hidden()
            .bg(linear_gradient(180., linear_color_stop(Theme::BG, 0.), linear_color_stop(Theme::SURFACE, 1.)))
            .border_b_1()
            .border_color(Theme::LINE)
            .child(img(glow).absolute().top_0().left_0().w(px(glow_w)).h(px(HERO_H)))
            .child(
                div()
                    .absolute()
                    .left(px(40.))
                    .top(px(28.))
                    .rounded(px(10.))
                    .shadow(vec![BoxShadow {
                        color: Hsla::from(Theme::SHADOW),
                        offset: point(px(0.), px(18.)),
                        blur_radius: px(40.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child(cover_el(&shown, image.as_ref(), CAPSULE, 10., true)),
            )
            .child(
                div()
                    .relative()
                    .pt(px(40.))
                    .pl(px(40. + CAPSULE.0 + 24.))
                    .pr(px(40.))
                    .child(eb)
                    .child(crate::library::hero_title(title))
                    .child(crate::library::hero_sub(vec![(sub.into(), false)])),
            );

        // Play bar.
        let can_edit = app.as_ref().is_some_and(AppEntry::can_edit) && self.connected;
        let edit_uuid = shown.uuid.clone();
        let ask_uuid = shown.uuid.clone();
        let ask_here = self.ask.as_ref().is_some_and(|(u, s)| *u == shown.uuid && *s == Spot::PlayBar);
        let ask = if ask_here { self.render_ask(window, cx) } else { None };
        let cover_kind = if image.is_some() {
            "Image"
        } else if shown.system {
            "Built-in"
        } else {
            "Letter tile"
        };
        let bar = play_bar()
            .child(
                play("app-edit", EDIT_APP, Icon::Edit, cx.listener(move |t, _, w, cx| t.edit(&edit_uuid, w, cx)))
                    .enabled(can_edit && !editing)
                    .tip("Edit the name, the command and the cover", Some(RENAME_KEYS)),
            )
            .child(div().w(px(8.)))
            .child(
                div()
                    .relative()
                    .child(
                        btn("app-delete", DELETE, cx.listener(move |t, _, _, cx| t.ask_delete(ask_uuid.clone(), Spot::PlayBar, cx)))
                            .icon(Icon::Delete)
                            .kind(BtnKind::Danger)
                            .large()
                            .enabled(can_edit && !editing && !self.busy),
                    )
                    .children(ask.map(|el| below_left(el).into_any_element())),
            )
            .child(stats(vec![
                stat("Type", if shown.system { "System" } else { "Custom" }, false),
                stat("Cover", cover_kind, image.is_none()),
            ]));

        let card_el = if editing {
            self.render_form(&shown, image.as_ref(), window, cx)
        } else {
            self.render_launch(&shown, image.as_ref())
        };
        let body = div()
            .w_full()
            .max_w(px(crate::library::CONTENT_MAX))
            .pt(px(24.))
            .pr(px(24.))
            .pb(px(32.))
            .pl(px(40.))
            .child(crate::library::section(sh(LAUNCH, None, None), card_el));
        let key = if app.is_none() { "new".to_owned() } else { shown.uuid.clone() };
        div()
            .flex()
            .flex_col()
            .child(hero)
            .child(bar)
            .child(rise(SharedString::from(format!("app-body-{key}")), 0, body))
            .into_any_element()
    }

    /// The Launch card of an app on view.
    fn render_launch(&self, app: &AppEntry, image: Option<&Arc<Image>>) -> AnyElement {
        let value = |text: &str, empty: &'static str| -> AnyElement {
            if text.is_empty() {
                div().text_color(Theme::TEXT_DIM).child(empty).into_any_element()
            } else {
                crate::library::mono(text.to_owned()).into_any_element()
            }
        };
        let cover_note = if image.is_some() {
            "Image set"
        } else if app.system {
            "Built-in icon"
        } else {
            "Letter tile, no image set"
        };
        card()
            .child(form_row(true, COMMAND_LABEL, None, value(&app.cmd, MANAGED)))
            .child(form_row(false, WORKING_DIR_LABEL, None, value(&app.working_dir, SAME_AS_COMMAND)))
            .child(form_row(
                false,
                COVER_LABEL,
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(cover_el(app, image, (28., 28.), 6., false))
                    .child(div().text_color(Theme::TEXT_DIM).child(cover_note))
                    .into_any_element(),
            ))
            .into_any_element()
    }

    /// The Launch card as the edit form.
    fn render_form(
        &self,
        app: &AppEntry,
        image: Option<&Arc<Image>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(editor) = &self.editor else {
            return div().into_any_element();
        };
        let name_error = editor
            .name_touched
            .then(|| name_error(editor.name.read(cx).value().as_ref()))
            .flatten();
        let input = |state: &Entity<InputState>, mono: bool, invalid: bool, cx: &App| {
            let focused = state.read(cx).focus_handle(cx).is_focused(window);
            field(focused, invalid)
                .flex_1()
                .when(mono, |d| d.font_family(Theme::FONT_MONO).text_size(px(12.5)))
                .child(div().flex_1().min_w_0().child(Input::new(state).appearance(false)))
        };
        let message = editor.error.or(name_error);
        card()
            .child(form_row(true, NAME_LABEL, None, input(&editor.name, false, name_error.is_some(), cx).into_any_element()))
            .child(form_row(
                false,
                COMMAND_LABEL,
                Some("Path or URL"),
                div()
                    .flex()
                    .flex_1()
                    .gap(px(8.))
                    .child(input(&editor.cmd, true, false, cx))
                    .child(btn("app-browse-cmd", BROWSE, cx.listener(|t, _, w, cx| t.browse(BrowseTarget::Command, w, cx))))
                    .into_any_element(),
            ))
            .child(form_row(
                false,
                WORKING_DIR_LABEL,
                Some("Optional"),
                div()
                    .flex()
                    .flex_1()
                    .gap(px(8.))
                    .child(input(&editor.working_dir, true, false, cx))
                    .child(btn("app-browse-dir", BROWSE, cx.listener(|t, _, w, cx| t.browse(BrowseTarget::Folder, w, cx))))
                    .into_any_element(),
            ))
            .child(form_row(
                false,
                COVER_LABEL,
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(cover_el(app, image, (40., 40.), 8., false))
                    .child(btn("app-cover", CHOOSE_IMAGE, cx.listener(|t, _, _, cx| t.choose_cover(cx))).icon(Icon::Image))
                    .into_any_element(),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(12.))
                    .px(px(16.))
                    .border_t_1()
                    .border_color(Theme::LINE)
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(13.))
                            .when_some(message, |d, m| {
                                d.child(icon(Icon::Warning, px(16.), Theme::WARNING))
                                    .child(div().min_w_0().truncate().child(m))
                            }),
                    )
                    .child(btn("app-cancel", CANCEL, cx.listener(|t, _, _, cx| t.close_editor(cx))).kind(BtnKind::Ghost))
                    .child(
                        btn("app-save", SAVE, cx.listener(|t, _, _, cx| t.save(cx)))
                            .kind(BtnKind::Primary)
                            .icon(Icon::Tick)
                            .enabled(self.can_save(cx)),
                    ),
            )
            .into_any_element()
    }
}

impl Render for AppsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(v) = self.pending_test_edit.take() {
            if v == "new" {
                self.add(window, cx);
            } else {
                let uuid = match v.parse::<usize>() {
                    Ok(n) if n >= 1 => self.apps.get(n - 1).map(|a| a.uuid.clone()),
                    _ => Some(v),
                };
                if let Some(uuid) = uuid {
                    self.edit(&uuid, window, cx);
                }
            }
        }
        let list = self.render_list(window, cx);
        let detail = self.render_detail(window, cx);
        let menu = self.render_menu(window, cx);
        let ask_at_point = match self.ask {
            Some((_, Spot::Point(p))) => self.render_ask(window, cx).map(|el| at_point(p, el)),
            _ => None,
        };
        div()
            .id("apps-page")
            .relative()
            .flex()
            .size_full()
            .child(list)
            .child(detail)
            .children(menu)
            .children(ask_at_point)
            .children(self.toast.as_ref().map(|(t, ok, _)| toast(t.clone(), *ok).bottom(px(12.))))
    }
}

/// A Launch card row (`.formrow`): the key (600 13, a dim note under it) in a 160 px column,
/// the value; a line above unless it's the first.
fn form_row(first: bool, key: &str, note: Option<&str>, value: AnyElement) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .py(px(12.))
        .px(px(16.))
        .when(!first, |d| d.border_t_1().border_color(Theme::LINE))
        .text_size(px(13.))
        .child(
            div()
                .flex_none()
                .w(px(KEY_W))
                .font_weight(FontWeight::SEMIBOLD)
                .child(key.to_owned())
                .when_some(note, |d, n| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(Theme::TEXT_DIM)
                            .child(n.to_owned()),
                    )
                }),
        )
        .child(div().flex().flex_1().min_w_0().overflow_hidden().child(value))
}

/// The look of an app's cover without an image: a system app's glyph on its gradient, or a
/// plain app's letters on one picked from its name.
fn cover_kind(app: &AppEntry) -> (Cover, Option<Icon>) {
    let name = app.name.to_lowercase();
    if app.system {
        if name.contains("desktop") {
            (Cover::Desk, Some(Icon::Desktop))
        } else if name.contains("input") {
            (Cover::Remote, Some(Icon::Keyboard))
        } else if name.contains("monitor") {
            (Cover::Remote, Some(Icon::Monitor))
        } else {
            (Cover::Desk, Some(Icon::Apps))
        }
    } else if name.contains("steam") {
        (Cover::Signal, Some(Icon::Esports))
    } else {
        (Cover::for_name(&app.name), None)
    }
}

/// An app's cover (`.cover`), `size` wide and high: its image, or its gradient with a glyph
/// or its letters. `sheen` adds the capsule's top light.
fn cover_el(app: &AppEntry, image: Option<&Arc<Image>>, size: (f32, f32), radius: f32, sheen: bool) -> AnyElement {
    let (w, h) = size;
    // gpui clips children to a plain rectangle: the images take the radius themselves, and
    // the hairline border goes on top of them so it shows on any cover.
    let edge = div()
        .absolute()
        .top_0()
        .left_0()
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .border_1()
        .border_color(Theme::LINE2);
    let base = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .overflow_hidden()
        // The hero capsule floats, as the mockup's `box-shadow: 0 18px 40px`.
        .when(sheen, |d| d.shadow(vec![crate::library::float_shadow()]));
    if let Some(image) = image {
        return base
            .child(img(image.clone()).absolute().top_0().left_0().w(px(w)).h(px(h)).rounded(px(radius)).object_fit(ObjectFit::Cover))
            .child(edge)
            .into_any_element();
    }
    let (c, glyph) = cover_kind(app);
    let side = w.min(h);
    let base = base.child(
        img(art::cover(c, sheen))
            .absolute()
            .top_0()
            .left_0()
            .w(px(w))
            .h(px(h))
            .rounded(px(radius))
            .object_fit(ObjectFit::Fill),
    );
    match glyph {
        Some(g) => base.child(icon(g, px(side * 0.55), c.ink())),
        None => base.child(
            div()
                .relative()
                .font_family(Theme::FONT_DISPLAY)
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_size(px((side * 0.38).max(10.)))
                .text_color(c.ink())
                .child(initials(&app.name)),
        ),
    }
    .child(edge)
    .into_any_element()
}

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

fn log_error(cmd: &str, e: &ErrorBody) {
    eprintln!("{cmd}: {}: {}", e.code, e.message);
}
