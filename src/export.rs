use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;

use crate::dedup::{LogAggregator, LogEntry};

/// Supported export formats determined by file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Json,
    Markdown,
}

impl ExportFormat {
    /// Detects the export format from `path`'s extension (`.json` or `.md`).
    pub fn from_path(path: &Path) -> io::Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());

        match ext.as_deref() {
            Some("json") => Ok(Self::Json),
            Some("md") => Ok(Self::Markdown),
            Some(other) => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unsupported export extension '.{other}': expected .json or .md"),
            )),
            None => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "missing export file extension: expected .json or .md",
            )),
        }
    }
}

/// Serializable summary payload for JSON/Markdown export.
#[derive(Debug, Serialize)]
pub struct ExportSummary<'a> {
    pub total_seen: u64,
    pub matched_lines: u64,
    pub unique_templates: usize,
    pub entries: &'a [LogEntry],
}

impl<'a> ExportSummary<'a> {
    pub fn from_aggregator(agg: &'a LogAggregator, total_seen: u64) -> Self {
        Self {
            total_seen,
            matched_lines: agg.total_lines(),
            unique_templates: agg.unique_count(),
            entries: agg.entries(),
        }
    }
}

fn escape_md_cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ")
}

/// Renders the summary as a Markdown document with stats and a table.
pub fn render_markdown(summary: &ExportSummary<'_>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# log-pulse Summary\n");
    let _ = writeln!(out, "- **Total lines seen:** {}", summary.total_seen);
    let _ = writeln!(out, "- **Matched lines:** {}", summary.matched_lines);
    let _ = writeln!(out, "- **Unique templates:** {}\n", summary.unique_templates);

    if summary.entries.is_empty() {
        let _ = writeln!(out, "_No matching log entries._");
        return out;
    }

    let _ = writeln!(out, "| Count | Level | Template | First Sample | Last Sample |");
    let _ = writeln!(out, "| ---: | :--- | :--- | :--- | :--- |");

    for entry in summary.entries {
        let _ = writeln!(
            out,
            "| {} | {} | `{}` | `{}` | `{}` |",
            entry.count,
            entry.level.label().trim(),
            escape_md_cell(&entry.template),
            escape_md_cell(&entry.first_sample),
            escape_md_cell(&entry.last_sample),
        );
    }

    out
}

/// Writes the summary to `path` in the format determined by its extension.
pub fn export_summary(
    path: &Path,
    agg: &LogAggregator,
    total_seen: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let format = ExportFormat::from_path(path)?;
    let summary = ExportSummary::from_aggregator(agg, total_seen);

    let content = match format {
        ExportFormat::Json => serde_json::to_string_pretty(&summary)?,
        ExportFormat::Markdown => render_markdown(&summary),
    };

    fs::write(path, content)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{ExportFormat, export_summary};
    use crate::dedup::LogAggregator;

    fn temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("log_pulse_test_{nanos}_{name}"))
    }

    #[test]
    fn rejects_unsupported_extension() {
        let err = ExportFormat::from_path(PathBuf::from("summary.txt").as_path())
            .expect_err("should reject .txt");
        assert!(err.to_string().contains("unsupported export extension"));

        let err_none = ExportFormat::from_path(PathBuf::from("summary").as_path())
            .expect_err("should reject missing extension");
        assert!(err_none.to_string().contains("missing export file extension"));
    }

    #[test]
    fn exports_valid_json() {
        let mut agg = LogAggregator::new();
        agg.push("2026-12-03T10:00:01Z ERROR User 10 failed");
        agg.push("2026-12-03T10:00:02Z ERROR User 20 failed");

        let path = temp_path("report.json");
        export_summary(&path, &agg, 5).expect("json export should succeed");

        let raw = fs::read_to_string(&path).expect("read exported json");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid json");
        assert_eq!(parsed["total_seen"], 5);
        assert_eq!(parsed["matched_lines"], 2);
        assert_eq!(parsed["unique_templates"], 1);
        assert_eq!(parsed["entries"][0]["count"], 2);
        assert_eq!(parsed["entries"][0]["level"], "error");
        assert_eq!(
            parsed["entries"][0]["template"],
            "<TS> ERROR User <NUM> failed"
        );

        let _ = fs::remove_file(path);
    }

    #[test]
    fn exports_markdown_table() {
        let mut agg = LogAggregator::new();
        agg.push("WARN Disk | usage 95%");

        let path = temp_path("report.md");
        export_summary(&path, &agg, 1).expect("md export should succeed");

        let md = fs::read_to_string(&path).expect("read exported md");
        assert!(md.contains("# log-pulse Summary"));
        assert!(md.contains("| Count | Level | Template | First Sample | Last Sample |"));
        assert!(md.contains("| 1 | WARN | `WARN Disk \\| usage <NUM>%` |"));

        let _ = fs::remove_file(path);
    }
}
