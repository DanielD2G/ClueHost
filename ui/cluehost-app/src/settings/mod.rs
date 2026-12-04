//! Settings pages (Video, Display, Input, Audio, Advanced), rendered from the schema the
//! host serves over `settings.schema`. One [`SettingsView`] per schema section. The Shell
//! fetches the schema once per connection and hands it to every view ([`SettingsView::
//! set_schema`]); each view then reads its values with `settings.get`, saves with
//! `settings.set` and reloads on `settings.changed`, keeping its unsaved edits.

pub mod model;
pub mod schema;

use crate::form::{
    number_input, number_row, select_row, text_input, text_row, toggle_row, OpenSelect, RowText,
    AUTOMATIC,
};
use crate::motion::{self, child_id, ease_to, fade, rise, shown_bar};
use crate::theme::Theme;
use crate::widgets::{
    alert, button, caret, centered_state, group_rows, icon, row_corners, section_header,
    soft_shadow, Icon, Kind, Size, StateLead,
};
use cluehost_client::{ClientHandle, SLOW_CALL_TIMEOUT};
use cluehost_proto::ErrorBody;
use gpui::component::input::{InputEvent, InputState};
use gpui::prelude::*;
use gpui::{div, px, AnyElement, Context, Entity, SharedString, Subscription, Window};
use model::{is_on, values_from_get, SettingsModel};
use schema::{parse_schema, Field, FieldKind, Schema, SchemaGroup, SchemaSection};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

pub const LOADING: &str = "Loading…";
pub const UNSUPPORTED: &str = "This host doesn't support settings yet. Update ClueHost.";
pub const LOAD_FAILED: &str = "Couldn't load the settings.";
pub const DEVICES_FAILED: &str = "Couldn't list devices.";
pub const DISCARD: &str = "Discard";
pub const SAVE: &str = "Save";
pub const SEARCH_PLACEHOLDER: &str = "Search settings";
pub const NO_MATCHES: &str = "No settings match your search.";
/// The empty value of an audio device: the host uses Windows' default device.
pub const DEFAULT_DEVICE: &str = "Default";
pub const NOT_CONNECTED: &str = "Not connected to the host.";

/// The label of a device row's empty value: the virtual sink is picked by the host when
/// empty, every other audio device falls back to Windows' default.
pub fn empty_sink_label(key: &str) -> &'static str {
    if key == "virtual_sink" {
        AUTOMATIC
    } else {
        DEFAULT_DEVICE
    }
}

/// How long the save result stays in the bar.
const RESULT_FOR: Duration = Duration::from_secs(4);

/// Test-only (with `CLUEHOST_PIPE` set): `key=value`, applied as an edit once the values are
/// in, by the view whose section has the key. For the dirty-bar capture without input.
const TEST_EDIT_ENV: &str = "CLUEHOST_TEST_SETTINGS_EDIT";

/// Test-only (with `CLUEHOST_PIPE` set): the key of a select to open once the values are in,
/// by the view whose section has it. For the open-menu capture without input.
const TEST_OPEN_ENV: &str = "CLUEHOST_TEST_OPEN_SELECT";

/// What the Shell got from `settings.schema` on this connection.
#[derive(Debug, Clone)]
pub enum SchemaLoad {
    Ready(Rc<Schema>),
    /// The host predates the settings commands (`unknown_command`).
    Unsupported,
    Failed,
}

impl SchemaLoad {
    pub fn from_result(result: Result<Value, ErrorBody>) -> Self {
        match result {
            Ok(v) => match parse_schema(&v) {
                Ok(schema) => SchemaLoad::Ready(Rc::new(schema)),
                Err(e) => {
                    eprintln!("settings.schema: {e}");
                    SchemaLoad::Failed
                }
            },
            Err(e) if e.code == "unknown_command" => SchemaLoad::Unsupported,
            Err(e) => {
                eprintln!("settings.schema: {}: {}", e.code, e.message);
                SchemaLoad::Failed
            }
        }
    }
}

/// A device list for the picker rows.
#[derive(Debug, Clone, PartialEq)]
enum Devices {
    Loading,
    /// `(id, name)` pairs.
    Ready(Vec<(String, String)>),
    Failed,
}

/// Matches a field against the settings search: every word of the query must appear in the
/// label or the key, ignoring case. An empty query matches everything.
pub fn field_matches(field: &Field, query: &str) -> bool {
    let label = field.label.to_lowercase();
    let key = field.key.to_lowercase();
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .all(|word| label.contains(&word) || key.contains(&word))
}

/// The fields of `group` that match `query` (see [`field_matches`]).
pub fn filter_fields<'a>(group: &'a SchemaGroup, query: &str) -> Vec<&'a Field> {
    group
        .fields
        .iter()
        .filter(|f| field_matches(f, query))
        .collect()
}

