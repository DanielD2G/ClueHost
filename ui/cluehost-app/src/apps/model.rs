//! Pure logic of the Apps page: the list from `apps.list`, the edit form, the cover check,
//! the reorder and the row menu.

use serde_json::{json, Value};

pub const ADD_APP: &str = "Add app";
pub const EMPTY_LIST: &str = "No apps yet.";
pub const SYSTEM_CHIP: &str = "System";
pub const NAME_LABEL: &str = "Name";
pub const COMMAND_LABEL: &str = "Command";
pub const WORKING_DIR_LABEL: &str = "Working folder";
pub const COVER_LABEL: &str = "Cover";
pub const BROWSE: &str = "Browse…";
pub const CHOOSE_IMAGE: &str = "Choose image…";
pub const SAVE: &str = "Save";
pub const CANCEL: &str = "Cancel";
pub const EDIT: &str = "Edit";
pub const MOVE_UP: &str = "Move up";
pub const MOVE_DOWN: &str = "Move down";
pub const DELETE: &str = "Delete";
pub const COVER_ERROR: &str = "Use a PNG or JPEG under 2 MB.";
pub const COVER_UNREADABLE: &str = "Couldn't read that file.";
pub const NAME_NEEDED: &str = "Enter a name for the app.";
pub const NAME_TOO_LONG: &str = "Use a shorter name.";
pub const COVER_NOT_SAVED: &str = "Couldn't save the cover.";
/// Local code: `apps.save` went through but gave no uuid to put the cover on.
pub const NO_UUID: &str = "no_uuid";

/// The host takes names of 1 to 100 bytes.
pub const NAME_MAX_BYTES: usize = 100;
/// The host takes covers of at most 2 MiB, decoded.
pub const COVER_MAX_BYTES: usize = 2 * 1024 * 1024;

/// "Delete {name}?" for the inline confirmation.
pub fn delete_confirm(name: &str) -> String {
    format!("Delete {name}?")
}

/// Text for the user from a host or transport error code.
pub fn error_text(code: &str) -> &'static str {
    match code {
        "not_found" => "That app no longer exists.",
        "invalid_args" => "Check the name and the command.",
        "invalid_image" | "too_large" => COVER_ERROR,
        NO_UUID => COVER_NOT_SAVED,
        "disconnected" | "timeout" => "Couldn't reach ClueHost.",
        _ => "Something went wrong. Check the ClueHost log.",
    }
}

/// `apps.save` rejections whose host message is written for the user.
pub const ELEVATED_APP: &str = "Edit elevated apps in the web UI.";
pub const RESERVED_NAME: &str = "That name is reserved.";

/// Text for the user from an `apps.save` error: the host's own words when it wrote them for
/// the user, otherwise [`error_text`] of the code.
pub fn save_error_text(code: &str, message: &str) -> &'static str {
    if code == "invalid_args" {
        if let Some(known) = [ELEVATED_APP, RESERVED_NAME]
            .into_iter()
            .find(|known| *known == message)
        {
            return known;
        }
    }
    error_text(code)
}

/// One row of `apps.list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub uuid: String,
    pub name: String,
    pub cmd: String,
    pub working_dir: String,
    pub has_cover: bool,
    pub system: bool,
}

impl AppEntry {
    /// System apps (Remote Input, Remote Monitor) are not edited from here. Desktop and Second
    /// screen are built-in launch modes of the host, never in this list.
    pub fn can_edit(&self) -> bool {
        !self.system
    }
}

/// `{"apps":[{uuid,name,cmd,working_dir,has_cover,system}]}`. Missing optional fields read
/// as empty or false; a row without a uuid is dropped.
pub fn parse_apps(v: &Value) -> Option<Vec<AppEntry>> {
    let list = v.get("apps")?.as_array()?;
    let text = |a: &Value, k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let flag = |a: &Value, k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
    Some(
        list.iter()
            .filter_map(|a| {
                let uuid = text(a, "uuid");
                (!uuid.is_empty()).then(|| AppEntry {
                    uuid,
                    name: text(a, "name"),
                    cmd: text(a, "cmd"),
                    working_dir: text(a, "working_dir"),
                    has_cover: flag(a, "has_cover"),
                    system: flag(a, "system"),
                })
            })
            .collect(),
    )
}

