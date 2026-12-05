use std::sync::OnceLock;

use clap::ValueEnum;
use colored::Colorize;
use regex::Regex;
use serde::Serialize;

/// Log severity level detected from a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Unknown,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// Short fixed-width label for display.
    pub fn label(self) -> &'static str {
        match self {
            LogLevel::Error => "ERROR",
            LogLevel::Warn => "WARN ",
            LogLevel::Info => "INFO ",
            LogLevel::Debug => "DEBUG",
            LogLevel::Unknown => "OTHER",
        }
    }

    /// Formats the level label, optionally with terminal colors.
    pub fn format_label(self, use_color: bool) -> String {
        let text = self.label();
        if !use_color {
            return text.to_string();
        }

        match self {
            LogLevel::Error => text.red().bold().to_string(),
            LogLevel::Warn => text.yellow().bold().to_string(),
            LogLevel::Info => text.green().to_string(),
            LogLevel::Debug => text.cyan().to_string(),
            LogLevel::Unknown => text.dimmed().to_string(),
        }
    }
}

/// Minimum log level accepted by the `--level` CLI flag.
#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl From<MinLevel> for LogLevel {
    fn from(value: MinLevel) -> Self {
        match value {
            MinLevel::Debug => LogLevel::Debug,
            MinLevel::Info => LogLevel::Info,
            MinLevel::Warn => LogLevel::Warn,
            MinLevel::Error => LogLevel::Error,
        }
    }
}

fn level_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:ERROR|ERR|FATAL|WARN|WARNING|INFO|DEBUG|TRACE)\b")
            .expect("valid level regex")
    })
}

/// Detects the log level from common markers using word boundaries to avoid
/// false positives inside unrelated words (e.g. "information").
pub fn detect_level(line: &str) -> LogLevel {
    let Some(m) = level_regex().find(line) else {
        return LogLevel::Unknown;
    };

    match m.as_str().to_ascii_uppercase().as_str() {
        "ERROR" | "ERR" | "FATAL" => LogLevel::Error,
        "WARN" | "WARNING" => LogLevel::Warn,
        "INFO" => LogLevel::Info,
        "DEBUG" | "TRACE" => LogLevel::Debug,
        _ => LogLevel::Unknown,
    }
}

/// Filter criteria for incoming log lines.
#[derive(Debug, Clone, Default)]
pub struct LogFilter {
    min_level: Option<LogLevel>,
    substring: Option<String>,
    substring_lower: Option<String>,
    ignore_case: bool,
}

impl LogFilter {
    pub fn new(min_level: Option<MinLevel>, substring: Option<String>, ignore_case: bool) -> Self {
        let substring_lower = if ignore_case {
            substring.as_ref().map(|s| s.to_lowercase())
        } else {
            None
        };

        Self {
            min_level: min_level.map(LogLevel::from),
            substring,
            substring_lower,
            ignore_case,
        }
    }

    /// Returns `true` if a line with `level` passes both level and substring filters.
    pub fn matches(&self, line: &str, level: LogLevel) -> bool {
        if let Some(min) = self.min_level
            && level < min
        {
            return false;
        }

        if let Some(ref sub) = self.substring {
            if self.ignore_case {
                if let Some(ref sub_lower) = self.substring_lower {
                    return line.to_lowercase().contains(sub_lower);
                }
            } else {
                return line.contains(sub);
            }
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::{LogFilter, LogLevel, MinLevel, detect_level};

    #[test]
    fn detects_standard_levels() {
        assert_eq!(detect_level("2026-12-03 ERROR failed"), LogLevel::Error);
        assert_eq!(detect_level("[FATAL] panic"), LogLevel::Error);
        assert_eq!(detect_level("level=err msg=bad"), LogLevel::Error);
        assert_eq!(detect_level("WARN: disk almost full"), LogLevel::Warn);
        assert_eq!(detect_level("[WARNING] deprecated"), LogLevel::Warn);
        assert_eq!(detect_level("INFO server started"), LogLevel::Info);
        assert_eq!(detect_level("DEBUG payload={}"), LogLevel::Debug);
        assert_eq!(detect_level("trace: entering"), LogLevel::Debug);
    }

    #[test]
    fn avoids_false_positives_inside_words() {
        assert_eq!(detect_level("User requested information"), LogLevel::Unknown);
        assert_eq!(detect_level("No errors or warnings found"), LogLevel::Unknown);
        assert_eq!(detect_level("debugging_mode=off"), LogLevel::Unknown);
    }

    #[test]
    fn picks_earliest_marker_in_line() {
        assert_eq!(
            detect_level("2026-12-03 INFO recovered from previous error"),
            LogLevel::Info
        );
        assert_eq!(
            detect_level("2026-12-03 ERROR failed to read info"),
            LogLevel::Error
        );
    }

    #[test]
    fn filters_by_min_level() {
        let filter = LogFilter::new(Some(MinLevel::Warn), None, false);
        assert!(!filter.matches("plain line", LogLevel::Unknown));
        assert!(!filter.matches("DEBUG x", LogLevel::Debug));
        assert!(!filter.matches("INFO x", LogLevel::Info));
        assert!(filter.matches("WARN x", LogLevel::Warn));
        assert!(filter.matches("ERROR x", LogLevel::Error));
    }

    #[test]
    fn filters_by_substring_case_sensitive_and_insensitive() {
        let sensitive = LogFilter::new(None, Some("Timeout".to_string()), false);
        assert!(sensitive.matches("ERROR Timeout occurred", LogLevel::Error));
        assert!(!sensitive.matches("ERROR timeout occurred", LogLevel::Error));

        let insensitive = LogFilter::new(None, Some("Timeout".to_string()), true);
        assert!(insensitive.matches("ERROR timeout occurred", LogLevel::Error));
        assert!(!insensitive.matches("ERROR connection refused", LogLevel::Error));
    }

    #[test]
    fn combines_level_and_substring_filters() {
        let filter = LogFilter::new(Some(MinLevel::Error), Some("db".to_string()), true);
        assert!(!filter.matches("WARN DB slow", LogLevel::Warn));
        assert!(!filter.matches("ERROR network down", LogLevel::Error));
        assert!(filter.matches("ERROR DB connection lost", LogLevel::Error));
    }
}
