//! Pure model of one settings page: what the host has, what the user changed, and whether
//! it can be saved. No gpui, so every rule here is unit-tested.

use super::schema::{Field, FieldKind, Schema};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

pub const SAVED: &str = "Saved.";
pub const SAVED_DEFERRED: &str = "Saved. Applies when the stream ends.";
pub const SAVED_RESTART: &str = "Saved. Restart the host to apply.";
pub const SAVE_FAILED: &str = "Couldn't save. Try again.";

pub const INVALID_NUMBER: &str = "Enter a whole number.";
pub const BELOW_MIN: &str = "This is below the minimum.";
pub const ABOVE_MAX: &str = "This is above the maximum.";
pub const INVALID_OPTION: &str = "Pick one of the options.";
pub const INVALID_BOOL: &str = "Turn it on or off.";
pub const SINGLE_LINE: &str = "Use a single line.";
pub const TEXT_TOO_LONG: &str = "This is too long.";
pub const NO_HASH: &str = "Can't contain #.";
pub const NO_EDGE_SPACE: &str = "Can't start or end with a space.";
pub const NO_LEADING_BRACKET: &str = "Can't start with [.";

/// The host's limit on a text value, in bytes.
pub const MAX_TEXT_BYTES: usize = 4096;

/// The host's rules for a text value on one `key = value` line of the config file
/// (`settings_schema_t::validate`, text kinds), in the same order.
fn text_error(value: &str) -> Option<&'static str> {
    if value.len() > MAX_TEXT_BYTES {
        Some(TEXT_TOO_LONG)
    } else if value.chars().any(|c| c < '\u{20}' || c == '\u{7f}') {
        Some(SINGLE_LINE)
    } else if value.contains('#') {
        Some(NO_HASH)
    } else if value.starts_with(' ') || value.ends_with(' ') {
        Some(NO_EDGE_SPACE)
    } else if value.starts_with('[') {
        Some(NO_LEADING_BRACKET)
    } else {
        None
    }
}

/// How the host applied the last save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    AppliedNow,
    Deferred,
    RestartRequired,
}

#[derive(Debug, Default)]
pub struct SettingsModel {
    schema: Schema,
    /// Values from `settings.get` (file over defaults).
    loaded: HashMap<String, String>,
    /// Unsaved edits, ordered so the patch is deterministic.
    edits: BTreeMap<String, String>,
    connected: bool,
    /// The edits sent by the save awaiting its reply; `Some` while saving.
    in_flight: Option<BTreeMap<String, String>>,
    last_result: Option<SaveOutcome>,
    last_error: Option<String>,
}

impl SettingsModel {
    pub fn new(schema: Schema) -> Self {
        SettingsModel {
            schema,
            ..Default::default()
        }
    }

    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    /// Replaces the host's values (after `settings.get` or `settings.changed`). Unsaved
    /// edits stay, except the ones the new values made redundant.
    pub fn load(&mut self, values: HashMap<String, String>) {
        self.loaded = values;
        self.prune_redundant_edits();
    }

    /// Leaves saving without settling anything; edits equal to the host's values go.
    fn end_save(&mut self) {
        self.in_flight = None;
        self.prune_redundant_edits();
    }

    fn prune_redundant_edits(&mut self) {
        let redundant: Vec<String> = self
            .edits
            .iter()
            .filter(|(k, v)| self.same_as_loaded(k, v))
            .map(|(k, _)| k.clone())
            .collect();
        for k in redundant {
            self.edits.remove(&k);
        }
    }

    /// Records an edit; editing back to the host's value drops it. While a save is in
    /// flight the edit is always kept: the reply decides which edits it settled.
    pub fn edit(&mut self, key: &str, value: String) {
        self.last_result = None;
        self.last_error = None;
        if self.in_flight.is_none() && self.same_as_loaded(key, &value) {
            self.edits.remove(key);
        } else {
            self.edits.insert(key.to_string(), value);
        }
    }

    /// Drops every unsaved edit.
    pub fn discard(&mut self) {
        self.edits.clear();
        self.last_error = None;
    }