/// What the row "⋯" menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Edit,
    MoveUp,
    MoveDown,
    Delete,
}

/// The menu of row `index` in `apps`: no Edit for system apps, no Move up on the first row
/// and no Move down on the last.
pub fn menu_actions(apps: &[AppEntry], index: usize) -> Vec<MenuAction> {
    let Some(app) = apps.get(index) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(4);
    if app.can_edit() {
        out.push(MenuAction::Edit);
    }
    if index > 0 {
        out.push(MenuAction::MoveUp);
    }
    if index + 1 < apps.len() {
        out.push(MenuAction::MoveDown);
    }
    out.push(MenuAction::Delete);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// The uuid order for `apps.reorder` after moving `uuid` one place; `None` when it is
/// already at that end or isn't in the list.
pub fn moved_order(apps: &[AppEntry], uuid: &str, dir: Direction) -> Option<Vec<String>> {
    let i = apps.iter().position(|a| a.uuid == uuid)?;
    let j = match dir {
        Direction::Up => i.checked_sub(1)?,
        Direction::Down => (i + 1 < apps.len()).then_some(i + 1)?,
    };
    let mut order: Vec<String> = apps.iter().map(|a| a.uuid.clone()).collect();
    order.swap(i, j);
    Some(order)
}

/// Why a name can't be saved, if it can't. Counted after `trim`, in bytes, as the host does.
pub fn name_error(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        Some(NAME_NEEDED)
    } else if name.len() > NAME_MAX_BYTES {
        Some(NAME_TOO_LONG)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverFormat {
    Png,
    Jpeg,
}

/// A cover picked from disk that passed [`check_cover`], waiting for Save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCover {
    pub format: CoverFormat,
    pub bytes: Vec<u8>,
    /// `bytes` in base64, made off the UI thread when the file was read.
    pub base64: String,
}

/// PNG or JPEG by magic bytes, at most 2 MiB. Anything else gets [`COVER_ERROR`] and is
/// never sent.
pub fn check_cover(bytes: &[u8]) -> Result<CoverFormat, &'static str> {
    if bytes.len() > COVER_MAX_BYTES {
        return Err(COVER_ERROR);
    }
    sniff_image(bytes).ok_or(COVER_ERROR)
}

/// PNG or JPEG by magic bytes, whatever the size.
pub fn sniff_image(bytes: &[u8]) -> Option<CoverFormat> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF];
    if bytes.starts_with(PNG) {
        Some(CoverFormat::Png)
    } else if bytes.starts_with(JPEG) {
        Some(CoverFormat::Jpeg)
    } else {
        None
    }
}

/// The values of the edit panel. `uuid` is `None` for a new app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditForm {
    pub uuid: Option<String>,
    pub name: String,
    pub cmd: String,
    pub working_dir: String,
}

impl EditForm {
    pub fn new_app() -> Self {
        EditForm::default()
    }

    /// The form for an existing app; `None` for a system app.
    pub fn for_app(app: &AppEntry) -> Option<Self> {
        app.can_edit().then(|| EditForm {
            uuid: Some(app.uuid.clone()),
            name: app.name.clone(),
            cmd: app.cmd.clone(),
            working_dir: app.working_dir.clone(),
        })
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        name_error(&self.name).map_or(Ok(()), Err)
    }

    /// Args of `apps.save`: `{app:{uuid?, name, cmd, working_dir}}`, trimmed, without a uuid
    /// for a new app. `None` while the name isn't valid.
    pub fn save_args(&self) -> Option<Value> {
        self.validate().ok()?;
        let mut app = json!({
            "name": self.name.trim(),
            "cmd": self.cmd.trim(),
            "working_dir": self.working_dir.trim(),
        });
        if let Some(uuid) = &self.uuid {
            app["uuid"] = json!(uuid);
        }
        Some(json!({ "app": app }))
    }
}