/// How many fields of `section` the search shows: those that match `query` and that
/// `visible` lets through. The header search runs this over every tab.
pub fn count_matches(
    section: &SchemaSection,
    query: &str,
    visible: impl Fn(&Field) -> bool,
) -> usize {
    section
        .groups
        .iter()
        .flat_map(|g| filter_fields(g, query))
        .filter(|f| visible(f))
        .count()
}

/// Why a tab shows a centered state instead of its fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocker {
    NotConnected,
    /// Loading the schema (0) or the values (1): the lit segments of the progress.
    Loading(usize),
    Problem(&'static str),
}

impl Blocker {
    pub fn render(self) -> gpui::Div {
        let (lead, text) = match self {
            Blocker::NotConnected => (
                StateLead::Glyph(Icon::CloudOff, Theme::TEXT_DIM),
                NOT_CONNECTED,
            ),
            Blocker::Loading(done) => (StateLead::Loading(done), LOADING),
            Blocker::Problem(text) => (StateLead::Glyph(Icon::Warning, Theme::WARNING), text),
        };
        centered_state(lead, text, None, None)
    }
}

/// What a search with no hits shows: "no matches" (None) when some tab could search, else
/// why none could: still loading if any tab is, otherwise the first tab's reason.
pub fn empty_search_state(blockers: &[Option<Blocker>]) -> Option<Blocker> {
    if blockers.iter().any(Option::is_none) {
        return None;
    }
    blockers
        .iter()
        .flatten()
        .find(|b| matches!(b, Blocker::Loading(_)))
        .or_else(|| blockers.iter().flatten().next())
        .copied()
}

/// The groups that start collapsed on a page: on Advanced, every one but the first.
pub fn initially_collapsed(section: &SchemaSection) -> HashSet<String> {
    if section.id != "advanced" {
        return HashSet::new();
    }
    section
        .groups
        .iter()
        .skip(1)
        .map(|g| g.id.clone())
        .collect()
}

/// A select's options, plus the current value when it isn't one of them (a hand-edited
/// `sunshine.conf`), shown as "Custom: 7" so it is neither dropped nor mistaken for another.
pub fn select_options(options: &[(String, String)], current: &str) -> Vec<(String, String)> {
    let mut out = options.to_vec();
    if !current.is_empty() && !options.iter().any(|(v, _)| v == current) {
        out.push((current.to_string(), format!("Custom: {current}")));
    }
    out
}

/// A device picker's options: the empty "host picks" entry, the listed devices, and the
/// current value when it isn't listed (a device that isn't connected right now).
pub fn device_options(
    empty_label: &str,
    devices: &[(String, String)],
    current: &str,
) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), empty_label.to_string())];
    out.extend(devices.iter().filter(|(id, _)| !id.is_empty()).cloned());
    if !current.is_empty() && !out.iter().any(|(v, _)| v == current) {
        out.push((current.to_string(), current.to_string()));
    }
    out
}

/// `(id, name)` pairs from a `devices.*` list; entries without an id are skipped and a
/// missing name falls back to the id.
pub fn parse_devices(list: Option<&Value>) -> Option<Vec<(String, String)>> {
    let items = list?.as_array()?;
    Some(
        items
            .iter()
            .filter_map(|d| {
                let id = d.get("id")?.as_str()?.to_string();
                let name = d
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|n| !n.is_empty())
                    .unwrap_or(&id)
                    .to_string();
                Some((id, name))
            })
            .collect(),
    )
}

/// Whether a `settings.changed` event touches `section`. Without a readable key list, it
/// might, so the page reloads.
pub fn changed_touches(data: &Value, section: &SchemaSection) -> bool {
    let Some(keys) = data.get("keys").and_then(Value::as_array) else {
        return true;
    };
    keys.iter().filter_map(Value::as_str).any(|k| {
        section
            .groups
            .iter()
            .flat_map(|g| g.fields.iter())
            .any(|f| f.key == k)
    })
}

/// The test edit for `section`, from `key=value`.
fn test_edit_for(raw: &str, section: &SchemaSection) -> Option<(String, String)> {
    let (key, value) = raw.split_once('=')?;
    section
        .groups
        .iter()
        .flat_map(|g| g.fields.iter())
        .any(|f| f.key == key)
        .then(|| (key.to_string(), value.to_string()))
}

fn section_has(section: &SchemaSection, pick: impl Fn(&FieldKind) -> bool) -> bool {
    section
        .groups
        .iter()
        .flat_map(|g| g.fields.iter())
        .any(|f| pick(&f.kind))
}

