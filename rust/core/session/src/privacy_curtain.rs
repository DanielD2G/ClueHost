//! Physical monitor privacy curtain policy, image path validation, monitor selection,
//! and fail-safe teardown state machine.
//!
//! Covers physical monitors on the host with a topmost `WDA_EXCLUDEFROMCAPTURE` curtain
//! (either a solid black screen or a user-selected/built-in privacy poster) while streaming,
//! so Windows Graphics Capture still captures the real desktop/game while onlookers near the
//! PC see only the curtain.

use crate::state::atomic_write;
pub use butterpollo_config::config::PrivacyCurtainMode;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

/// Maximum poster image file size accepted (32 MiB).
pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum decoded poster edge length (pixels); larger images are scaled down cleanly.
pub const MAX_IMAGE_DIMENSION: u32 = 4096;
/// Crash-recovery marker persisted while the privacy curtain is raised.
pub const JOURNAL_FILE: &str = "privacy-curtain.json";
/// Allowed local image file extensions for privacy posters.
pub const ALLOWED_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp"];

/// Errors returned when validating a configured privacy poster image path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImagePathError {
    InvalidCharacters,
    NetworkPathRejected,
    TraversalRejected,
    UnsupportedExtension,
    NotFoundOrUnreadable(String),
    TooLarge { size: u64, max: u64 },
}

impl std::fmt::Display for ImagePathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCharacters => write!(f, "privacy poster path contains invalid characters"),
            Self::NetworkPathRejected => {
                write!(
                    f,
                    "privacy poster must be a local file, not a network share"
                )
            }
            Self::TraversalRejected => {
                write!(f, "privacy poster path must not contain '..' segments")
            }
            Self::UnsupportedExtension => {
                write!(f, "privacy poster must be a PNG, JPEG, or BMP image")
            }
            Self::NotFoundOrUnreadable(detail) => {
                write!(f, "privacy poster file could not be read: {detail}")
            }
            Self::TooLarge { size, max } => write!(
                f,
                "privacy poster file is too large ({size} bytes; maximum is {max} bytes)"
            ),
        }
    }
}

impl std::error::Error for ImagePathError {}

/// Validate the syntax and security constraints of a configured poster image path without
/// touching the filesystem. Empty strings return `Ok(None)` (use built-in dark poster).
pub fn validate_image_path(raw: &str) -> Result<Option<PathBuf>, ImagePathError> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().any(|c| c == '\0' || c.is_control()) {
        return Err(ImagePathError::InvalidCharacters);
    }
    // Reject UNC, device, and extended UNC network paths so a SYSTEM service never opens SMB.
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.starts_with(r"\\")
        || trimmed.starts_with("//")
        || lower.starts_with(r"\\?\unc\")
        || lower.starts_with(r"\\.\")
    {
        return Err(ImagePathError::NetworkPathRejected);
    }
    let path = PathBuf::from(trimmed);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(ImagePathError::TraversalRejected);
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !ext
        .as_deref()
        .is_some_and(|e| ALLOWED_EXTENSIONS.contains(&e))
    {
        return Err(ImagePathError::UnsupportedExtension);
    }
    Ok(Some(path))
}

/// Validate a configured poster image path and verify the file exists on disk within size bounds.
pub fn validate_image_file(raw: &str) -> Result<Option<PathBuf>, ImagePathError> {
    let Some(path) = validate_image_path(raw)? else {
        return Ok(None);
    };
    let meta = std::fs::metadata(&path)
        .map_err(|error| ImagePathError::NotFoundOrUnreadable(error.to_string()))?;
    if !meta.is_file() {
        return Err(ImagePathError::NotFoundOrUnreadable(
            "path is not a regular file".into(),
        ));
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err(ImagePathError::TooLarge {
            size: meta.len(),
            max: MAX_IMAGE_BYTES,
        });
    }
    Ok(Some(path))
}

/// Geometry and identity of an active Windows display used to place privacy curtain windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorRect {
    pub device_id: String,
    pub display_name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub is_virtual: bool,
}