    /// The edit, else the host's value, else the schema default (empty for unknown keys).
    pub fn value(&self, key: &str) -> &str {
        self.edits
            .get(key)
            .map(String::as_str)
            .unwrap_or_else(|| self.loaded_value(key))
    }

    pub fn is_dirty(&self) -> bool {
        !self.edits.is_empty()
    }

    pub fn is_edited(&self, key: &str) -> bool {
        self.edits.contains_key(key)
    }

    /// `settings.set` arguments: every edit, with `null` for an edit back to the default
    /// so the key leaves `sunshine.conf` instead of pinning the default there.
    pub fn patch(&self) -> Value {
        let values: serde_json::Map<String, Value> = self
            .edits
            .iter()
            .map(|(k, v)| {
                let reset = self
                    .schema
                    .field(k)
                    .is_some_and(|f| same_value(f, v, &f.default));
                (
                    k.clone(),
                    if reset {
                        Value::Null
                    } else {
                        Value::String(v.clone())
                    },
                )
            })
            .collect();
        serde_json::json!({ "values": values })
    }

    pub fn can_save(&self) -> bool {
        self.is_dirty() && self.connected && self.in_flight.is_none() && self.edits_valid()
    }

    /// The patch to send, marking the model as saving; `None` when it can't save now.
    pub fn begin_save(&mut self) -> Option<Value> {
        if !self.can_save() {
            return None;
        }
        self.in_flight = Some(self.edits.clone());
        self.last_result = None;
        self.last_error = None;
        Some(self.patch())
    }

    pub fn is_saving(&self) -> bool {
        self.in_flight.is_some()
    }

    /// The first validation message of the current value of `key`, if it was edited.
    pub fn edit_error(&self, key: &str) -> Option<&'static str> {
        let value = self.edits.get(key)?;
        Self::validate(self.schema.field(key)?, value)
    }

    pub fn visible(&self, field: &Field) -> bool {
        match &field.visible_when {
            Some((key, equals)) => match self.schema.field(key) {
                Some(controller) => same_value(controller, self.value(key), equals),
                None => self.value(key) == equals,
            },
            None => true,
        }
    }

    pub fn validate(field: &Field, value: &str) -> Option<&'static str> {
        match &field.kind {
            FieldKind::Bool => (value != "enabled" && value != "disabled").then_some(INVALID_BOOL),
            FieldKind::Int { min, max, .. } => {
                // Only an optional minus and digits: no "+5", no "007", no spaces.
                let Some(n) = value.parse::<i64>().ok().filter(|n| n.to_string() == value) else {
                    return Some(INVALID_NUMBER);
                };
                if min.is_some_and(|m| n < m) {
                    Some(BELOW_MIN)
                } else if max.is_some_and(|m| n > m) {
                    Some(ABOVE_MAX)
                } else {
                    None
                }
            }
            FieldKind::Select(options) => {
                (!options.iter().any(|(v, _)| v == value)).then_some(INVALID_OPTION)
            }
            FieldKind::Text
            | FieldKind::DisplayOutput
            | FieldKind::DisplayAdapter
            | FieldKind::AudioSink => text_error(value),
        }
    }

    pub fn set_connected(&mut self, connected: bool) {
        self.connected = connected;
        if !connected {
            // The reply to an in-flight save is lost with the connection; the edits stay.
            self.end_save();
        }
    }

    /// A `settings.set` success: the edits it sent become the host's values. An edit made
    /// after the save began stays unless it equals what was saved.
    pub fn on_saved(&mut self, result: &Value) {
        // A reply to a save the model already gave up on (disconnect) settles nothing.
        let Some(sent) = self.in_flight.take() else {
            return;
        };
        let flag = |name: &str| result.get(name).and_then(Value::as_bool).unwrap_or(false);
        self.last_result = Some(if flag("restart_required") {
            SaveOutcome::RestartRequired
        } else if flag("deferred") {
            SaveOutcome::Deferred
        } else {
            SaveOutcome::AppliedNow
        });
        self.last_error = None;
        for (k, v) in sent {
            self.loaded.insert(k, v);
        }
        self.prune_redundant_edits();
    }

    /// A `settings.set` failure: the edits stay so the user can fix them and retry.
    pub fn on_save_failed(&mut self, code: &str, message: &str) {
        if self.in_flight.is_none() {
            return;
        }
        self.end_save();
        self.last_result = None;
        self.last_error = Some(if code == "invalid_value" && !message.is_empty() {
            message.to_string()
        } else {
            SAVE_FAILED.to_string()
        });
    }

    pub fn result_text(&self) -> Option<&'static str> {
        self.last_result.map(|r| match r {
            SaveOutcome::AppliedNow => SAVED,
            SaveOutcome::Deferred => SAVED_DEFERRED,
            SaveOutcome::RestartRequired => SAVED_RESTART,
        })
    }

    pub fn error_text(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Hides the result line (the page shows it for a few seconds).
    pub fn clear_result(&mut self) {
        self.last_result = None;
    }

    fn loaded_value(&self, key: &str) -> &str {
        self.loaded
            .get(key)
            .map(String::as_str)
            .or_else(|| self.schema.field(key).map(|f| f.default.as_str()))
            .unwrap_or("")
    }

    fn same_as_loaded(&self, key: &str, value: &str) -> bool {
        let loaded = self.loaded_value(key);
        match self.schema.field(key) {
            Some(f) => same_value(f, value, loaded),
            None => value == loaded,
        }
    }

    fn edits_valid(&self) -> bool {
        self.edits.iter().all(|(k, v)| match self.schema.field(k) {
            Some(f) => Self::validate(f, v).is_none(),
            None => false,
        })
    }
}

