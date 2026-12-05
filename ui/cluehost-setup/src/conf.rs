//! `config\sunshine.conf`: written once for a new install, and only topped up afterwards.
//! The defaults are the ones `tools/clue/install.sh` writes, so an install made by the script
//! and one made by the installer behave the same.

/// ClueHost's base port: Vibepollo keeps 47989, so both can stay installed.
pub const DEFAULT_PORT: u16 = 57989;

/// The config of a new install.
pub fn default_conf(port: u16) -> String {
    format!(
        "# ClueHost: same capture/encoder settings as the measured Vibepollo setup, own name and ports.
sunshine_name = ClueHost
port = {port}
capture = ddx
av1_mode = 3
nvenc_split_encode = enabled
nvenc_twopass = disabled
dd_use_sunshine_virtual_display_driver = enabled
playnite_enabled = false
# Same level as the canary Vibepollo builds, so the per-stage pipeline loggers are on
min_log_level = debug
steam_enabled = false
"
    )
}

/// Keys ClueHost needs that an older config may lack. Each is appended only when missing, so
/// whatever the user set stays as it is (the same rule as `install.sh`).
pub const REQUIRED_KEYS: &[(&str, &str, &str)] = &[(
    "system_tray",
    "disabled",
    "# The desktop app (cluehost-app) owns the tray icon; the host's own would be a second one.",
)];

/// Whether `conf` sets `key` (an uncommented `key = ...` line).
pub fn has_key(conf: &str, key: &str) -> bool {
    conf.lines().any(|line| {
        let line = line.trim_start();
        line.strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

/// `conf` with every missing required key appended; `None` when nothing is missing.
pub fn top_up(conf: &str) -> Option<String> {
    let missing: Vec<_> = REQUIRED_KEYS
        .iter()
        .filter(|(key, _, _)| !has_key(conf, key))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let mut out = conf.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for (key, value, comment) in missing {
        out.push_str(&format!("{comment}\n{key} = {value}\n"));
    }
    Some(out)
}

/// The `port = N` of a config, if it sets one.
#[cfg(test)]
pub fn port_of(conf: &str) -> Option<u16> {
    conf.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        (k.trim() == "port").then(|| v.trim().parse().ok())?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_config_has_name_port_and_no_host_tray() {
        let c = top_up(&default_conf(DEFAULT_PORT)).unwrap();
        assert!(c.contains("sunshine_name = ClueHost\n"));
        assert_eq!(port_of(&c), Some(57989));
        assert!(has_key(&c, "system_tray"));
        assert!(top_up(&c).is_none(), "a topped-up config needs nothing more");
    }

    #[test]
    fn user_values_are_kept() {
        let c = "port = 60000\nsystem_tray = enabled\n";
        assert!(top_up(c).is_none());
        assert_eq!(port_of(c), Some(60000));
    }

    #[test]
    fn missing_key_is_appended_after_a_newline() {
        let c = "port = 57989";
        let t = top_up(c).unwrap();
        assert!(t.starts_with("port = 57989\n#"));
        assert!(t.ends_with("system_tray = disabled\n"));
    }

    #[test]
    fn commented_and_prefixed_keys_dont_count() {
        assert!(!has_key("# system_tray = enabled\n", "system_tray"));
        assert!(!has_key("system_tray_extra = 1\n", "system_tray"));
        assert!(has_key("  system_tray=disabled\n", "system_tray"));
    }
}
