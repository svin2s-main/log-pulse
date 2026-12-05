use std::path::PathBuf;

use clap::Parser;

use crate::level::MinLevel;

/// CLI arguments for log-pulse.
#[derive(Parser, Debug)]
#[command(name = "log-pulse", version, about = "Stream, normalize, and inspect log lines from stdin or a file")]
pub struct Cli {
    /// Read log lines from a file instead of stdin.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,

    /// Keep waiting for new lines appended to --file until Ctrl+C.
    #[arg(long, short = 'f', requires = "file")]
    pub follow: bool,

    /// Export final summary to a .json or .md file on completion.
    #[arg(long, value_name = "PATH")]
    pub export: Option<PathBuf>,

    /// Output matching lines as-is without aggregation.
    #[arg(long)]
    pub raw: bool,

    /// Print total processed line count on EOF or Ctrl+C.
    #[arg(long)]
    pub stats: bool,

    /// Show only entries at or above this log level.
    #[arg(long, value_enum)]
    pub level: Option<MinLevel>,

    /// Show only lines containing this substring.
    #[arg(long)]
    pub filter: Option<String>,

    /// Perform case-insensitive substring matching for --filter.
    #[arg(long, short = 'i')]
    pub ignore_case: bool,

    /// Live terminal refresh interval in milliseconds.
    #[arg(long, default_value_t = 300)]
    pub interval_ms: u64,

    /// Disable colored output.
    #[arg(long)]
    pub no_color: bool,
}
