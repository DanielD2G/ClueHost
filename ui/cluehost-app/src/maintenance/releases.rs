//! The update check: GitHub's latest release against the host version. `classify` is pure;
//! `check` does the one blocking request and must run off the UI thread.

use serde_json::Value;
use std::time::Duration;

const LATEST_URL: &str = "https://api.github.com/repos/DanielD2G/ClueHost/releases/latest";
const USER_AGENT: &str = "ClueHost-App";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseCheck {
    /// The host version, which is the latest or newer.
    UpToDate(String),
    Available {
        tag: String,
        url: String,
    },
    NoReleases,
    Failed,
}

impl ReleaseCheck {
    pub fn text(&self) -> String {
        match self {
            ReleaseCheck::UpToDate(version) => format!("You're up to date ({version})."),
            ReleaseCheck::Available { tag, .. } => format!("Version {tag} is available."),
            ReleaseCheck::NoReleases => "No releases published yet.".to_owned(),
            ReleaseCheck::Failed => "Couldn't check for updates.".to_owned(),
        }
    }
}

/// Reads GitHub's answer to `GET /releases/latest`: 404 means nothing is published yet;
/// a 200 with a `tag_name` newer than `host_version` is an update.
pub fn classify(host_version: &str, status: u16, body: Option<&Value>) -> ReleaseCheck {
    match status {
        404 => ReleaseCheck::NoReleases,
        200 => {
            let Some(body) = body else {
                return ReleaseCheck::Failed;
            };
            let tag = body.get("tag_name").and_then(Value::as_str);
            // Only a GitHub page is ever opened from here.
            let url = body
                .get("html_url")
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("https://github.com/"));
            let (Some(tag), Some(url)) = (tag, url) else {
                return ReleaseCheck::Failed;
            };
            let (Some(latest), Some(current)) = (parse_version(tag), parse_version(host_version))
            else {
                return ReleaseCheck::Failed;
            };
            if newer(&latest, &current) {
                ReleaseCheck::Available {
                    tag: tag.to_owned(),
                    url: url.to_owned(),
                }
            } else {
                ReleaseCheck::UpToDate(host_version.to_owned())
            }
        }
        _ => ReleaseCheck::Failed,
    }
}

/// A version's numbers and whether it carries a prerelease suffix ("0.1.0-rc.1").
#[derive(Debug, PartialEq, Eq)]
struct Version {
    parts: Vec<u64>,
    prerelease: bool,
}

/// "v0.1.0-rc.1" → [0, 1, 0], prerelease. A leading `v` is dropped; each dot-separated part
/// counts by its leading digits ("1-test" is 1), and the parts end at the first one without
/// any. A `-` right after the numbers marks a prerelease; `+build` metadata doesn't.
fn parse_version(text: &str) -> Option<Version> {
    let text = text.trim();
    let text = text
        .strip_prefix('v')
        .or_else(|| text.strip_prefix('V'))
        .unwrap_or(text);
    let mut parts = Vec::new();
    let mut prerelease = false;
    for part in text.split('.') {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            break;
        }
        parts.push(digits.parse().ok()?);
        if digits.len() != part.len() {
            prerelease = part[digits.len()..].starts_with('-');
            break; // "1-test": a suffix ends the numeric part
        }
    }
    (!parts.is_empty()).then_some(Version { parts, prerelease })
}

