//! Typed settings schema as served by `settings.schema` (see the "Schema format" block of
//! the stages 2–4 plan). The host owns the schema; the app only parses and renders it.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Schema {
    pub sections: Vec<SchemaSection>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SchemaSection {
    pub id: String,
    pub label: String,
    pub groups: Vec<SchemaGroup>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SchemaGroup {
    pub id: String,
    pub label: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub key: String,
    pub kind: FieldKind,
    pub label: String,
    pub description: String,
    /// The value the host uses when the key is absent from `sunshine.conf`.
    pub default: String,
    /// The change only takes effect after the host restarts.
    pub restart: bool,
    /// `(key, equals)`: the field shows only while `key` currently equals `equals`.
    pub visible_when: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldKind {
    /// `"enabled"` / `"disabled"` (the host also reads the parser's truthy forms).
    Bool,
    Int {
        min: Option<i64>,
        max: Option<i64>,
        step: Option<i64>,
    },
    /// `(value, label)` pairs, in display order.
    Select(Vec<(String, String)>),
    Text,
    /// Selects the app fills from `devices.*`; the empty value is "Automatic"/"Default".
    DisplayOutput,
    DisplayAdapter,
    AudioSink,
}

impl Schema {
    pub fn section(&self, id: &str) -> Option<&SchemaSection> {
        self.sections.iter().find(|s| s.id == id)
    }

    pub fn fields(&self) -> impl Iterator<Item = &Field> {
        self.sections
            .iter()
            .flat_map(|s| s.groups.iter())
            .flat_map(|g| g.fields.iter())
    }

    pub fn field(&self, key: &str) -> Option<&Field> {
        self.fields().find(|f| f.key == key)
    }
}

/// Parses the `settings.schema` document. Any malformed entry or unknown kind fails the
/// whole schema: a page that silently drops a setting is worse than one that says so.
pub fn parse_schema(v: &Value) -> Result<Schema, String> {
    let sections = array(v, "sections", "schema")?
        .iter()
        .map(parse_section)
        .collect::<Result<_, _>>()?;
    Ok(Schema { sections })
}

fn parse_section(v: &Value) -> Result<SchemaSection, String> {
    let id = string(v, "id", "section")?;
    let ctx = format!("section `{id}`");
    Ok(SchemaSection {
        label: string(v, "label", &ctx)?,
        groups: array(v, "groups", &ctx)?
            .iter()
            .map(|g| parse_group(g, &ctx))
            .collect::<Result<_, _>>()?,
        id,
    })
}

fn parse_group(v: &Value, parent: &str) -> Result<SchemaGroup, String> {
    let id = string(v, "id", &format!("a group of {parent}"))?;
    let ctx = format!("group `{id}`");
    Ok(SchemaGroup {
        label: string(v, "label", &ctx)?,
        fields: array(v, "fields", &ctx)?
            .iter()
            .map(|f| parse_field(f, &ctx))
            .collect::<Result<_, _>>()?,
        id,
    })
}

fn parse_field(v: &Value, parent: &str) -> Result<Field, String> {
    let key = string(v, "key", &format!("a field of {parent}"))?;
    let ctx = format!("field `{key}`");
    let kind = match string(v, "kind", &ctx)?.as_str() {
        "bool" => FieldKind::Bool,
        "int" => FieldKind::Int {
            min: opt_i64(v, "min", &ctx)?,
            max: opt_i64(v, "max", &ctx)?,
            step: opt_i64(v, "step", &ctx)?,
        },
        "select" => {
            let options = array(v, "options", &ctx)?
                .iter()
                .map(|o| Ok((string(o, "value", &ctx)?, string(o, "label", &ctx)?)))
                .collect::<Result<Vec<_>, String>>()?;
            if options.is_empty() {
                return Err(format!("{ctx} is a select without options"));
            }
            FieldKind::Select(options)
        }
        "text" => FieldKind::Text,
        "display_output" => FieldKind::DisplayOutput,
        "display_adapter" => FieldKind::DisplayAdapter,
        "audio_sink" => FieldKind::AudioSink,
        other => return Err(format!("unknown kind `{other}` for key `{key}`")),
    };
    let default = match v.get("default") {
        Some(Value::String(s)) => s.clone(),
        Some(n @ Value::Number(_)) => n.to_string(),
        Some(Value::Bool(b)) => if *b { "enabled" } else { "disabled" }.to_string(),
        None | Some(Value::Null) => String::new(),
        Some(_) => return Err(format!("{ctx} has a default that isn't a string")),
    };
    let visible_when = match v.get("visible_when") {
        None | Some(Value::Null) => None,
        Some(w) => {
            let wctx = format!("visible_when of {ctx}");
            Some((string(w, "key", &wctx)?, string(w, "equals", &wctx)?))
        }
    };
    Ok(Field {
        label: string(v, "label", &ctx)?,
        description: opt_string(v, "description", &ctx)?,
        default,
        restart: match v.get("restart") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(format!("{ctx} has a `restart` that isn't a bool")),
        },
        visible_when,
        kind,
        key,
    })
}

fn string(v: &Value, name: &str, ctx: &str) -> Result<String, String> {
    match v.get(name) {
        Some(Value::String(s)) => Ok(s.clone()),
        _ => Err(format!("{ctx} needs a string `{name}`")),
    }
}

fn opt_string(v: &Value, name: &str, ctx: &str) -> Result<String, String> {
    match v.get(name) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(format!("{ctx} has a `{name}` that isn't a string")),
    }
}