pub struct SettingsView {
    client: ClientHandle,
    section_id: &'static str,
    connected: bool,
    selected: bool,
    /// `None` until the Shell hands over this connection's schema.
    schema: Option<SchemaLoad>,
    model: Option<SettingsModel>,
    values_loaded: bool,
    values_failed: bool,
    /// Drops stale `settings.get`, `settings.set` and `devices.*` answers (across reconnects too).
    get_generation: u64,
    save_generation: u64,
    device_generation: u64,
    result_generation: u64,
    displays: Devices,
    adapters: Devices,
    sinks: Devices,
    inputs: HashMap<String, Entity<InputState>>,
    open: OpenSelect,
    /// The settings search (from the page header): every word must match.
    query: String,
    /// The tab's name, before a group's in search results.
    tab_title: &'static str,
    collapsed: HashSet<String>,
    test_edit: Option<String>,
    test_open: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(
        client: ClientHandle,
        section_id: &'static str,
        tab_title: &'static str,
        _cx: &mut Context<Self>,
    ) -> Self {
        let test_edit = std::env::var_os("CLUEHOST_PIPE")
            .and_then(|_| std::env::var(TEST_EDIT_ENV).ok())
            .filter(|v| !v.is_empty());
        SettingsView {
            client,
            section_id,
            connected: false,
            selected: false,
            schema: None,
            model: None,
            values_loaded: false,
            values_failed: false,
            get_generation: 0,
            save_generation: 0,
            device_generation: 0,
            result_generation: 0,
            displays: Devices::Loading,
            adapters: Devices::Loading,
            sinks: Devices::Loading,
            inputs: HashMap::new(),
            open: OpenSelect::default(),
            query: String::new(),
            tab_title,
            collapsed: HashSet::new(),
            test_edit,
            test_open: std::env::var_os("CLUEHOST_PIPE")
                .and_then(|_| std::env::var(TEST_OPEN_ENV).ok())
                .filter(|v| !v.is_empty()),
            _subscriptions: Vec::new(),
        }
    }

    fn section(&self) -> Option<&SchemaSection> {
        match &self.schema {
            Some(SchemaLoad::Ready(schema)) => schema.section(self.section_id),
            _ => None,
        }
    }