/// Values compare as text, except bools, which compare by meaning (`true` == `enabled`).
fn same_value(field: &Field, a: &str, b: &str) -> bool {
    match field.kind {
        FieldKind::Bool => is_on(a) == is_on(b),
        _ => a == b,
    }
}

/// The `values` of a `settings.get` result; non-string entries are skipped.
pub fn values_from_get(result: &Value) -> HashMap<String, String> {
    result
        .get("values")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// The parser's truthy forms (`config.cpp` `to_bool`): `true`, `yes`, `enable`,
/// `enabled`, `on`, or anything containing a `1`. Like the parser, it is case-sensitive.
pub fn is_on(value: &str) -> bool {
    matches!(value, "true" | "yes" | "enable" | "enabled" | "on") || value.contains('1')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::schema::parse_schema;
    use serde_json::json;

    fn schema() -> Schema {
        parse_schema(&json!({"version": 1, "sections": [
            {"id": "video", "label": "Video", "groups": [{"id": "g", "label": "General", "fields": [
                {"key": "max_bitrate", "kind": "int", "label": "Maximum bitrate",
                 "default": "0", "min": 0, "max": 150000},
                {"key": "hevc_mode", "kind": "select", "label": "HEVC support", "default": "0",
                 "options": [{"value": "0", "label": "Automatic"}, {"value": "1", "label": "Off"},
                             {"value": "2", "label": "On"}]},
                {"key": "stream_audio", "kind": "bool", "label": "Stream audio",
                 "default": "enabled"},
                {"key": "sunshine_name", "kind": "text", "label": "Host name", "default": ""},
                {"key": "dd_resolution_option", "kind": "select", "label": "Resolution",
                 "default": "auto",
                 "options": [{"value": "auto", "label": "Automatic"},
                             {"value": "manual", "label": "Manual"}]},
                {"key": "dd_manual_resolution", "kind": "text", "label": "Manual resolution",
                 "default": "",
                 "visible_when": {"key": "dd_resolution_option", "equals": "manual"}}
            ]}]}
        ]}))
        .unwrap()
    }

    fn loaded(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn model() -> SettingsModel {
        let mut m = SettingsModel::new(schema());
        m.set_connected(true);
        m
    }

    fn field(m: &SettingsModel, key: &str) -> Field {
        m.schema().field(key).unwrap().clone()
    }

    #[test]
    fn value_falls_back_to_default() {
        let mut m = model();
        assert_eq!(m.value("max_bitrate"), "0");
        m.load(loaded(&[("max_bitrate", "20000")]));
        assert_eq!(m.value("max_bitrate"), "20000");
        assert_eq!(m.value("hevc_mode"), "0");
        m.edit("max_bitrate", "30000".into());
        assert_eq!(m.value("max_bitrate"), "30000");
        assert_eq!(m.value("not_a_key"), "");
    }

    #[test]
    fn edit_makes_dirty_and_back_to_loaded_is_clean() {
        let mut m = model();
        m.load(loaded(&[("max_bitrate", "20000")]));
        assert!(!m.is_dirty());
        m.edit("max_bitrate", "30000".into());
        assert!(m.is_dirty());
        m.edit("max_bitrate", "20000".into());
        assert!(!m.is_dirty());
        // Back to a default that was never in the file is clean too.
        m.edit("hevc_mode", "2".into());
        assert!(m.is_dirty());
        m.edit("hevc_mode", "0".into());
        assert!(!m.is_dirty());
    }

    #[test]
    fn bool_edit_matching_a_truthy_file_value_is_clean() {
        let mut m = model();
        m.load(loaded(&[("stream_audio", "true")]));
        m.edit("stream_audio", "disabled".into());
        assert!(m.is_dirty());
        m.edit("stream_audio", "enabled".into());
        assert!(!m.is_dirty());
    }

    #[test]
    fn patch_sends_null_when_reset_to_default() {
        let mut m = model();
        m.load(loaded(&[("max_bitrate", "20000"), ("hevc_mode", "1")]));
        m.edit("max_bitrate", "0".into());
        m.edit("hevc_mode", "2".into());
        assert_eq!(
            m.patch(),
            json!({"values": {"max_bitrate": null, "hevc_mode": "2"}})
        );
    }

    #[test]
    fn int_out_of_range_blocks_save() {
        let mut m = model();
        m.edit("max_bitrate", "200000".into());
        assert!(m.is_dirty());
        assert!(!m.can_save());
        m.edit("max_bitrate", "-1".into());
        assert!(!m.can_save());
        m.edit("max_bitrate", "abc".into());
        assert!(!m.can_save());
        m.edit("max_bitrate", "150000".into());
        assert!(m.can_save());

        let f = field(&m, "max_bitrate");
        assert_eq!(SettingsModel::validate(&f, "150001"), Some(ABOVE_MAX));
        assert_eq!(SettingsModel::validate(&f, "-5"), Some(BELOW_MIN));
        assert_eq!(SettingsModel::validate(&f, ""), Some(INVALID_NUMBER));
        assert_eq!(SettingsModel::validate(&f, "12.5"), Some(INVALID_NUMBER));
        assert_eq!(SettingsModel::validate(&f, "0"), None);
    }

    #[test]
    fn validate_other_kinds() {
        let m = model();
        let select = field(&m, "hevc_mode");
        assert_eq!(SettingsModel::validate(&select, "1"), None);
        assert_eq!(SettingsModel::validate(&select, "7"), Some(INVALID_OPTION));
        let b = field(&m, "stream_audio");
        assert_eq!(SettingsModel::validate(&b, "enabled"), None);
        assert_eq!(SettingsModel::validate(&b, "disabled"), None);
        assert_eq!(SettingsModel::validate(&b, "true"), Some(INVALID_BOOL));
        let t = field(&m, "sunshine_name");
        assert_eq!(SettingsModel::validate(&t, "Living room"), None);
        assert_eq!(SettingsModel::validate(&t, ""), None);
        assert_eq!(SettingsModel::validate(&t, "a\nb"), Some(SINGLE_LINE));
    }

    #[test]
    fn validate_text_mirrors_the_host_rules() {
        let m = model();
        let t = field(&m, "sunshine_name");
        let v = |value: &str| SettingsModel::validate(&t, value);
        assert_eq!(v("a\rb"), Some(SINGLE_LINE));
        assert_eq!(v("a\tb"), Some(SINGLE_LINE));
        assert_eq!(v("a\u{7f}"), Some(SINGLE_LINE));
        assert_eq!(v("PC #2"), Some(NO_HASH));
        assert_eq!(v(" PC"), Some(NO_EDGE_SPACE));
        assert_eq!(v("PC "), Some(NO_EDGE_SPACE));
        for bracketed in ["[[x]", "[x]", "[unclosed", "[]"] {
            assert_eq!(v(bracketed), Some(NO_LEADING_BRACKET), "{bracketed}");
        }
        assert_eq!(v(&"x".repeat(MAX_TEXT_BYTES)), None);
        assert_eq!(v(&"x".repeat(MAX_TEXT_BYTES + 1)), Some(TEXT_TOO_LONG));
        assert_eq!(v("PC [2]"), None);
        assert_eq!(v(r"\\.\DISPLAY1"), None);
    }

    #[test]
    fn visible_when_follows_edits() {
        let mut m = model();
        let manual = field(&m, "dd_manual_resolution");
        assert!(!m.visible(&manual));
        m.edit("dd_resolution_option", "manual".into());
        assert!(m.visible(&manual));
        m.edit("dd_resolution_option", "auto".into());
        assert!(!m.visible(&manual));
        m.load(loaded(&[("dd_resolution_option", "manual")]));
        assert!(m.visible(&manual));
        assert!(m.visible(&field(&m, "max_bitrate")));
    }

    #[test]
    fn edits_survive_disconnect() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        assert!(m.can_save());
        m.set_connected(false);
        assert!(m.is_dirty());
        assert_eq!(m.value("max_bitrate"), "30000");
        assert!(!m.can_save());
        m.set_connected(true);
        assert!(m.can_save());
    }

    #[test]
    fn reload_keeps_unsaved_edits() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.load(loaded(&[("max_bitrate", "10000"), ("hevc_mode", "2")]));
        assert_eq!(m.value("max_bitrate"), "30000");
        assert_eq!(m.value("hevc_mode"), "2");
        // An edit the reload made redundant goes away.
        m.load(loaded(&[("max_bitrate", "30000")]));
        assert!(!m.is_dirty());
    }

    #[test]
    fn edit_during_save_survives_the_reply() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        m.edit("max_bitrate", "40000".into());
        m.edit("hevc_mode", "2".into());
        m.on_saved(&json!({"applied_now": true}));
        assert!(m.is_dirty());
        assert!(m.is_edited("max_bitrate"));
        assert_eq!(m.value("max_bitrate"), "40000");
        assert!(m.can_save());
        // The next save sends the later edits against the saved value.
        assert_eq!(
            m.patch(),
            json!({"values": {"hevc_mode": "2", "max_bitrate": "40000"}})
        );
    }

    #[test]
    fn edit_during_save_back_to_the_old_value_is_kept() {
        let mut m = model();
        m.load(loaded(&[("max_bitrate", "10000")]));
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        m.edit("max_bitrate", "10000".into());
        m.on_saved(&json!({"applied_now": true}));
        assert_eq!(m.value("max_bitrate"), "10000");
        assert!(m.can_save());
    }

    #[test]
    fn edit_equal_to_the_saved_value_is_settled() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        m.edit("max_bitrate", "3000".into());
        m.edit("max_bitrate", "30000".into());
        m.on_saved(&json!({"applied_now": true}));
        assert!(!m.is_dirty());
        assert_eq!(m.value("max_bitrate"), "30000");
    }

    #[test]
    fn reload_during_save_does_not_lose_the_sent_value() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        m.load(loaded(&[("hevc_mode", "1")]));
        m.on_saved(&json!({"applied_now": true}));
        assert_eq!(m.value("max_bitrate"), "30000");
        assert_eq!(m.value("hevc_mode"), "1");
        assert!(!m.is_dirty());
    }

    #[test]
    fn failed_or_dropped_save_keeps_every_edit() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        m.edit("hevc_mode", "2".into());
        m.on_save_failed("internal", "boom");
        assert!(m.is_edited("max_bitrate") && m.is_edited("hevc_mode"));
        assert!(m.can_save());

        m.begin_save();
        m.set_connected(false);
        assert!(!m.is_saving());
        assert!(m.is_edited("max_bitrate") && m.is_edited("hevc_mode"));
        m.set_connected(true);
        assert!(m.can_save());
        // A late reply after a reconnect settles nothing.
        m.on_saved(&json!({"applied_now": true}));
        assert!(m.is_edited("max_bitrate"));
        assert_eq!(m.result_text(), None);
    }

    #[test]
    fn int_rejects_non_canonical_numbers() {
        let m = model();
        let f = field(&m, "max_bitrate");
        for bad in ["+5", "007", " 5", "5 ", "-0", "1e3"] {
            assert_eq!(
                SettingsModel::validate(&f, bad),
                Some(INVALID_NUMBER),
                "{bad}"
            );
        }
        assert_eq!(SettingsModel::validate(&f, "5"), None);
        assert_eq!(SettingsModel::validate(&f, "0"), None);
    }

    #[test]
    fn visible_when_reads_a_bool_controller_by_meaning() {
        let mut m = model();
        let mut f = field(&m, "sunshine_name");
        f.visible_when = Some(("stream_audio".into(), "enabled".into()));
        m.load(loaded(&[("stream_audio", "true")]));
        assert!(m.visible(&f));
        m.load(loaded(&[("stream_audio", "1")]));
        assert!(m.visible(&f));
        m.edit("stream_audio", "disabled".into());
        assert!(!m.visible(&f));
    }

    #[test]
    fn saving_blocks_a_second_save() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        assert_eq!(
            m.begin_save(),
            Some(json!({"values": {"max_bitrate": "30000"}}))
        );
        assert!(!m.can_save());
        assert_eq!(m.begin_save(), None);
    }

    #[test]
    fn save_result_text_deferred() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        m.on_saved(&json!({"applied_now": false, "deferred": true, "restart_required": false}));
        assert_eq!(m.result_text(), Some(SAVED_DEFERRED));
        assert_eq!(SAVED_DEFERRED, "Saved. Applies when the stream ends.");
        assert!(!m.is_dirty());
        // The saved value is now the loaded one.
        assert_eq!(m.value("max_bitrate"), "30000");
        assert!(!m.can_save());
        m.edit("max_bitrate", "40000".into());
        assert!(m.can_save());
    }

    #[test]
    fn save_result_text_applied() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        assert_eq!(m.result_text(), None);
        m.on_saved(&json!({"applied_now": true, "deferred": false, "restart_required": false}));
        assert_eq!(m.result_text(), Some("Saved."));
    }

    #[test]
    fn save_result_text_restart() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        m.on_saved(&json!({"applied_now": false, "deferred": true, "restart_required": true}));
        assert_eq!(m.result_text(), Some("Saved. Restart the host to apply."));
        m.clear_result();
        assert_eq!(m.result_text(), None);
    }

    #[test]
    fn invalid_value_shows_the_host_message() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.begin_save();
        m.on_save_failed("invalid_value", "max_bitrate: out of range");
        assert_eq!(m.error_text(), Some("max_bitrate: out of range"));
        // Edits stay, and saving can be retried.
        assert!(m.is_dirty());
        assert!(m.can_save());
        m.begin_save();
        m.on_save_failed("disconnected", "pipe closed");
        assert_eq!(m.error_text(), Some(SAVE_FAILED));
        m.edit("max_bitrate", "31000".into());
        assert_eq!(m.error_text(), None);
    }

    #[test]
    fn discard_drops_edits() {
        let mut m = model();
        m.edit("max_bitrate", "30000".into());
        m.discard();
        assert!(!m.is_dirty());
        assert_eq!(m.value("max_bitrate"), "0");
    }

    #[test]
    fn values_from_get_reads_strings() {
        let got =
            values_from_get(&json!({"values": {"a": "1", "b": "x", "c": 3}, "in_file": ["a"]}));
        assert_eq!(got.get("a").map(String::as_str), Some("1"));
        assert_eq!(got.get("b").map(String::as_str), Some("x"));
        assert!(!got.contains_key("c"));
    }

    #[test]
    fn truthy_forms() {
        for v in ["enabled", "enable", "true", "yes", "on", "1"] {
            assert!(is_on(v), "{v}");
        }
        for v in ["disabled", "false", "no", "off", "0", ""] {
            assert!(!is_on(v), "{v}");
        }
    }
}
