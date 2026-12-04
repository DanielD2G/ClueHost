//! Pure logic of the Maintenance page: `maintenance.status` and the text of each card.

use serde_json::Value;

pub const TITLE: &str = "Maintenance";
pub const VERSION_TITLE: &str = "Version";
pub const DRIVERS_TITLE: &str = "Drivers";
pub const UPDATES_TITLE: &str = "Updates";
pub const SECTIONS: &str = "Sections";
pub const HOST_TITLE: &str = "Host";
pub const VDD_TITLE: &str = "Virtual display driver";
pub const VDD_ABOUT: &str = "Creates the screen a stream shows.";
pub const WARP_TITLE: &str = "Software rendering";
pub const WARP_OK: &str = "Windows draws the screen with the GPU.";
pub const VIGEM_TITLE: &str = "Gamepad driver (ViGEm)";
pub const VIGEM_ABOUT: &str = "Turns a client's gamepad into a controller on this PC.";
pub const RESTART_TITLE: &str = "Restart host";
pub const RESTART_ABOUT: &str = "Ends any stream and starts the host again.";
pub const RESTART: &str = "Restart";
pub const RESTART_ASK: &str = "Restart the host?";
pub const RESTART_BODY: &str = "Any stream will end. The host is back in a few seconds.";
pub const CHECK_UPDATES: &str = "Check for updates";
pub const CHECKING: &str = "Checking…";
pub const NOT_CHECKED: &str = "Not checked yet.";
pub const OPEN_RELEASE: &str = "Open release page";
pub const NOT_DETECTED: &str = "Not detected";
pub const DETECTED: &str = "Detected";
pub const WARP_FIX: &str = "Restart the PC to fix it.";
/// When the host reports software rendering without a message.
pub const WARP_FALLBACK: &str = "Windows is drawing the screen without the GPU.";
pub const NOT_INSTALLED: &str = "Not installed";
pub const NEEDED_FOR_GAMEPADS: &str = "Needed for gamepads";
pub const RESTART_FAILED: &str = "Couldn't restart the host.";
pub const RESTART_FAILED_BODY: &str = "Check the host log, then try again.";
pub const UNKNOWN: &str = "Unknown";
pub const RESTARTING: &str = "Restarting…";
pub const CONNECTED: &str = "Connected";
pub const OFFLINE: &str = "Offline";
pub const OFFLINE_TITLE: &str = "Host not connected";
pub const OFFLINE_BODY: &str = "Start ClueHost on this PC; the status shows up here.";
pub const HINT_TITLE: &str = "Read live";
pub const HINT_BODY: &str = "The status refreshes every 5 seconds while this page is open.";

/// The sections of the list column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Version,
    Drivers,
    Updates,
}

impl Section {
    pub const ALL: [Section; 3] = [Section::Version, Section::Drivers, Section::Updates];

    pub fn title(self) -> &'static str {
        match self {
            Section::Version => VERSION_TITLE,
            Section::Drivers => DRIVERS_TITLE,
            Section::Updates => UPDATES_TITLE,
        }
    }

    /// A `CLUEHOST_TEST_MAINTENANCE_SECTION` value.
    pub fn from_id(id: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.title().eq_ignore_ascii_case(id))
    }

    pub fn index(self) -> usize {
        Section::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// How many drivers need attention: the display driver not ready, software rendering on,
/// a needed gamepad driver missing.
pub fn driver_issues(status: &Status) -> usize {
    usize::from(!vdd_is_ready(&status.vdd))
        + usize::from(status.warp.software_rendering)
        + usize::from(!status.vigem.installed && status.vigem.required)
}

/// True when a new status carries a different host version than the last one, so a cached
/// update-check result no longer applies. The first status never counts as a change.
pub fn version_changed(old: Option<&Status>, new: &Status) -> bool {
    old.is_some_and(|o| o.version != new.version)
}

/// After a successful "Restart": the card says "Restarting…" until the host has gone away
/// and come back (or the page gives up after 30 s).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RestartWait {
    saw_disconnect: bool,
}