    /// Pipe connection changes. Unsaved edits survive a disconnect; Save waits for the host.
    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        self.connected = connected;
        if let Some(model) = &mut self.model {
            model.set_connected(connected);
        }
        if !connected {
            self.open.close_all();
            // Late answers from this connection settle nothing.
            self.get_generation += 1;
            self.save_generation += 1;
            self.device_generation += 1;
        }
        cx.notify();
    }

    /// The page is shown (or hidden). Device lists load each time it opens.
    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        let opened = selected && !self.selected;
        self.selected = selected;
        if !selected {
            self.open.close_all();
        }
        if opened {
            self.refresh_devices(cx);
        }
    }

    /// The settings search query, shared by every tab (see [`field_matches`]).
    pub fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        if self.query != query {
            self.query = query;
            self.open.close_all();
            cx.notify();
        }
    }

    /// Why this tab can't show its fields right now, if it can't.
    pub fn blocker(&self) -> Option<Blocker> {
        match &self.schema {
            None if !self.connected => return Some(Blocker::NotConnected),
            None => return Some(Blocker::Loading(0)),
            Some(SchemaLoad::Unsupported) => return Some(Blocker::Problem(UNSUPPORTED)),
            Some(SchemaLoad::Failed) => return Some(Blocker::Problem(LOAD_FAILED)),
            Some(SchemaLoad::Ready(schema)) => {
                if schema.section(self.section_id).is_none() {
                    return Some(Blocker::Problem(LOAD_FAILED));
                }
            }
        }
        if self.values_loaded {
            None
        } else if self.values_failed {
            Some(Blocker::Problem(LOAD_FAILED))
        } else {
            Some(Blocker::Loading(1))
        }
    }

    /// How many fields of this tab the search shows (0 until its values are in).
    pub fn search_hits(&self, _cx: &gpui::App) -> usize {
        let (Some(section), Some(model)) = (self.section(), self.model.as_ref()) else {
            return 0;
        };
        if !self.values_loaded {
            return 0;
        }
        count_matches(section, &self.query, |f| model.visible(f))
    }

    /// This connection's `settings.schema`. A new schema equal to the old one keeps the page
    /// (and its edits) as is; a different one carries the edits of keys it still has.
    pub fn set_schema(&mut self, load: SchemaLoad, cx: &mut Context<Self>) {
        if let SchemaLoad::Ready(schema) = &load {
            let same = self.model.as_ref().is_some_and(|m| m.schema() == &**schema);
            if !same {
                let mut model = SettingsModel::new((**schema).clone());
                model.set_connected(self.connected);
                if let Some(old) = self.model.take() {
                    for f in old.schema().fields() {
                        if old.is_edited(&f.key) && schema.field(&f.key).is_some() {
                            model.edit(&f.key, old.value(&f.key).to_string());
                        }
                    }
                }
                self.model = Some(model);
                self.values_loaded = false;
                self.inputs.clear();
                self._subscriptions.clear();
                self.collapsed = schema
                    .section(self.section_id)
                    .map(initially_collapsed)
                    .unwrap_or_default();
            }
            self.schema = Some(load);
            self.refresh_values(cx);
            if self.selected {
                self.refresh_devices(cx);
            }
        } else {
            self.schema = Some(load);
        }
        cx.notify();
    }

    pub fn on_host_event(&mut self, name: &str, data: &Value, cx: &mut Context<Self>) {
        if name != "settings.changed" {
            return;
        }
        if self.section().is_some_and(|s| changed_touches(data, s)) {
            self.refresh_values(cx);
        }
    }

    fn refresh_values(&mut self, cx: &mut Context<Self>) {
        if !self.connected || self.model.is_none() {
            return;
        }
        self.get_generation += 1;
        let generation = self.get_generation;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("settings.get", json!({})).await;
            this.update(cx, |this, cx| {
                if this.get_generation != generation {
                    return;
                }
                match result {
                    Ok(v) => {
                        if let Some(model) = &mut this.model {
                            model.load(values_from_get(&v));
                            this.values_loaded = true;
                            this.values_failed = false;
                        }
                        this.apply_test_edit();
                        this.apply_test_open();
                    }
                    Err(e) => {
                        eprintln!("settings.get: {}: {}", e.code, e.message);
                        this.values_failed = !this.values_loaded;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_test_open(&mut self) {
        let Some(key) = self.test_open.take() else {
            return;
        };
        let has = self.section().is_some_and(|s| {
            s.groups
                .iter()
                .flat_map(|g| g.fields.iter())
                .any(|f| f.key == key)
        });
        if has {
            self.open.open(&key);
        }
    }

    fn apply_test_edit(&mut self) {
        let Some(raw) = self.test_edit.take() else {
            return;
        };
        let edit = self.section().and_then(|s| test_edit_for(&raw, s));
        if let (Some((key, value)), Some(model)) = (edit, &mut self.model) {
            model.edit(&key, value);
        }
    }

    fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let Some(section) = self.section() else {
            return;
        };
        if !self.connected {
            return;
        }
        let wants_displays = section_has(section, |k| {
            matches!(k, FieldKind::DisplayOutput | FieldKind::DisplayAdapter)
        });
        let wants_sinks = section_has(section, |k| matches!(k, FieldKind::AudioSink));
        if !wants_displays && !wants_sinks {
            return;
        }
        self.device_generation += 1;
        let generation = self.device_generation;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            if wants_displays {
                let result = client.call("devices.displays", json!({})).await;
                let (displays, adapters) = match &result {
                    Ok(v) => (
                        parse_devices(v.get("displays")),
                        parse_devices(v.get("adapters")),
                    ),
                    Err(e) => {
                        eprintln!("devices.displays: {}: {}", e.code, e.message);
                        (None, None)
                    }
                };
                let stale = this
                    .update(cx, |this, cx| {
                        if this.device_generation != generation {
                            return true;
                        }
                        this.displays = displays.map_or(Devices::Failed, Devices::Ready);
                        this.adapters = adapters.map_or(Devices::Failed, Devices::Ready);
                        cx.notify();
                        false
                    })
                    .unwrap_or(true);
                if stale {
                    return;
                }
            }
            if wants_sinks {
                let result = client.call("devices.audio_sinks", json!({})).await;
                let sinks = match &result {
                    Ok(v) => parse_devices(v.get("sinks")),
                    Err(e) => {
                        eprintln!("devices.audio_sinks: {}: {}", e.code, e.message);
                        None
                    }
                };
                this.update(cx, |this, cx| {
                    if this.device_generation == generation {
                        this.sinks = sinks.map_or(Devices::Failed, Devices::Ready);
                        cx.notify();
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    fn edit(&mut self, key: &str, value: String, cx: &mut Context<Self>) {
        if let Some(model) = &mut self.model {
            model.edit(key, value);
            cx.notify();
        }
    }

    fn discard(&mut self, cx: &mut Context<Self>) {
        if let Some(model) = &mut self.model {
            model.discard();
            self.open.close_all();
            cx.notify();
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(patch) = self.model.as_mut().and_then(SettingsModel::begin_save) else {
            return;
        };
        self.open.close_all();
        self.save_generation += 1;
        let generation = self.save_generation;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client
                .call_with_timeout("settings.set", patch, SLOW_CALL_TIMEOUT)
                .await;
            this.update(cx, |this, cx| {
                if this.save_generation != generation {
                    return;
                }
                let Some(model) = &mut this.model else {
                    return;
                };
                match result {
                    Ok(v) => {
                        model.on_saved(&v);
                        this.clear_result_later(cx);
                    }
                    Err(e) => {
                        eprintln!("settings.set: {}: {}", e.code, e.message);
                        model.on_save_failed(&e.code, &e.message);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn clear_result_later(&mut self, cx: &mut Context<Self>) {
        self.result_generation += 1;
        let generation = self.result_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESULT_FOR).await;
            this.update(cx, |this, cx| {
                if this.result_generation == generation {
                    if let Some(model) = &mut this.model {
                        model.clear_result();
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The input of a number or text row, made on first use. Typing edits the model.
    fn input(
        &mut self,
        field: &Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(input) = self.inputs.get(&field.key) {
            return input.clone();
        }
        let value = self
            .model
            .as_ref()
            .map_or("", |m| m.value(&field.key))
            .to_string();
        let input = match field.kind {
            FieldKind::Int { min, .. } => {
                number_input(&value, min.is_none_or(|m| m < 0), window, cx)
            }
            _ => text_input(&value, window, cx),
        };
        let key = field.key.clone();
        let sub = cx.subscribe_in(
            &input,
            window,
            move |this, state, event: &InputEvent, _, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    this.edit(&key, text, cx);
                }
                InputEvent::PressEnter { .. } => this.save(cx),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            },
        );
        self._subscriptions.push(sub);
        self.inputs.insert(field.key.clone(), input.clone());
        input
    }

    /// Puts the model's value in every input that shows something else (after a reload, a
    /// discard or a save). Typing keeps them equal, so this only touches outside changes.
    fn sync_inputs(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = &self.model else {
            return;
        };
        for (key, input) in &self.inputs {
            let wanted = model.value(key);
            if input.read(cx).value().as_ref() != wanted {
                let wanted = wanted.to_string();
                input.update(cx, |s, cx| s.set_value(wanted, window, cx));
            }
        }
    }

    fn render_field(
        &mut self,
        field: &Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(model) = &self.model else {
            return div().into_any_element();
        };
        let text = RowText::of(field);
        let current = model.value(&field.key).to_string();
        let edit_error = model.edit_error(&field.key);
        let key = field.key.as_str();
        let view = cx.weak_entity();
        let devices = match field.kind {
            FieldKind::DisplayOutput => Some((&self.displays, AUTOMATIC)),
            FieldKind::DisplayAdapter => Some((&self.adapters, AUTOMATIC)),
            FieldKind::AudioSink => Some((&self.sinks, empty_sink_label(key))),
            _ => None,
        };
        let options = match (&field.kind, devices) {
            (FieldKind::Select(options), _) => Some(select_options(options, &current)),
            (_, Some((Devices::Ready(list), empty))) => Some(device_options(empty, list, &current)),
            (_, Some((Devices::Loading, empty))) => Some(device_options(empty, &[], &current)),
            _ => None,
        };
        if let Some(options) = options {
            let open = self.open.is_open(key);
            let (v_open, v_close, v_pick) = (view.clone(), view.clone(), view.clone());
            let pick_key = key.to_string();
            return select_row(
                key,
                text,
                &options,
                &current,
                open,
                true,
                move |k, _, cx| {
                    v_open
                        .update(cx, |this, cx| {
                            this.open.open(k);
                            cx.notify();
                        })
                        .ok();
                },
                move |k, _, cx| {
                    v_close
                        .update(cx, |this, cx| {
                            this.open.close(k);
                            cx.notify();
                        })
                        .ok();
                },
                move |value, _, cx| {
                    let (view, key) = (v_pick.clone(), pick_key.clone());
                    view.update(cx, |this, cx| {
                        this.open.close(&key);
                        this.edit(&key, value.to_string(), cx);
                    })
                    .ok();
                },
            )
            .into_any_element();
        }
        match field.kind {
            FieldKind::Bool => {
                let toggle_key = key.to_string();
                toggle_row(key, text, is_on(&current), true, move |on, _, cx| {
                    let value = if *on { "enabled" } else { "disabled" };
                    view.update(cx, |this, cx| this.edit(&toggle_key, value.to_string(), cx))
                        .ok();
                })
                .into_any_element()
            }
            FieldKind::Int { .. } => {
                let input = self.input(field, window, cx);
                number_row(key, text, &input, edit_error, window, cx).into_any_element()
            }
            // Text, or a device list that couldn't be read: the value as free text.
            _ => {
                let hint = edit_error.or(devices.is_some().then_some(DEVICES_FAILED));
                let input = self.input(field, window, cx);
                text_row(key, text, &input, hint, window, cx).into_any_element()
            }
        }
    }

    fn render_group(
        &mut self,
        group: &SchemaGroup,
        fields: &[&Field],
        collapsible: bool,
        expanded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header = if collapsible {
            let id = group.id.clone();
            let header_id = SharedString::from(format!("group-{}", group.id));
            let hover = motion::hovered(header_id.clone(), window, cx);
            let hot = motion::ease_to(
                child_id(header_id.clone(), "hot"),
                hover.on,
                motion::HOVER_MS,
                window,
                cx,
            );
            let el = section_header(&group.label, "")
                // Collapsed headers stack closely; an open one keeps the full spacing.
                .when(!expanded, |d| d.mt(px(4.)).mb(px(4.)))
                .h(px(32.))
                .text_color(motion::mix(Theme::TEXT_DIM, Theme::TEXT, hot))
                .child(caret(header_id.clone(), expanded, px(16.), window, cx))
                .id(header_id)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.collapsed.remove(&id) {
                        this.collapsed.insert(id.clone());
                    }
                    this.open.close_all();
                    cx.notify();
                }));
            motion::track_hover(el, &hover).into_any_element()
        } else {
            // Search results come from every tab: the tab goes before the group.
            let label = if self.query.is_empty() {
                group.label.clone()
            } else {
                format!("{} · {}", self.tab_title, group.label)
            };
            section_header(label, "").into_any_element()
        };
        let count = fields.len();
        let rows: Vec<AnyElement> = if expanded {
            fields
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let edited = self.model.as_ref().is_some_and(|m| m.is_edited(&f.key));
                    let field = self.render_field(f, window, cx);
                    edited_mark(&f.key, edited, field, (i, count), window, cx)
                })
                .collect()
        } else {
            Vec::new()
        };
        div()
            .flex()
            .flex_col()
            .child(header)
            .when(!rows.is_empty(), |d| d.child(group_rows(rows)))
            .into_any_element()
    }

    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // In search results a tab that can't show fields shows nothing (the page says when
        // nothing matches anywhere).
        if let Some(blocker) = self.blocker() {
            if !self.query.is_empty() {
                return div().into_any_element();
            }
            return blocker.render().into_any_element();
        }
        let Some(SchemaLoad::Ready(schema)) = self.schema.clone() else {
            return div().into_any_element();
        };
        let Some(section) = schema.section(self.section_id) else {
            return div().into_any_element();
        };
        let advanced = section.id == "advanced";
        let query = self.query.clone();
        let mut groups = Vec::new();
        for group in section.groups.iter() {
            let model = self.model.as_ref().expect("values are loaded");
            let fields: Vec<&Field> = filter_fields(group, &query)
                .into_iter()
                .filter(|f| model.visible(f))
                .collect();
            if fields.is_empty() {
                continue;
            }
            let collapsible = advanced && query.is_empty();
            let expanded = !collapsible || !self.collapsed.contains(&group.id);
            let element = self.render_group(group, &fields, collapsible, expanded, window, cx);
            // DroidDeck's Rise, one group after the other.
            let id = SharedString::from(format!("rise-{}", group.id));
            // Not while searching: results that come and go would rise on every keystroke.
            groups.push(if query.is_empty() {
                rise(id, groups.len(), div().child(element)).into_any_element()
            } else {
                element
            });
        }
        if groups.is_empty() {
            // Only a search can empty a tab; the page shows "no matches" for all of them.
            return div().into_any_element();
        }
        div().flex().flex_col().children(groups).into_any_element()
    }

    fn render_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Edits of a page the schema no longer has can't be saved from here.
        self.section()?;
        let model = self.model.as_ref()?;
        let dirty = model.is_dirty();
        let message: Option<AnyElement> = if let Some(error) = model.error_text() {
            Some(
                alert(error.to_string())
                    .text_size(px(14.))
                    .into_any_element(),
            )
        } else {
            model.result_text().map(|text| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(14.))
                    .text_color(Theme::TEXT)
                    .child(icon(Icon::Check, px(18.), Theme::GOOD))
                    .child(text)
                    .into_any_element()
            })
        };
        if !dirty && message.is_none() {
            return None;
        }
        Some(
            rise(
                "settings-bar-rise",
                0,
                div()
                    .id("settings-bar")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .h(px(64.))
                    .mt(px(12.))
                    .pl(px(18.))
                    .pr(px(12.))
                    .rounded(Theme::GROUP_RADIUS)
                    .bg(Theme::SURFACE)
                    .border_1()
                    .border_color(Theme::LINE)
                    .shadow(vec![soft_shadow()])
                    .child(div().flex_1().min_w_0().truncate().children(message))
                    .when(dirty, |d| {
                        d.child(button(
                            "settings-discard",
                            DISCARD,
                            Kind::Secondary,
                            Size::Small,
                            !model.is_saving(),
                            cx.listener(|this, _, _, cx| this.discard(cx)),
                        ))
                        .child(button(
                            "settings-save",
                            SAVE,
                            Kind::Primary,
                            Size::Small,
                            model.can_save(),
                            cx.listener(|this, _, _, cx| this.save(cx)),
                        ))
                    }),
            )
            .into_any_element(),
        )
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_inputs(window, cx);
        let body = self.render_body(window, cx);
        let bar = self.render_bar(cx);
        if !self.query.is_empty() {
            // One block of the page's search results: this tab's matches and, with unsaved
            // edits, its save bar under them.
            let shown = self.search_hits(cx) > 0;
            return div()
                .id(SharedString::from(format!("settings-{}", self.section_id)))
                .flex()
                .flex_col()
                .when(shown, |d| d.child(body).children(bar))
                .into_any_element();
        }
        div()
            .id(SharedString::from(format!("settings-{}", self.section_id)))
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .id(SharedString::from(format!(
                        "settings-scroll-{}",
                        self.section_id
                    )))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body)
                    .child(div().h(px(12.))),
            )
            .children(bar)
            .into_any_element()
    }
}

/// An edited, unsaved row: DroidDeck's highlighted row (10 % signal blue) with its
/// `shownBar` on the left edge, both fading in and out.
fn edited_mark(
    key: &str,
    edited: bool,
    field: AnyElement,
    (index, count): (usize, usize),
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let id = SharedString::from(format!("edited-{key}"));
    let bar = ease_to(
        child_id(id.clone(), "bar"),
        edited,
        if edited {
            motion::BAR_IN_MS
        } else {
            motion::BAR_OUT_MS
        },
        window,
        cx,
    );
    let fill = ease_to(child_id(id, "fill"), edited, motion::HOVER_MS, window, cx);
    row_corners(div(), index, count)
        .relative()
        .bg(fade(Theme::HIGHLIGHT, fill))
        .child(field)
        .when(bar > 0., |d| d.child(shown_bar(bar, true)))
        .into_any_element()
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn field(key: &str, label: &str) -> Field {
        Field {
            key: key.into(),
            kind: FieldKind::Text,
            label: label.into(),
            description: String::new(),
            default: String::new(),
            restart: false,
            visible_when: None,
        }
    }

    fn group(id: &str, fields: Vec<Field>) -> SchemaGroup {
        SchemaGroup {
            id: id.into(),
            label: id.into(),
            fields,
        }
    }

    #[test]
    fn filter_fields_matches_label_or_key() {
        let g = group(
            "quality",
            vec![
                field("max_bitrate", "Maximum bitrate"),
                field("qp", "Quantization parameter"),
                field("fec_percentage", "Error correction"),
            ],
        );
        let keys = |q: &str| -> Vec<String> {
            filter_fields(&g, q).iter().map(|f| f.key.clone()).collect()
        };
        assert_eq!(keys("bitr"), ["max_bitrate"]);
        // By key, any case.
        assert_eq!(keys("FEC"), ["fec_percentage"]);
        // Every word must match, in the label or the key.
        assert_eq!(keys("quant qp"), ["qp"]);
        assert!(keys("bitrate qp").is_empty());
        assert_eq!(keys("  ").len(), 3);
        assert_eq!(keys("").len(), 3);
    }

    #[test]
    fn search_matches_across_every_tab() {
        let section = |id: &str, fields: Vec<Field>| SchemaSection {
            id: id.into(),
            label: id.into(),
            groups: vec![group("g", fields)],
        };
        let tabs = [
            section(
                "video",
                vec![
                    field("max_bitrate", "Maximum bitrate"),
                    field("hevc_mode", "HEVC support"),
                ],
            ),
            section("audio", vec![field("audio_bitrate", "Audio bitrate")]),
            section("input", vec![field("mouse", "Enable mouse")]),
        ];
        let hits = |q: &str| -> Vec<usize> {
            tabs.iter().map(|s| count_matches(s, q, |_| true)).collect()
        };
        // One query, hits on two tabs.
        assert_eq!(hits("bitrate"), [1, 1, 0]);
        assert_eq!(hits("hevc"), [1, 0, 0]);
        assert_eq!(hits("nothing"), [0, 0, 0]);
        // Hidden fields don't count.
        assert_eq!(count_matches(&tabs[0], "", |f| f.key != "hevc_mode"), 1);
    }

    #[test]
    fn a_search_with_no_hits_says_why() {
        use Blocker::*;
        // Some tab could search: plain "no matches".
        assert_eq!(empty_search_state(&[None, Some(Loading(1))]), None);
        // None could: loading wins, else the first reason.
        assert_eq!(
            empty_search_state(&[Some(Problem(UNSUPPORTED)), Some(Loading(1))]),
            Some(Loading(1))
        );
        assert_eq!(
            empty_search_state(&[Some(NotConnected), Some(NotConnected)]),
            Some(NotConnected)
        );
        assert_eq!(
            empty_search_state(&[Some(Problem(UNSUPPORTED)), Some(Problem(LOAD_FAILED))]),
            Some(Problem(UNSUPPORTED))
        );
    }

    #[test]
    fn advanced_groups_start_collapsed_except_the_first() {
        let section = |id: &str| SchemaSection {
            id: id.into(),
            label: id.into(),
            groups: vec![group("a", vec![]), group("b", vec![]), group("c", vec![])],
        };
        let collapsed = initially_collapsed(&section("advanced"));
        assert_eq!(collapsed, HashSet::from(["b".to_string(), "c".to_string()]));
        assert!(initially_collapsed(&section("video")).is_empty());
    }

    #[test]
    fn empty_sink_label_by_key() {
        assert_eq!(empty_sink_label("audio_sink"), "Default");
        assert_eq!(empty_sink_label("virtual_sink"), "Automatic");
    }

    #[test]
    fn unlisted_select_value_shows_as_custom() {
        let options = vec![("0".to_string(), "Automatic".to_string())];
        assert_eq!(select_options(&options, "0"), options);
        let with_custom = select_options(&options, "7");
        assert_eq!(with_custom.len(), 2);
        assert_eq!(with_custom[1], ("7".to_string(), "Custom: 7".to_string()));
        assert_eq!(crate::form::option_label(&with_custom, "7"), "Custom: 7");
    }

    #[test]
    fn device_options_keep_the_current_device() {
        let devices = vec![
            ("{a}".to_string(), "Speakers".to_string()),
            (String::new(), "skipped".to_string()),
        ];
        let options = device_options(DEFAULT_DEVICE, &devices, "");
        assert_eq!(
            options,
            vec![
                (String::new(), "Default".to_string()),
                ("{a}".to_string(), "Speakers".to_string())
            ]
        );
        // A device that isn't connected right now stays pickable, shown by its id.
        let options = device_options(AUTOMATIC, &devices, "{gone}");
        assert_eq!(
            options.last().unwrap(),
            &("{gone}".to_string(), "{gone}".to_string())
        );
    }

    #[test]
    fn parse_devices_reads_id_and_name() {
        let list = json!([
            {"id": "\\\\.\\DISPLAY1", "name": "DELL U2720Q", "active": true},
            {"id": "x", "name": ""},
            {"name": "no id"}
        ]);
        assert_eq!(
            parse_devices(Some(&list)).unwrap(),
            vec![
                ("\\\\.\\DISPLAY1".to_string(), "DELL U2720Q".to_string()),
                ("x".to_string(), "x".to_string())
            ]
        );
        assert_eq!(parse_devices(None), None);
        assert_eq!(parse_devices(Some(&json!({}))), None);
    }

    #[test]
    fn settings_changed_reloads_only_touched_sections() {
        let section = SchemaSection {
            id: "video".into(),
            label: "Video".into(),
            groups: vec![group("codecs", vec![field("hevc_mode", "HEVC")])],
        };
        assert!(changed_touches(&json!({"keys": ["hevc_mode"]}), &section));
        assert!(!changed_touches(&json!({"keys": ["port"]}), &section));
        assert!(changed_touches(&json!({}), &section));
    }

    #[test]
    fn schema_load_maps_errors() {
        let unknown = ErrorBody {
            code: "unknown_command".into(),
            message: "settings.schema".into(),
        };
        assert!(matches!(
            SchemaLoad::from_result(Err(unknown)),
            SchemaLoad::Unsupported
        ));
        let other = ErrorBody {
            code: "internal".into(),
            message: String::new(),
        };
        assert!(matches!(
            SchemaLoad::from_result(Err(other)),
            SchemaLoad::Failed
        ));
        assert!(matches!(
            SchemaLoad::from_result(Ok(json!({"sections": "no"}))),
            SchemaLoad::Failed
        ));
        assert!(matches!(
            SchemaLoad::from_result(Ok(json!({"sections": []}))),
            SchemaLoad::Ready(_)
        ));
    }

    #[test]
    fn shipped_schema_parses_with_every_page() {
        let text = include_str!("../../../../src_assets/common/assets/clue/settings_schema.json");
        let doc: Value = serde_json::from_str(text).unwrap();
        let schema = parse_schema(&doc).expect("the shipped schema parses");
        for id in ["video", "display", "input", "audio", "advanced"] {
            assert!(schema.section(id).is_some(), "section {id}");
        }
    }

    #[test]
    fn test_edit_needs_a_key_of_the_section() {
        let section = SchemaSection {
            id: "video".into(),
            label: "Video".into(),
            groups: vec![group("bitrate", vec![field("max_bitrate", "Bitrate")])],
        };
        assert_eq!(
            test_edit_for("max_bitrate=80000", &section),
            Some(("max_bitrate".into(), "80000".into()))
        );
        assert_eq!(test_edit_for("port=1", &section), None);
        assert_eq!(test_edit_for("nonsense", &section), None);
    }
}
