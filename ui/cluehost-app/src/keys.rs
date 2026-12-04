//! The window's keyboard shortcuts. Ctrl+1…5 switch sections, Ctrl+K focuses the search
//! of the nav row and Ctrl+F the page's filter, F5 refreshes the page, F2 renames, Del unpairs or deletes (with its confirm) and
//! the arrows, Home and End move the selection of the page's list.
//!
//! They are actions bound with no context, so a text field's own bindings (Delete, the
//! arrows, Home and End inside the text) win while it has the focus. The shell handles them
//! at the root and hands them to the page on screen. Esc and Enter stay key listeners on what
//! they close or confirm (a menu, a popover, the PIN, an edit).

use gpui::{actions, KeyBinding, KeyContext};

actions!(
    cluehost,
    [
        GoPair,
        GoApps,
        GoSettings,
        GoLogs,
        GoMaintenance,
        FocusSearch,
        FocusFilter,
        Refresh,
        Rename,
        Remove,
        SelectPrev,
        SelectNext,
        SelectFirst,
        SelectLast
    ]
);

/// The window's bindings, for `cx.bind_keys` at startup.
pub fn bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("ctrl-1", GoPair, None),
        KeyBinding::new("ctrl-2", GoApps, None),
        KeyBinding::new("ctrl-3", GoSettings, None),
        KeyBinding::new("ctrl-4", GoLogs, None),
        KeyBinding::new("ctrl-5", GoMaintenance, None),
        KeyBinding::new("ctrl-k", FocusSearch, None),
        KeyBinding::new("ctrl-f", FocusFilter, None),
        KeyBinding::new("f5", Refresh, None),
        KeyBinding::new("f2", Rename, None),
        KeyBinding::new("delete", Remove, None),
        KeyBinding::new("up", SelectPrev, None),
        KeyBinding::new("down", SelectNext, None),
        KeyBinding::new("home", SelectFirst, None),
        KeyBinding::new("end", SelectLast, None),
    ]
}

/// The sections of the nav row, left to right. Ctrl+1 is the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Pair,
    Apps,
    Settings,
    Logs,
    Maintenance,
}

pub const NAV: [Nav; 5] = [
    Nav::Pair,
    Nav::Apps,
    Nav::Settings,
    Nav::Logs,
    Nav::Maintenance,
];

impl Nav {
    /// Its position in the nav row.
    pub fn index(self) -> usize {
        NAV.iter().position(|n| *n == self).unwrap_or(0)
    }

    pub fn title(self) -> &'static str {
        match self {
            Nav::Pair => "Pair",
            Nav::Apps => "Apps",
            Nav::Settings => "Settings",
            Nav::Logs => "Logs",
            Nav::Maintenance => "Maintenance",
        }
    }

    /// The keys that open it, as tooltip keycaps.
    pub fn keys(self) -> &'static str {
        match self {
            Nav::Pair => "Ctrl 1",
            Nav::Apps => "Ctrl 2",
            Nav::Settings => "Ctrl 3",
            Nav::Logs => "Ctrl 4",
            Nav::Maintenance => "Ctrl 5",
        }
    }
}

/// Keycaps shown next to the things these keys do.
pub const SEARCH_KEYS: &str = "Ctrl K";
pub const FILTER_KEYS: &str = "Ctrl F";
pub const REFRESH_KEYS: &str = "F5";
pub const RENAME_KEYS: &str = "F2";
pub const DELETE_KEYS: &str = "Del";
pub const ESC_KEYS: &str = "Esc";
pub const ENTER_KEYS: &str = "Enter";


/// The key context of Pair's PIN boxes (a focus target of their own, not a text input).
pub const PIN_CONTEXT: &str = "Pin";

/// True while the focus is in a text input or the PIN: F2, Del and the arrows belong to the
/// text there, not to the page's list.
pub fn typing_in(stack: &[KeyContext]) -> bool {
    stack.iter().any(|c| c.contains("Input") || c.contains(PIN_CONTEXT))
}

/// The caps of a key label: "Ctrl K" is two caps.
pub fn caps(keys: &str) -> impl Iterator<Item = &str> {
    keys.split(' ').filter(|k| !k.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Action;

    fn key_of(b: &KeyBinding) -> String {
        b.keystrokes()
            .iter()
            .map(|k| k.unparse(gpui::OperatingSystem::Windows))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn action_for(key: &str) -> Box<dyn Action> {
        bindings()
            .into_iter()
            .find(|b| key_of(b) == key)
            .unwrap_or_else(|| panic!("{key} is bound"))
            .action()
            .boxed_clone()
    }

    #[test]
    fn ctrl_digits_open_the_nav_in_order() {
        let expected: [(&str, &dyn Action); 5] = [
            ("ctrl-1", &GoPair),
            ("ctrl-2", &GoApps),
            ("ctrl-3", &GoSettings),
            ("ctrl-4", &GoLogs),
            ("ctrl-5", &GoMaintenance),
        ];
        for (i, (key, action)) in expected.into_iter().enumerate() {
            assert!(action_for(key).partial_eq(action), "{key}");
            assert_eq!(NAV[i].index(), i);
            assert_eq!(NAV[i].keys(), format!("Ctrl {}", i + 1));
        }
        assert_eq!(
            NAV.map(Nav::title),
            ["Pair", "Apps", "Settings", "Logs", "Maintenance"]
        );
    }

    #[test]
    fn page_keys_map_to_their_actions() {
        assert!(action_for("ctrl-k").partial_eq(&FocusSearch));
        assert!(action_for("ctrl-f").partial_eq(&FocusFilter));
        assert!(action_for("f5").partial_eq(&Refresh));
        assert!(action_for("f2").partial_eq(&Rename));
        assert!(action_for("delete").partial_eq(&Remove));
        assert!(action_for("up").partial_eq(&SelectPrev));
        assert!(action_for("down").partial_eq(&SelectNext));
        assert!(action_for("home").partial_eq(&SelectFirst));
        assert!(action_for("end").partial_eq(&SelectLast));
    }

    #[test]
    fn esc_and_enter_stay_with_what_they_close() {
        // Bound globally they would swallow the key before a menu, a popover or the PIN
        // sees it.
        let keys: Vec<String> = bindings().iter().map(key_of).collect();
        assert!(!keys.iter().any(|k| k == "escape" || k == "enter"), "{keys:?}");
        // No context: they work wherever the focus is, and a text field's own bindings win.
        assert!(bindings().iter().all(|b| b.predicate().is_none()));
    }

    #[test]
    fn caps_split_a_key_label() {
        assert_eq!(caps("Ctrl K").collect::<Vec<_>>(), ["Ctrl", "K"]);
        assert_eq!(caps(DELETE_KEYS).collect::<Vec<_>>(), ["Del"]);
        assert_eq!(caps("").count(), 0);
    }

    #[test]
    fn list_keys_stand_down_while_typing() {
        let ctx = |s: &str| KeyContext::parse(s).unwrap();
        assert!(!typing_in(&[]));
        assert!(!typing_in(&[ctx("Shell")]));
        assert!(typing_in(&[ctx("Shell"), ctx("Input")]));
        assert!(typing_in(&[ctx("Shell"), ctx("Input mode=editor")]));
        assert!(typing_in(&[ctx("Shell"), ctx(PIN_CONTEXT)]));
    }
}