impl RestartWait {
    /// The wait after a restart request settled. `dropped`: the pipe dropped under the
    /// request. None when the host already dropped and came back (nothing left to wait for).
    pub fn start(dropped: bool, connected: bool) -> Option<RestartWait> {
        if dropped && connected {
            return None;
        }
        Some(RestartWait {
            saw_disconnect: dropped || !connected,
        })
    }

    /// Feeds a connection change in; true when the wait is over (reconnected after a drop).
    pub fn on_connected(&mut self, connected: bool) -> bool {
        if !connected {
            self.saw_disconnect = true;
            return false;
        }
        self.saw_disconnect
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Warp {
    pub software_rendering: bool,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Vigem {
    pub installed: bool,
    pub version: Option<String>,
    pub required: bool,
}

/// `maintenance.status`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    pub version: String,
    /// `ready`, `failed`, `version_incompatible`, `watchdog_failed` or `unknown`.
    pub vdd: String,
    pub warp: Warp,
    pub vigem: Vigem,
}

/// `{"version","vdd":{"status"},"warp":{"software_rendering","problem"},
/// "vigem":{"installed","version","required"}}`. Missing parts read as unknown or false.
pub fn parse_status(v: &Value) -> Option<Status> {
    let obj = v.as_object()?;
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_owned);
    let flag = |v: Option<&Value>| v.and_then(Value::as_bool).unwrap_or(false);
    let vdd = obj.get("vdd");
    let warp = obj.get("warp");
    let vigem = obj.get("vigem");
    Some(Status {
        version: text(obj.get("version")).unwrap_or_default(),
        vdd: text(vdd.and_then(|d| d.get("status"))).unwrap_or_else(|| "unknown".to_owned()),
        warp: Warp {
            software_rendering: flag(warp.and_then(|w| w.get("software_rendering"))),
            problem: text(warp.and_then(|w| w.get("problem"))).filter(|p| !p.trim().is_empty()),
        },
        vigem: Vigem {
            installed: flag(vigem.and_then(|g| g.get("installed"))),
            version: text(vigem.and_then(|g| g.get("version"))).filter(|s| !s.trim().is_empty()),
            required: flag(vigem.and_then(|g| g.get("required"))),
        },
    })
}

/// Only "ready" gets the green dot; the rest show the warning glyph.
pub fn vdd_is_ready(status: &str) -> bool {
    status == "ready"
}

pub fn vdd_status_text(status: &str) -> &'static str {
    match status {
        "ready" => "Ready",
        "failed" => "Not working",
        "version_incompatible" => "Driver version mismatch",
        "watchdog_failed" => "Watchdog failed",
        _ => UNKNOWN,
    }
}

/// What the Software rendering card says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarpText {
    NotDetected,
    /// The problem, then [`WARP_FIX`].
    Problem(String),
}

pub fn warp_text(warp: &Warp) -> WarpText {
    if !warp.software_rendering {
        return WarpText::NotDetected;
    }
    WarpText::Problem(
        warp.problem
            .clone()
            .unwrap_or_else(|| WARP_FALLBACK.to_owned()),
    )
}

