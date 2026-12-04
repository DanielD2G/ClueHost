//! Pure logic of the Logs page: the lines read with `logs.read`, capped at the last
//! [`MAX_LINES`], the level filter, the search and the export text.

use serde_json::{json, Value};
use std::collections::VecDeque;

pub const TITLE: &str = "Logs";
pub const EXPORT: &str = "Export…";
pub const SEARCH_PLACEHOLDER: &str = "Search";
pub const JUMP_TO_LATEST: &str = "Jump to latest";
pub const EMPTY_LOG: &str = "No log lines yet.";
pub const NO_MATCHES: &str = "No lines match.";
pub const EXPORTED: &str = "Log saved.";
pub const DISCONNECTED_HINT: &str = "Not connected to the host. Showing the last lines received.";
/// Tracks the last `logs.read` error so a persistent one is logged once, not every second.
#[derive(Debug, Default)]
pub struct ErrorLog {
    last: Option<String>,
}

impl ErrorLog {
    /// True when `text` differs from the error logged last, and should be printed.
    pub fn should_log(&mut self, text: &str) -> bool {
        if self.last.as_deref() == Some(text) {
            return false;
        }
        self.last = Some(text.to_owned());
        true
    }

    /// A good read ends the streak: the same error later is news again.
    pub fn clear(&mut self) {
        self.last = None;
    }
}
pub const EXPORT_FAILED: &str = "Couldn't save the file.";
/// The file name the save dialog suggests.
pub const EXPORT_FILE_NAME: &str = "cluehost-log.txt";

/// The page keeps this many lines; older ones drop off the top.
pub const MAX_LINES: usize = 5000;

/// A log level, from least to most severe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Verbose,
    Debug,
    Info,
    Warning,
    Error,
    Fatal,
}

impl Level {
    /// The host's level name, in any case. An unknown name reads as Info.
    pub fn parse(name: &str) -> Level {
        match name.trim().to_ascii_lowercase().as_str() {
            "verbose" | "trace" => Level::Verbose,
            "debug" => Level::Debug,
            "warning" | "warn" => Level::Warning,
            "error" => Level::Error,
            "fatal" => Level::Fatal,
            _ => Level::Info,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Level::Verbose => "Verbose",
            Level::Debug => "Debug",
            Level::Info => "Info",
            Level::Warning => "Warning",
            Level::Error => "Error",
            Level::Fatal => "Fatal",
        }
    }

    /// Warning, error and fatal lines get the warning glyph.
    pub fn is_problem(self) -> bool {
        self >= Level::Warning
    }
}

/// The level filter chips. Each one shows its level and the more severe ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelFilter {
    All,
    Info,
    Warnings,
    Errors,
}

impl LevelFilter {
    pub const ALL: [LevelFilter; 4] = [
        LevelFilter::All,
        LevelFilter::Info,
        LevelFilter::Warnings,
        LevelFilter::Errors,
    ];