impl MonitorRect {
    pub fn matches_output(&self, output: &str) -> bool {
        let output = output.trim();
        !output.is_empty()
            && (self.display_name.eq_ignore_ascii_case(output)
                || self.device_id.eq_ignore_ascii_case(output))
    }
}

/// Choose which monitors receive privacy curtain windows.
///
/// - Virtual displays are NEVER covered (onlookers cannot see them).
/// - Zero-size rects are skipped.
/// - When `exclude_from_capture_supported` is true (Windows 10 2004+, build >= 19041),
///   all physical monitors are covered using `WDA_EXCLUDEFROMCAPTURE` so WGC still captures
///   the real desktop/game underneath.
/// - When `exclude_from_capture_supported` is false, the captured monitor is skipped so the
///   stream is never blacked out, and only uncaptured physical monitors are covered.
pub fn select_target_monitors(
    monitors: &[MonitorRect],
    captured_output: Option<&str>,
    exclude_from_capture_supported: bool,
) -> Vec<MonitorRect> {
    monitors
        .iter()
        .filter(|m| !m.is_virtual && m.width > 0 && m.height > 0)
        .filter(|m| {
            exclude_from_capture_supported
                || captured_output.is_none_or(|out| !m.matches_output(out))
        })
        .cloned()
        .collect()
}

/// Windows 10 version 2004 (build 19041) introduced `WDA_EXCLUDEFROMCAPTURE`.
pub const WDA_EXCLUDE_MIN_BUILD: u32 = 19041;

pub fn supports_exclude_from_capture(windows_build: Option<u32>) -> bool {
    windows_build.is_some_and(|b| b >= WDA_EXCLUDE_MIN_BUILD)
}

/// Crash-recovery marker persisted while physical monitor privacy curtain windows are active.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    pub mode: PrivacyCurtainMode,
    pub active_sessions: usize,
    pub updated_at_ms: u64,
}

impl Journal {
    pub fn path(profile_dir: &Path) -> PathBuf {
        profile_dir.join(JOURNAL_FILE)
    }

    pub fn write(&self, profile_dir: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(self)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        atomic_write(&Self::path(profile_dir), &bytes)
            .map_err(|error| std::io::Error::other(format!("{error:#}")))
    }