/// The Gamepad driver card: the main text and a second line when it matters.
pub fn vigem_text(vigem: &Vigem) -> (String, Option<&'static str>) {
    if vigem.installed {
        let text = match &vigem.version {
            Some(v) => format!("Installed v{}", v.trim_start_matches(['v', 'V'])),
            None => "Installed".to_owned(),
        };
        (text, None)
    } else {
        (
            NOT_INSTALLED.to_owned(),
            vigem.required.then_some(NEEDED_FOR_GAMEPADS),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sections_map_to_their_titles() {
        assert_eq!(Section::ALL.map(Section::title), ["Version", "Drivers", "Updates"]);
        assert_eq!(Section::from_id("drivers"), Some(Section::Drivers));
        assert_eq!(Section::from_id("nope"), None);
        assert_eq!(Section::Updates.index(), 2);
    }

    #[test]
    fn driver_issues_count_what_needs_attention() {
        let mut s = Status {
            vdd: "ready".into(),
            ..Status::default()
        };
        assert_eq!(driver_issues(&s), 0);
        s.vigem.required = true;
        assert_eq!(driver_issues(&s), 1);
        s.vigem.installed = true;
        s.warp.software_rendering = true;
        s.vdd = "failed".into();
        assert_eq!(driver_issues(&s), 2);
    }

    #[test]
    fn version_change_detection() {
        let a = Status {
            version: "1.0".into(),
            ..Status::default()
        };
        let b = Status {
            version: "1.1".into(),
            ..Status::default()
        };
        assert!(!version_changed(None, &a));
        assert!(!version_changed(Some(&a), &a));
        assert!(version_changed(Some(&a), &b));
    }

    #[test]
    fn restart_wait_start() {
        // Pipe dropped and already back: no wait.
        assert_eq!(RestartWait::start(true, true), None);
        // Dropped, not back yet: ends on reconnect.
        let mut w = RestartWait::start(true, false).unwrap();
        assert!(w.on_connected(true));
        // Answered while still connected: waits for a drop and a return.
        let mut w = RestartWait::start(false, true).unwrap();
        assert!(!w.on_connected(true));
        assert!(!w.on_connected(false));
        assert!(w.on_connected(true));
    }

    #[test]
    fn restart_wait_ends_on_reconnect_only() {
        let mut wait = RestartWait::default();
        assert!(!wait.on_connected(true), "still connected: not over");
        assert!(!wait.on_connected(false));
        assert!(wait.on_connected(true));
    }

    #[test]
    fn vdd_status_text() {
        assert_eq!(super::vdd_status_text("ready"), "Ready");
        assert_eq!(super::vdd_status_text("failed"), "Not working");
        assert_eq!(
            super::vdd_status_text("version_incompatible"),
            "Driver version mismatch"
        );
        assert_eq!(super::vdd_status_text("watchdog_failed"), "Watchdog failed");
        assert_eq!(super::vdd_status_text("unknown"), "Unknown");
        assert_eq!(super::vdd_status_text("something-new"), "Unknown");
        assert!(vdd_is_ready("ready"));
        assert!(!vdd_is_ready("failed"));
        assert!(!vdd_is_ready("unknown"));
        let status = parse_status(&json!({ "version": "2026.12.1" })).unwrap();
        assert_eq!(status.vdd, "unknown");
        assert_eq!(status.version, "2026.12.1");
        assert_eq!(parse_status(&json!([])), None);
    }

    #[test]
    fn warp_message_when_software_rendering() {
        let status = parse_status(&json!({
            "version": "2026.12.1",
            "vdd": { "status": "ready", "selection": "ClueHost" },
            "warp": {
                "driver_host_found": true,
                "software_rendering": true,
                "handle_count": 3,
                "problem": "The virtual display is drawn without the GPU."
            },
            "vigem": { "installed": false, "version": "", "required": true }
        }))
        .unwrap();
        assert_eq!(
            warp_text(&status.warp),
            WarpText::Problem("The virtual display is drawn without the GPU.".into())
        );
        // No message from the host: a plain fallback.
        let bare = Warp {
            software_rendering: true,
            problem: None,
        };
        assert_eq!(warp_text(&bare), WarpText::Problem(WARP_FALLBACK.into()));
        // A problem text without software rendering doesn't show.
        let quiet = Warp {
            software_rendering: false,
            problem: Some("old".into()),
        };
        assert_eq!(warp_text(&quiet), WarpText::NotDetected);
        // ViGEm on the same answer.
        assert_eq!(
            vigem_text(&status.vigem),
            ("Not installed".into(), Some("Needed for gamepads"))
        );
        let optional = Vigem {
            required: false,
            ..status.vigem.clone()
        };
        assert_eq!(vigem_text(&optional), ("Not installed".into(), None));
        let installed = Vigem {
            installed: true,
            version: Some("1.22.0".into()),
            required: true,
        };
        assert_eq!(vigem_text(&installed), ("Installed v1.22.0".into(), None));
    }
}