/// Compares part by part; a missing part counts as 0 (2026.12 == 2026.12.0). With the same
/// numbers, a final release is newer than a prerelease of it (0.1.0 > 0.1.0-rc.1), so a
/// release candidate hears about its final. `/releases/latest` never returns a prerelease.
fn newer(a: &Version, b: &Version) -> bool {
    let (a_parts, b_parts) = (&a.parts, &b.parts);
    let len = a_parts.len().max(b_parts.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    for i in 0..len {
        match at(a_parts, i).cmp(&at(b_parts, i)) {
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {}
        }
    }
    b.prerelease && !a.prerelease
}

/// The request, blocking for up to 10 s. Any network or TLS error is `Failed`.
pub fn check(host_version: &str) -> ReleaseCheck {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .build()
        .into();
    let response = agent
        .get(LATEST_URL)
        .header("Accept", "application/vnd.github+json")
        .call();
    match response {
        Ok(mut response) => {
            let status = response.status().as_u16();
            let body: Option<Value> = if status == 200 {
                response.body_mut().read_json().ok()
            } else {
                None
            };
            classify(host_version, status, body.as_ref())
        }
        Err(e) => {
            eprintln!("update check: {e}");
            ReleaseCheck::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str) -> Value {
        json!({ "tag_name": tag, "html_url": format!("https://github.com/DanielD2G/ClueHost/releases/tag/{tag}") })
    }

    #[test]
    fn classify_404_is_no_releases() {
        assert_eq!(classify("2026.12.1", 404, None), ReleaseCheck::NoReleases);
        assert_eq!(
            classify("2026.12.1", 404, Some(&json!({ "message": "Not Found" }))),
            ReleaseCheck::NoReleases
        );
        assert_eq!(
            ReleaseCheck::NoReleases.text(),
            "No releases published yet."
        );
    }

    #[test]
    fn classify_newer_tag_is_available() {
        let check = classify("2026.12.1", 200, Some(&release("v2026.12.2")));
        assert_eq!(
            check,
            ReleaseCheck::Available {
                tag: "v2026.12.2".into(),
                url: "https://github.com/DanielD2G/ClueHost/releases/tag/v2026.12.2".into(),
            }
        );
        assert_eq!(check.text(), "Version v2026.12.2 is available.");
        // Numeric, not text: 10 > 9; an extra part is newer; a suffix doesn't matter.
        assert!(matches!(
            classify("2026.9.0", 200, Some(&release("2026.10.0"))),
            ReleaseCheck::Available { .. }
        ));
        assert!(matches!(
            classify("2026.12", 200, Some(&release("v2026.12.1"))),
            ReleaseCheck::Available { .. }
        ));
        assert!(matches!(
            classify("2026.12.1-test", 200, Some(&release("v2027.1.0"))),
            ReleaseCheck::Available { .. }
        ));
    }

    #[test]
    fn classify_same_or_older_is_up_to_date() {
        let same = classify("2026.12.1", 200, Some(&release("v2026.12.1")));
        assert_eq!(same, ReleaseCheck::UpToDate("2026.12.1".into()));
        assert_eq!(same.text(), "You're up to date (2026.12.1).");
        assert_eq!(
            classify("2026.12.1", 200, Some(&release("v2026.11.30"))),
            ReleaseCheck::UpToDate("2026.12.1".into())
        );
        assert_eq!(
            classify("2026.12.0", 200, Some(&release("2026.12"))),
            ReleaseCheck::UpToDate("2026.12.0".into())
        );
        assert_eq!(
            classify("v0.1.0", 200, Some(&release("V0.1.0-rc.1"))),
            ReleaseCheck::UpToDate("v0.1.0".into())
        );
        assert_eq!(
            classify("0.1.0+abc", 200, Some(&release("v0.1.0"))),
            ReleaseCheck::UpToDate("0.1.0+abc".into())
        );
        assert_eq!(
            classify("0.1.0", 200, Some(&release("v0.1.0"))),
            ReleaseCheck::UpToDate("0.1.0".into())
        );
    }

    #[test]
    fn classify_final_after_release_candidate_is_available() {
        assert!(matches!(
            classify("0.1.0-rc.1", 200, Some(&release("v0.1.0"))),
            ReleaseCheck::Available { .. }
        ));
        assert!(matches!(
            classify("v2026.12.1-test", 200, Some(&release("V2026.12.1"))),
            ReleaseCheck::Available { .. }
        ));
        assert_eq!(
            classify("0.2.0-rc.1", 200, Some(&release("v0.1.0"))),
            ReleaseCheck::UpToDate("0.2.0-rc.1".into())
        );
    }

    #[test]
    fn classify_garbage_is_failed() {
        assert_eq!(classify("2026.12.1", 200, None), ReleaseCheck::Failed);
        assert_eq!(
            classify("2026.12.1", 200, Some(&json!({ "nope": 1 }))),
            ReleaseCheck::Failed
        );
        assert_eq!(
            classify("2026.12.1", 200, Some(&release("latest"))),
            ReleaseCheck::Failed
        );
        assert_eq!(
            classify("unknown", 200, Some(&release("v2026.12.1"))),
            ReleaseCheck::Failed
        );
        assert_eq!(
            classify(
                "2026.12.1",
                200,
                Some(&json!({ "tag_name": 5, "html_url": "x" }))
            ),
            ReleaseCheck::Failed
        );
        assert_eq!(
            classify(
                "2026.12.1",
                200,
                Some(&json!({ "tag_name": "v2027.1.0", "html_url": "https://example.com/x" }))
            ),
            ReleaseCheck::Failed
        );
        assert_eq!(classify("2026.12.1", 403, None), ReleaseCheck::Failed);
        assert_eq!(classify("2026.12.1", 500, None), ReleaseCheck::Failed);
        assert_eq!(ReleaseCheck::Failed.text(), "Couldn't check for updates.");
    }
}