    pub fn read(profile_dir: &Path) -> Option<Self> {
        let bytes = std::fs::read(Self::path(profile_dir)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn clear(profile_dir: &Path) -> std::io::Result<()> {
        match std::fs::remove_file(Self::path(profile_dir)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct StreamEntry {
    mode: PrivacyCurtainMode,
    image_path: String,
    captured_output: Option<String>,
}

/// Desired runtime state computed from active streams, live toggle overrides, and emergency dismiss.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesiredCurtain {
    pub mode: PrivacyCurtainMode,
    pub image_path: Option<String>,
    pub captured_output: Option<String>,
    pub active: bool,
    pub emergency_dismissed: bool,
}

/// Pure multi-stream privacy curtain state machine with fail-safe emergency dismissal latch.
#[derive(Clone, Debug, Default)]
pub struct CurtainState {
    sessions: BTreeMap<String, StreamEntry>,
    override_mode: Option<PrivacyCurtainMode>,
    emergency_dismissed: bool,
}

fn mode_rank(mode: PrivacyCurtainMode) -> u8 {
    match mode {
        PrivacyCurtainMode::Off => 0,
        PrivacyCurtainMode::Blank => 1,
        PrivacyCurtainMode::Poster => 2,
    }
}

impl CurtainState {
    pub fn active_session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn begin_stream(
        &mut self,
        session_id: impl Into<String>,
        mode: PrivacyCurtainMode,
        image_path: impl Into<String>,
        captured_output: Option<String>,
    ) -> DesiredCurtain {
        let was_empty = self.sessions.is_empty();
        self.sessions.insert(
            session_id.into(),
            StreamEntry {
                mode,
                image_path: image_path.into(),
                captured_output,
            },
        );
        // A brand-new stream starts fresh so a prior session's emergency dismiss doesn't stick forever.
        if was_empty {
            self.emergency_dismissed = false;
            self.override_mode = None;
        }
        self.desired()
    }

    pub fn end_stream(&mut self, session_id: &str) -> DesiredCurtain {
        self.sessions.remove(session_id);
        if self.sessions.is_empty() {
            self.override_mode = None;
            self.emergency_dismissed = false;
        }
        self.desired()
    }

    /// Live per-stream toggle from Web Console or Native API.
    pub fn set_override(&mut self, mode: PrivacyCurtainMode) -> DesiredCurtain {
        if self.sessions.is_empty() {
            self.override_mode = None;
            return self.desired();
        }
        self.override_mode = Some(mode);
        if mode != PrivacyCurtainMode::Off {
            self.emergency_dismissed = false;
        }
        self.desired()
    }

    /// Local emergency dismissal (`Ctrl+Alt+Esc`, display restore hotkey, or console dismiss):
    /// immediately lowers the curtain and latches dismissed for all current sessions so no
    /// background refresh can raise it back over the local user.
    pub fn emergency_dismiss(&mut self) -> (bool, DesiredCurtain) {
        let was_active = self.desired().active;
        if !self.sessions.is_empty() {
            self.emergency_dismissed = true;
            self.override_mode = Some(PrivacyCurtainMode::Off);
        }
        (was_active, self.desired())
    }

    pub fn desired(&self) -> DesiredCurtain {
        if self.sessions.is_empty() {
            return DesiredCurtain {
                mode: PrivacyCurtainMode::Off,
                image_path: None,
                captured_output: None,
                active: false,
                emergency_dismissed: false,
            };
        }
        if self.emergency_dismissed {
            return DesiredCurtain {
                mode: PrivacyCurtainMode::Off,
                image_path: None,
                captured_output: self
                    .sessions
                    .values()
                    .find_map(|s| s.captured_output.clone()),
                active: false,
                emergency_dismissed: true,
            };
        }
        let configured_mode = self
            .sessions
            .values()
            .map(|s| s.mode)
            .max_by_key(|m| mode_rank(*m))
            .unwrap_or(PrivacyCurtainMode::Off);
        let mode = self.override_mode.unwrap_or(configured_mode);
        let image_path = self.sessions.values().find_map(|s| {
            let trimmed = s.image_path.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        let captured_output = self
            .sessions
            .values()
            .find_map(|s| s.captured_output.clone());
        DesiredCurtain {
            mode,
            image_path,
            captured_output,
            active: mode != PrivacyCurtainMode::Off,
            emergency_dismissed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_path_validation_enforces_local_safe_image_files() {
        assert_eq!(validate_image_path(""), Ok(None));
        assert_eq!(validate_image_path("   "), Ok(None));
        assert_eq!(
            validate_image_path(r"C:\Users\me\Pictures\poster.PNG"),
            Ok(Some(PathBuf::from(r"C:\Users\me\Pictures\poster.PNG")))
        );
        assert_eq!(
            validate_image_path(r#""D:\Art\curtain.jpeg""#),
            Ok(Some(PathBuf::from(r"D:\Art\curtain.jpeg")))
        );
        assert_eq!(
            validate_image_path(r"\\nas\share\poster.png"),
            Err(ImagePathError::NetworkPathRejected)
        );
        assert_eq!(
            validate_image_path("//server/share/poster.png"),
            Err(ImagePathError::NetworkPathRejected)
        );
        assert_eq!(
            validate_image_path(r"\\?\UNC\nas\share\poster.png"),
            Err(ImagePathError::NetworkPathRejected)
        );
        assert_eq!(
            validate_image_path(r"C:\Users\me\..\secret.png"),
            Err(ImagePathError::TraversalRejected)
        );
        assert_eq!(
            validate_image_path(r"C:\Users\me\script.exe"),
            Err(ImagePathError::UnsupportedExtension)
        );
        assert_eq!(
            validate_image_path("C:\\Users\\me\\bad\0.png"),
            Err(ImagePathError::InvalidCharacters)
        );
    }

    #[test]
    fn image_file_validation_checks_existence_and_size() {
        let dir = tempfile::tempdir().unwrap();
        let valid = dir.path().join("poster.png");
        std::fs::write(&valid, b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!(
            validate_image_file(&valid.to_string_lossy()),
            Ok(Some(valid))
        );
        let missing = dir.path().join("missing.png");
        assert!(matches!(
            validate_image_file(&missing.to_string_lossy()),
            Err(ImagePathError::NotFoundOrUnreadable(_))
        ));
    }

    #[test]
    fn monitor_selection_covers_only_physical_monitors_and_respects_capture_exclusion() {
        let monitors = vec![
            MonitorRect {
                device_id: "{phys-1}".into(),
                display_name: r"\\.\DISPLAY1".into(),
                x: 0,
                y: 0,
                width: 2560,
                height: 1440,
                is_virtual: false,
            },
            MonitorRect {
                device_id: "{phys-2}".into(),
                display_name: r"\\.\DISPLAY2".into(),
                x: 2560,
                y: 0,
                width: 1920,
                height: 1080,
                is_virtual: false,
            },
            MonitorRect {
                device_id: "{virt-1}".into(),
                display_name: r"\\.\DISPLAY3".into(),
                x: 4480,
                y: 0,
                width: 1920,
                height: 1080,
                is_virtual: true,
            },
        ];

        // With WDA_EXCLUDEFROMCAPTURE supported, both physical monitors are covered, never virtual.
        let targets = select_target_monitors(&monitors, Some(r"\\.\DISPLAY1"), true);
        assert_eq!(targets.len(), 2);
        assert!(targets.iter().all(|m| !m.is_virtual));

        // Without WDA_EXCLUDEFROMCAPTURE support, the captured physical monitor is skipped so the
        // stream is never blacked out.
        let fallback = select_target_monitors(&monitors, Some(r"\\.\DISPLAY1"), false);
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].display_name, r"\\.\DISPLAY2");
    }

    #[test]
    fn state_machine_handles_multi_session_emergency_dismiss_and_teardown() {
        let mut state = CurtainState::default();
        assert!(!state.desired().active);

        // Start session 1 in Blank mode.
        let d = state.begin_stream("s1", PrivacyCurtainMode::Blank, "", Some("DISPLAY1".into()));
        assert!(d.active);
        assert_eq!(d.mode, PrivacyCurtainMode::Blank);

        // Emergency dismiss immediately lowers the curtain and latches dismissed.
        let (was_active, d) = state.emergency_dismiss();
        assert!(was_active);
        assert!(!d.active);
        assert!(d.emergency_dismissed);

        // A second concurrent session does NOT re-raise after emergency dismiss.
        let d = state.begin_stream("s2", PrivacyCurtainMode::Poster, "C:\\p.png", None);
        assert!(!d.active);
        assert!(d.emergency_dismissed);

        // User explicitly toggles Poster mode live -> clears dismiss latch.
        let d = state.set_override(PrivacyCurtainMode::Poster);
        assert!(d.active);
        assert_eq!(d.mode, PrivacyCurtainMode::Poster);
        assert!(!d.emergency_dismissed);

        // Ending s1 leaves s2 active.
        let d = state.end_stream("s1");
        assert!(d.active);

        // Ending last session tears down cleanly and resets all state.
        let d = state.end_stream("s2");
        assert!(!d.active);
        assert_eq!(d.mode, PrivacyCurtainMode::Off);
        assert!(!d.emergency_dismissed);
    }

    #[test]
    fn journal_round_trips_and_clears_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Journal::read(dir.path()), None);
        let j = Journal {
            mode: PrivacyCurtainMode::Poster,
            active_sessions: 1,
            updated_at_ms: 123456,
        };
        j.write(dir.path()).unwrap();
        assert_eq!(Journal::read(dir.path()), Some(j));
        Journal::clear(dir.path()).unwrap();
        assert_eq!(Journal::read(dir.path()), None);
        Journal::clear(dir.path()).unwrap();
    }
}