fn opt_i64(v: &Value, name: &str, ctx: &str) -> Result<Option<i64>, String> {
    match v.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(n) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| format!("{ctx} has a `{name}` that isn't an integer")),
    }
}

fn array<'a>(v: &'a Value, name: &str, ctx: &str) -> Result<&'a Vec<Value>, String> {
    v.get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{ctx} needs an array `{name}`"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn wrap(fields: Value) -> Value {
        json!({"version": 1, "sections": [
            {"id": "video", "label": "Video", "groups": [
                {"id": "g", "label": "General", "fields": fields}
            ]}
        ]})
    }

    #[test]
    fn parses_all_kinds() {
        let doc = wrap(json!([
            {"key": "stream_audio", "kind": "bool", "label": "Stream audio",
             "description": "Send audio.", "default": "enabled"},
            {"key": "max_bitrate", "kind": "int", "label": "Maximum bitrate",
             "description": "", "default": "0", "min": 0, "max": 150000, "step": 1000},
            {"key": "port", "kind": "int", "label": "Port", "default": "47989", "restart": true},
            {"key": "hevc_mode", "kind": "select", "label": "HEVC support", "default": "0",
             "options": [{"value": "0", "label": "Automatic"}, {"value": "1", "label": "Off"}],
             "restart": false},
            {"key": "sunshine_name", "kind": "text", "label": "Host name", "default": ""},
            {"key": "output_name", "kind": "display_output", "label": "Display", "default": ""},
            {"key": "adapter_name", "kind": "display_adapter", "label": "GPU", "default": ""},
            {"key": "audio_sink", "kind": "audio_sink", "label": "Audio sink", "default": "",
             "visible_when": {"key": "stream_audio", "equals": "enabled"}}
        ]));
        let schema = parse_schema(&doc).unwrap();
        assert_eq!(schema.sections.len(), 1);
        let section = &schema.sections[0];
        assert_eq!(
            (section.id.as_str(), section.label.as_str()),
            ("video", "Video")
        );
        assert_eq!(section.groups[0].label, "General");
        let f = &section.groups[0].fields;
        assert_eq!(f.len(), 8);

        assert_eq!(f[0].kind, FieldKind::Bool);
        assert_eq!(f[0].label, "Stream audio");
        assert_eq!(f[0].description, "Send audio.");
        assert_eq!(f[0].default, "enabled");
        assert!(!f[0].restart);
        assert_eq!(f[0].visible_when, None);

        assert_eq!(
            f[1].kind,
            FieldKind::Int {
                min: Some(0),
                max: Some(150000),
                step: Some(1000)
            }
        );
        assert_eq!(
            f[2].kind,
            FieldKind::Int {
                min: None,
                max: None,
                step: None
            }
        );
        assert!(f[2].restart);
        assert_eq!(f[2].description, "");

        assert_eq!(
            f[3].kind,
            FieldKind::Select(vec![
                ("0".into(), "Automatic".into()),
                ("1".into(), "Off".into())
            ])
        );
        assert_eq!(f[4].kind, FieldKind::Text);
        assert_eq!(f[5].kind, FieldKind::DisplayOutput);
        assert_eq!(f[6].kind, FieldKind::DisplayAdapter);
        assert_eq!(f[7].kind, FieldKind::AudioSink);
        assert_eq!(
            f[7].visible_when,
            Some(("stream_audio".into(), "enabled".into()))
        );

        assert_eq!(schema.field("port").unwrap().default, "47989");
        assert!(schema.section("video").is_some());
        assert!(schema.section("audio").is_none());
    }

    #[test]
    fn rejects_unknown_kind() {
        let doc = wrap(json!([
            {"key": "global_prep_cmd", "kind": "command-preparations", "label": "x", "default": ""}
        ]));
        let err = parse_schema(&doc).unwrap_err();
        assert!(err.contains("command-preparations"), "{err}");
        assert!(err.contains("global_prep_cmd"), "{err}");
    }

    #[test]
    fn rejects_malformed_documents() {
        assert!(parse_schema(&json!([])).is_err());
        assert!(parse_schema(&json!({"version": 1})).is_err());
        // A field without a key.
        assert!(parse_schema(&wrap(
            json!([{"kind": "text", "label": "x", "default": ""}])
        ))
        .is_err());
        // A select without options.
        assert!(parse_schema(&wrap(json!([
            {"key": "k", "kind": "select", "label": "x", "default": "", "options": []}
        ])))
        .is_err());
        // A non-integer bound.
        assert!(parse_schema(&wrap(json!([
            {"key": "k", "kind": "int", "label": "x", "default": "0", "min": "zero"}
        ])))
        .is_err());
        // A half-written visible_when.
        assert!(parse_schema(&wrap(json!([
            {"key": "k", "kind": "text", "label": "x", "default": "", "visible_when": {"key": "a"}}
        ])))
        .is_err());
    }

    #[test]
    fn numeric_default_is_read_as_text() {
        let doc = wrap(json!([{"key": "k", "kind": "int", "label": "x", "default": 5}]));
        assert_eq!(
            parse_schema(&doc).unwrap().sections[0].groups[0].fields[0].default,
            "5"
        );
    }
}