/// What "Browse…" puts in Command: the picked path, in quotes when it has a space so the
/// host reads it as one program.
pub fn command_from_path(path: &str) -> String {
    if path.contains(' ') && !path.starts_with('"') {
        format!("\"{path}\"")
    } else {
        path.to_owned()
    }
}

/// The uuid `apps.save` answered with.
pub fn parse_saved_uuid(v: &Value) -> Option<String> {
    v.get("uuid")?.as_str().map(str::to_owned)
}

/// The bytes of `apps.get_cover`; `None` when there is no cover or it doesn't decode.
pub fn parse_cover(v: &Value) -> Option<Vec<u8>> {
    let b64 = v.get("png_base64")?.as_str()?;
    if b64.is_empty() {
        return None;
    }
    base64_decode(b64)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let mut quad = [b'='; 4];
        for (k, slot) in quad.iter_mut().enumerate().take(chunk.len() + 1) {
            *slot = B64[((n >> (18 - 6 * k)) & 63) as usize];
        }
        out.extend_from_slice(&quad);
    }
    // Only bytes from the base64 alphabet and '=' went in.
    String::from_utf8(out).expect("base64 is ASCII")
}

/// Standard base64; padding optional, ASCII whitespace ignored. `None` on anything else.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut padding = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                padding += 1;
                continue;
            }
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        };
        if padding > 0 {
            return None; // data after padding
        }
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    (bits < 6 && padding <= 2).then_some(out)
}

/// What the Apps detail shows: nothing (no apps), an app, an app in its edit form, or the
/// form of a new app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detail {
    Empty,
    View(String),
    Edit(String),
    New,
}

/// The open editor as the detail sees it: `None` closed, `Some(None)` adding an app,
/// `Some(Some(uuid))` editing that app.
pub type EditorFor<'a> = Option<Option<&'a str>>;

/// The detail for the selection and the editor. The selection falls back to the first app;
/// the edit form shows only on the app it edits, and never on a system app.
pub fn detail_for(apps: &[AppEntry], selected: Option<&str>, editor: EditorFor) -> Detail {
    if let Some(None) = editor {
        return Detail::New;
    }
    let Some(app) = selected
        .and_then(|u| apps.iter().find(|a| a.uuid == u))
        .or(apps.first())
    else {
        return Detail::Empty;
    };
    match editor {
        Some(Some(u)) if u == app.uuid && app.can_edit() => Detail::Edit(app.uuid.clone()),
        _ => Detail::View(app.uuid.clone()),
    }
}

/// The selection after the list changed: the selected app while it's listed, else the first.
pub fn keep_selection(apps: &[AppEntry], selected: Option<&str>) -> Option<String> {
    selected
        .filter(|u| apps.iter().any(|a| a.uuid == *u))
        .map(str::to_owned)
        .or_else(|| apps.first().map(|a| a.uuid.clone()))
}

/// Whether the editor stays open when the selection lands on `selected`: only an edit of
/// that same app does (a new app's form closes when another row is picked).
pub fn editor_survives(editor: EditorFor, selected: &str) -> bool {
    matches!(editor, Some(Some(u)) if u == selected)
}

/// The app F2 and Del act on: the one whose menu is open, else the selected one.
pub fn key_target<'a>(menu: Option<&'a str>, selected: Option<&'a str>) -> Option<&'a str> {
    menu.or(selected)
}

/// Whether Del may ask to delete `app`: never a system app (as the button and the menu),
/// never while a form is open.
pub fn can_ask_delete(app: Option<&AppEntry>, editor: EditorFor) -> bool {
    editor.is_none() && app.is_some_and(AppEntry::can_edit)
}

/// Whether F2 opens `app`'s form: not while a form is open (reopening it would drop its
/// edits), and not for an app that can't be edited.
pub fn can_open_editor(app: Option<&AppEntry>, editor: EditorFor) -> bool {
    editor.is_none() && app.is_some_and(AppEntry::can_edit)
}