    pub fn label(self) -> &'static str {
        match self {
            LevelFilter::All => "All",
            LevelFilter::Info => "Info",
            LevelFilter::Warnings => "Warnings",
            LevelFilter::Errors => "Errors",
        }
    }

    pub fn accepts(self, level: Level) -> bool {
        match self {
            LevelFilter::All => true,
            LevelFilter::Info => level >= Level::Info,
            LevelFilter::Warnings => level >= Level::Warning,
            LevelFilter::Errors => level >= Level::Error,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub level: Level,
    pub text: String,
    /// `text` in lowercase, for the search.
    lower: String,
}

impl LogLine {
    pub fn new(level: Level, text: impl Into<String>) -> Self {
        let text = text.into();
        let lower = text.to_lowercase();
        LogLine { level, text, lower }
    }
}

/// The lines read so far and where the next `logs.read` starts.
#[derive(Debug, Default)]
pub struct LogModel {
    lines: VecDeque<LogLine>,
    next_offset: Option<u64>,
    file_id: Option<String>,
}

impl LogModel {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn line(&self, index: usize) -> Option<&LogLine> {
        self.lines.get(index)
    }

    /// Arguments of the next `logs.read`: empty for the first read (the host sends the tail).
    pub fn read_args(&self) -> Value {
        match (self.next_offset, &self.file_id) {
            (Some(offset), Some(file_id)) => json!({ "offset": offset, "file_id": file_id }),
            _ => json!({}),
        }
    }

    /// Adds a line, dropping the oldest past [`MAX_LINES`].
    pub fn push(&mut self, line: LogLine) {
        self.lines.push_back(line);
        while self.lines.len() > MAX_LINES {
            self.lines.pop_front();
        }
    }

    pub fn reset(&mut self) {
        self.lines.clear();
    }

    /// Forgets where the next read starts, keeping the lines on screen. Called when the host
    /// connection drops: the host may come back as a new process whose log reuses the name,
    /// so the next read asks for the tail again.
    pub fn forget_position(&mut self) {
        self.next_offset = None;
        self.file_id = None;
    }

    /// Applies a `logs.read` answer `{next_offset, file_id, reset, lines:[{level,text}]}`.
    /// Returns whether the lines changed, or `None` for an answer that doesn't parse.
    pub fn apply(&mut self, v: &Value) -> Option<bool> {
        let next_offset = v.get("next_offset")?.as_u64()?;
        let file_id = v.get("file_id")?.as_str()?.to_owned();
        let reset = v.get("reset").and_then(Value::as_bool).unwrap_or(false);
        let lines = v.get("lines")?.as_array()?;
        let mut changed = false;
        if reset && !self.lines.is_empty() {
            self.reset();
            changed = true;
        }
        for line in lines {
            let level = line.get("level").and_then(Value::as_str).unwrap_or("");
            let text = line.get("text").and_then(Value::as_str).unwrap_or("");
            self.push(LogLine::new(Level::parse(level), text));
            changed = true;
        }
        self.next_offset = Some(next_offset);
        self.file_id = Some(file_id);
        Some(changed)
    }

    /// Indices of the lines that pass `filter` and contain `query` (any case).
    pub fn filtered(&self, filter: LevelFilter, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| filter.accepts(l.level) && l.lower.contains(&query))
            .map(|(i, _)| i)
            .collect()
    }

    /// How many lines each level filter shows with `query` ([`LevelFilter::ALL`] order),
    /// in one pass.
    pub fn counts(&self, query: &str) -> [usize; 4] {
        let query = query.trim().to_lowercase();
        let mut out = [0; 4];
        for l in self.lines.iter().filter(|l| l.lower.contains(&query)) {
            for (n, f) in out.iter_mut().zip(LevelFilter::ALL) {
                if f.accepts(l.level) {
                    *n += 1;
                }
            }
        }
        out
    }

    /// The lines at `indices`, one per line as "Level: text", for the export file.
    pub fn export_text(&self, indices: &[usize]) -> String {
        let mut out = String::new();
        for line in indices.iter().filter_map(|&i| self.lines.get(i)) {
            out.push_str(line.level.label());
            out.push_str(": ");
            out.push_str(&line.text);
            out.push_str("\r\n");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_error_logs_once_until_it_changes() {
        let mut log = ErrorLog::default();
        assert!(log.should_log("a"));
        assert!(!log.should_log("a"));
        assert!(log.should_log("b"));
        log.clear();
        assert!(log.should_log("b"));
    }

    fn chunk(offset: u64, file: &str, reset: bool, lines: &[(&str, &str)]) -> Value {
        json!({
            "next_offset": offset,
            "file_id": file,
            "reset": reset,
            "lines": lines.iter().map(|(l, t)| json!({ "level": l, "text": t })).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn appends_and_caps_5000() {
        let mut m = LogModel::default();
        assert_eq!(m.read_args(), json!({}));
        let first: Vec<(String, String)> = (0..3000)
            .map(|i| ("info".to_owned(), format!("line {i}")))
            .collect();
        let refs: Vec<(&str, &str)> = first
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        assert_eq!(m.apply(&chunk(100, "a.log", true, &refs)), Some(true));
        assert_eq!(m.len(), 3000);
        assert_eq!(m.read_args(), json!({ "offset": 100, "file_id": "a.log" }));
        let second: Vec<(String, String)> = (3000..6500)
            .map(|i| ("info".to_owned(), format!("line {i}")))
            .collect();
        let refs: Vec<(&str, &str)> = second
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        assert_eq!(m.apply(&chunk(200, "a.log", false, &refs)), Some(true));
        assert_eq!(m.len(), MAX_LINES);
        assert_eq!(m.line(0).unwrap().text, "line 1500");
        assert_eq!(m.line(MAX_LINES - 1).unwrap().text, "line 6499");
        // Nothing new: no change, offsets still advance.
        assert_eq!(m.apply(&chunk(200, "a.log", false, &[])), Some(false));
        assert_eq!(m.apply(&json!({ "lines": [] })), None);
    }

    #[test]
    fn reset_clears_lines() {
        let mut m = LogModel::default();
        m.apply(&chunk(
            10,
            "a.log",
            false,
            &[("info", "old 1"), ("info", "old 2")],
        ));
        assert_eq!(m.len(), 2);
        // A new session file: the host says reset and sends the new tail.
        assert_eq!(
            m.apply(&chunk(5, "b.log", true, &[("info", "new")])),
            Some(true)
        );
        assert_eq!(m.len(), 1);
        assert_eq!(m.line(0).unwrap().text, "new");
        assert_eq!(m.read_args(), json!({ "offset": 5, "file_id": "b.log" }));
        // A reset with nothing new still empties the view.
        assert_eq!(m.apply(&chunk(0, "c.log", true, &[])), Some(true));
        assert!(m.is_empty());
    }

    #[test]
    fn filter_by_level_groups() {
        let mut m = LogModel::default();
        m.apply(&chunk(
            1,
            "a",
            false,
            &[
                ("Verbose", "v"),
                ("Debug", "d"),
                ("Info", "i"),
                ("Warning", "w"),
                ("Error", "e"),
                ("Fatal", "f"),
                ("weird", "u"),
            ],
        ));
        assert_eq!(m.filtered(LevelFilter::All, ""), vec![0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(m.filtered(LevelFilter::Info, ""), vec![2, 3, 4, 5, 6]);
        assert_eq!(m.filtered(LevelFilter::Warnings, ""), vec![3, 4, 5]);
        assert_eq!(m.filtered(LevelFilter::Errors, ""), vec![4, 5]);
        assert!(Level::parse("warning").is_problem());
        assert!(Level::parse("FATAL").is_problem());
        assert!(!Level::parse("info").is_problem());
        assert_eq!(Level::parse("weird"), Level::Info);
    }

    #[test]
    fn search_is_case_insensitive() {
        let mut m = LogModel::default();
        m.apply(&chunk(
            1,
            "a",
            false,
            &[
                ("info", "NVENC encoder ready"),
                ("warning", "nvenc: slow frame"),
                ("info", "Audio sink set"),
            ],
        ));
        assert_eq!(m.filtered(LevelFilter::All, "NvEnc"), vec![0, 1]);
        assert_eq!(m.filtered(LevelFilter::Warnings, "nvenc"), vec![1]);
        assert_eq!(m.filtered(LevelFilter::All, "  audio "), vec![2]);
        assert!(m.filtered(LevelFilter::All, "missing").is_empty());
    }

    #[test]
    fn export_text_joins_filtered() {
        let mut m = LogModel::default();
        m.apply(&chunk(
            1,
            "a",
            false,
            &[("info", "one"), ("error", "two"), ("info", "three")],
        ));
        let idx = m.filtered(LevelFilter::Errors, "");
        assert_eq!(m.export_text(&idx), "Error: two\r\n");
        let idx = m.filtered(LevelFilter::All, "");
        assert_eq!(
            m.export_text(&idx),
            "Info: one\r\nError: two\r\nInfo: three\r\n"
        );
        assert_eq!(m.export_text(&[]), "");
    }

    #[test]
    fn forget_position_keeps_lines_and_asks_for_the_tail() {
        let mut m = LogModel::default();
        m.apply(&chunk(100, "a.log#1.2-0", true, &[("info", "one")]));
        assert_eq!(
            m.read_args(),
            json!({ "offset": 100, "file_id": "a.log#1.2-0" })
        );
        m.forget_position();
        assert_eq!(m.read_args(), json!({}));
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn counts_follow_the_filters_and_the_search() {
        let mut m = LogModel::default();
        for (level, text) in [
            (Level::Debug, "nvenc bitrate"),
            (Level::Info, "Client paired"),
            (Level::Warning, "Audio sink not found"),
            (Level::Error, "DXGI access lost"),
        ] {
            m.push(LogLine::new(level, text));
        }
        assert_eq!(m.counts(""), [4, 3, 2, 1]);
        assert_eq!(m.counts("AUDIO"), [1, 1, 1, 0]);
        assert_eq!(m.counts("nothing"), [0, 0, 0, 0]);
        // The same as the filtered lists.
        for (n, f) in m.counts("a").into_iter().zip(LevelFilter::ALL) {
            assert_eq!(n, m.filtered(f, "a").len());
        }
    }
}