/// Whether the arrows may move the selection: a menu, a confirm or a form keeps it.
pub fn arrows_free(menu_open: bool, ask_open: bool, editor: EditorFor) -> bool {
    !menu_open && !ask_open && editor.is_none()
}

/// The apps whose name has `filter` (any case); all of them for an empty filter.
pub fn filtered<'a>(apps: &'a [AppEntry], filter: &str) -> Vec<&'a AppEntry> {
    let f = filter.trim().to_lowercase();
    apps.iter()
        .filter(|a| f.is_empty() || a.name.to_lowercase().contains(&f))
        .collect()
}

/// The letters of an app's tile without an image: the first letter of its first two words
/// ("Cyberpunk 2077" is "C2", "Hades" is "H").
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(uuid: &str, system: bool) -> AppEntry {
        AppEntry {
            uuid: uuid.into(),
            name: format!("App {uuid}"),
            cmd: format!("C:\\Games\\{uuid}.exe"),
            working_dir: String::new(),
            has_cover: false,
            system,
        }
    }

    #[test]
    fn edit_form_validates_name() {
        let mut form = EditForm::new_app();
        assert_eq!(form.validate(), Err(NAME_NEEDED));
        assert_eq!(form.save_args(), None);
        form.name = "   ".into();
        assert_eq!(form.validate(), Err(NAME_NEEDED));
        form.name = "a".repeat(NAME_MAX_BYTES);
        assert_eq!(form.validate(), Ok(()));
        form.name = "a".repeat(NAME_MAX_BYTES + 1);
        assert_eq!(form.validate(), Err(NAME_TOO_LONG));
        // Bytes, not characters: 51 two-byte characters are 102 bytes.
        form.name = "é".repeat(51);
        assert_eq!(form.validate(), Err(NAME_TOO_LONG));
        form.name = "  Steam Big Picture  ".into();
        form.cmd = " steam://open/bigpicture ".into();
        form.working_dir = "C:\\Steam".into();
        assert_eq!(
            form.save_args(),
            Some(json!({ "app": {
                "name": "Steam Big Picture",
                "cmd": "steam://open/bigpicture",
                "working_dir": "C:\\Steam",
            }}))
        );
        let existing = EditForm::for_app(&app("u1", false)).unwrap();
        assert_eq!(
            existing.save_args().unwrap()["app"]["uuid"],
            json!("u1"),
            "an edit names its app"
        );
    }

    #[test]
    fn cover_rejects_large_or_non_image_bytes() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&[0; 64]);
        assert_eq!(check_cover(&png), Ok(CoverFormat::Png));
        assert_eq!(
            check_cover(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]),
            Ok(CoverFormat::Jpeg)
        );
        assert_eq!(check_cover(b"GIF89a......"), Err(COVER_ERROR));
        assert_eq!(check_cover(b""), Err(COVER_ERROR));
        assert_eq!(check_cover(b"\x89PN"), Err(COVER_ERROR));
        let mut big = png.clone();
        big.resize(COVER_MAX_BYTES, 0);
        assert_eq!(
            check_cover(&big),
            Ok(CoverFormat::Png),
            "2 MiB exactly fits"
        );
        big.push(0);
        assert_eq!(check_cover(&big), Err(COVER_ERROR));
        assert_eq!(COVER_ERROR, "Use a PNG or JPEG under 2 MB.");
        assert_eq!(error_text("too_large"), COVER_ERROR);
        assert_eq!(error_text("invalid_image"), COVER_ERROR);
    }

    #[test]
    fn save_error_shows_host_words_written_for_the_user() {
        assert_eq!(
            save_error_text("invalid_args", "Edit elevated apps in the web UI."),
            "Edit elevated apps in the web UI."
        );
        assert_eq!(
            save_error_text("invalid_args", "That name is reserved."),
            "That name is reserved."
        );
        // Technical host messages keep the generic text.
        assert_eq!(
            save_error_text("invalid_args", "the name must be 1 to 100 bytes"),
            "Check the name and the command."
        );
        assert_eq!(
            save_error_text("not_found", "That name is reserved."),
            "That app no longer exists."
        );
    }

    #[test]
    fn move_up_down_builds_uuid_order() {
        let apps = vec![app("a", true), app("b", false), app("c", false)];
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            moved_order(&apps, "b", Direction::Up),
            Some(s(&["b", "a", "c"]))
        );
        assert_eq!(
            moved_order(&apps, "b", Direction::Down),
            Some(s(&["a", "c", "b"]))
        );
        assert_eq!(moved_order(&apps, "a", Direction::Up), None);
        assert_eq!(moved_order(&apps, "c", Direction::Down), None);
        assert_eq!(moved_order(&apps, "zz", Direction::Up), None);
        assert_eq!(
            menu_actions(&apps, 0),
            vec![MenuAction::MoveDown, MenuAction::Delete]
        );
        assert_eq!(
            menu_actions(&apps, 1),
            vec![
                MenuAction::Edit,
                MenuAction::MoveUp,
                MenuAction::MoveDown,
                MenuAction::Delete
            ]
        );
        assert_eq!(
            menu_actions(&apps, 2),
            vec![MenuAction::Edit, MenuAction::MoveUp, MenuAction::Delete]
        );
        assert!(menu_actions(&apps, 3).is_empty());
    }

    #[test]
    fn system_apps_cannot_be_edited() {
        let parsed = parse_apps(&json!({ "apps": [
            { "uuid": "d", "name": "Remote Input", "cmd": "", "working_dir": "", "has_cover": true, "system": true },
            { "uuid": "g", "name": "Game", "cmd": "game.exe", "working_dir": "C:\\G", "has_cover": false, "system": false },
            { "name": "no uuid" },
        ]}))
        .unwrap();
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].system && parsed[0].has_cover);
        assert!(!parsed[0].can_edit());
        assert_eq!(EditForm::for_app(&parsed[0]), None);
        assert!(!menu_actions(&parsed, 0).contains(&MenuAction::Edit));
        assert!(parsed[1].can_edit());
        assert_eq!(parsed[1].working_dir, "C:\\G");
        assert!(menu_actions(&parsed, 1).contains(&MenuAction::Edit));
        assert_eq!(parse_apps(&json!({})), None);
    }

    #[test]
    fn base64_round_trips() {
        for n in 0..8 {
            let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 200) as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&bytes)), Some(bytes));
        }
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_encode(b"M"), "TQ==");
        assert_eq!(base64_decode("TWE"), Some(b"Ma".to_vec()));
        assert_eq!(base64_decode("TW\nFu"), Some(b"Man".to_vec()));
        assert_eq!(base64_decode("TQ==QQ"), None);
        assert_eq!(base64_decode("T!=="), None);
        assert_eq!(base64_decode("T"), None);
    }

    #[test]
    fn cover_and_uuid_responses() {
        assert_eq!(parse_cover(&json!({ "png_base64": "" })), None);
        assert_eq!(
            parse_cover(&json!({ "png_base64": "TWFu" })),
            Some(b"Man".to_vec())
        );
        assert_eq!(parse_saved_uuid(&json!({ "uuid": "x" })), Some("x".into()));
        assert_eq!(delete_confirm("Steam"), "Delete Steam?");
    }

    #[test]
    fn save_without_uuid_reports_the_cover() {
        assert_eq!(error_text(NO_UUID), "Couldn't save the cover.");
    }

    #[test]
    fn browse_quotes_paths_with_spaces() {
        assert_eq!(command_from_path(r"C:\Games\a.exe"), r"C:\Games\a.exe");
        assert_eq!(
            command_from_path(r"C:\Program Files\b.exe"),
            r#""C:\Program Files\b.exe""#
        );
        assert_eq!(command_from_path(r#""C:\A B\c.exe""#), r#""C:\A B\c.exe""#);
    }

    #[test]
    fn the_detail_follows_the_selection_and_the_editor() {
        let apps = vec![app("a", true), app("b", false)];
        assert_eq!(detail_for(&[], None, None), Detail::Empty);
        // Nothing picked yet: the first app.
        assert_eq!(detail_for(&apps, None, None), Detail::View("a".into()));
        assert_eq!(detail_for(&apps, Some("b"), None), Detail::View("b".into()));
        // The form shows on the app it edits.
        assert_eq!(detail_for(&apps, Some("b"), Some(Some("b"))), Detail::Edit("b".into()));
        // Not on another one, and never on a system app.
        assert_eq!(detail_for(&apps, Some("a"), Some(Some("b"))), Detail::View("a".into()));
        assert_eq!(detail_for(&apps, Some("a"), Some(Some("a"))), Detail::View("a".into()));
        // A new app's form wins over the selection.
        assert_eq!(detail_for(&apps, Some("b"), Some(None)), Detail::New);
        assert_eq!(detail_for(&[], None, Some(None)), Detail::New);
        // A selection that's gone falls back to the first app.
        assert_eq!(detail_for(&apps, Some("gone"), None), Detail::View("a".into()));
    }

    #[test]
    fn picking_another_row_closes_the_form() {
        assert!(editor_survives(Some(Some("b")), "b"));
        assert!(!editor_survives(Some(Some("b")), "a"));
        assert!(!editor_survives(Some(None), "a"));
        assert!(!editor_survives(None, "a"));
    }

    #[test]
    fn keys_act_on_the_menus_app_first() {
        assert_eq!(key_target(Some("m"), Some("s")), Some("m"));
        assert_eq!(key_target(None, Some("s")), Some("s"));
        assert_eq!(key_target(None, None), None);
    }

    #[test]
    fn del_never_asks_for_a_system_app_or_during_an_edit() {
        let user = app("u", false);
        let sys = app("s", true);
        assert!(can_ask_delete(Some(&user), None));
        assert!(!can_ask_delete(Some(&sys), None));
        assert!(!can_ask_delete(Some(&user), Some(Some("u"))));
        assert!(!can_ask_delete(Some(&user), Some(None)));
        assert!(!can_ask_delete(None, None));
    }

    #[test]
    fn f2_keeps_an_open_form_and_its_edits() {
        let user = app("u", false);
        assert!(can_open_editor(Some(&user), None));
        assert!(!can_open_editor(Some(&user), Some(Some("u"))), "the same form stays as typed");
        assert!(!can_open_editor(Some(&user), Some(None)), "a new app's form stays");
        assert!(!can_open_editor(Some(&app("s", true)), None));
    }

    #[test]
    fn arrows_wait_for_menus_confirms_and_forms() {
        assert!(arrows_free(false, false, None));
        assert!(!arrows_free(true, false, None));
        assert!(!arrows_free(false, true, None));
        assert!(!arrows_free(false, false, Some(Some("u"))));
        assert!(!arrows_free(false, false, Some(None)));
    }

    #[test]
    fn the_selection_survives_a_reload_while_listed() {
        let apps = vec![app("a", false), app("b", false)];
        assert_eq!(keep_selection(&apps, Some("b")).as_deref(), Some("b"));
        assert_eq!(keep_selection(&apps, Some("gone")).as_deref(), Some("a"));
        assert_eq!(keep_selection(&apps, None).as_deref(), Some("a"));
        assert_eq!(keep_selection(&[], Some("a")), None);
    }

    #[test]
    fn the_filter_and_the_letter_tiles() {
        let mut apps = vec![app("a", false), app("b", false)];
        apps[0].name = "Cyberpunk 2077".into();
        apps[1].name = "Hades".into();
        let names = |f: &str| filtered(&apps, f).iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("HAD"), ["Hades"]);
        assert_eq!(names(" "), ["Cyberpunk 2077", "Hades"]);
        assert!(names("zzz").is_empty());
        assert_eq!(initials("Cyberpunk 2077"), "C2");
        assert_eq!(initials("hades"), "H");
        assert_eq!(initials("  "), "");
    }
}
