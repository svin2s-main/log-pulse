use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, IsTerminal, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use crate::cli::Cli;
use crate::dedup::LogAggregator;
use crate::export::{ExportFormat, export_summary};
use crate::level::{LogFilter, detect_level};

const MAX_LIVE_ENTRIES: usize = 20;
const FOLLOW_POLL_MS: u64 = 100;

struct SharedState {
    aggregator: LogAggregator,
    total_seen: u64,
    done: bool,
    interrupted: bool,
    dirty: bool,
    error: Option<io::Error>,
}

impl SharedState {
    fn new() -> Self {
        Self {
            aggregator: LogAggregator::new(),
            total_seen: 0,
            done: false,
            interrupted: false,
            dirty: false,
            error: None,
        }
    }
}

fn print_raw_stats(total: u64) {
    eprintln!("Processed lines: {total}");
}

fn write_line_handling_pipe<W: Write>(writer: &mut W, text: &str) -> io::Result<bool> {
    match writeln!(writer, "{text}") {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(err) => Err(err),
    }
}

/// Clears `line_count` previously printed lines in a TTY.
fn clear_live_block<W: Write>(writer: &mut W, line_count: usize) -> io::Result<()> {
    if line_count > 0 {
        write!(writer, "\x1b[{line_count}A\x1b[J")?;
        writer.flush()?;
    }
    Ok(())
}

/// Renders a compact live summary and returns the number of lines written.
fn render_live_summary<W: Write>(
    writer: &mut W,
    agg: &LogAggregator,
    total_seen: u64,
    use_color: bool,
) -> io::Result<usize> {
    let mut lines_written = 0usize;
    let entries = agg.entries();
    let shown = entries.len().min(MAX_LIVE_ENTRIES);

    for entry in &entries[..shown] {
        let lvl = entry.level.format_label(use_color);
        let line = format!(
            "[x{}] {} {} | last: {}",
            entry.count, lvl, entry.template, entry.last_sample
        );
        if !write_line_handling_pipe(writer, &line)? {
            return Ok(lines_written);
        }
        lines_written += 1;
    }

    if entries.len() > MAX_LIVE_ENTRIES {
        let remaining = entries.len() - MAX_LIVE_ENTRIES;
        let more = format!("... and {remaining} more unique templates");
        if !write_line_handling_pipe(writer, &more)? {
            return Ok(lines_written);
        }
        lines_written += 1;
    }

    let status = format!(
        "--- Live: {} matched / {} seen | {} unique templates ---",
        agg.total_lines(),
        total_seen,
        agg.unique_count()
    );
    if write_line_handling_pipe(writer, &status)? {
        lines_written += 1;
    }
    writer.flush()?;
    Ok(lines_written)
}

/// Prints the final grouped summary and overall statistics.
fn print_final_summary<W: Write>(
    writer: &mut W,
    agg: &LogAggregator,
    total_seen: u64,
    use_color: bool,
) -> io::Result<()> {
    for entry in agg.entries() {
        let lvl = entry.level.format_label(use_color);
        let header = format!("[x{}] {} {}", entry.count, lvl, entry.template);
        let sample = format!("  sample: {}", entry.last_sample);

        if !write_line_handling_pipe(writer, &header)? {
            return Ok(());
        }
        if !write_line_handling_pipe(writer, &sample)? {
            return Ok(());
        }
    }

    writer.flush()?;
    eprintln!(
        "Processed lines: {} (matched: {}) | Unique templates: {}",
        total_seen,
        agg.total_lines(),
        agg.unique_count()
    );
    Ok(())
}

/// Feeds lines from any `BufRead` into `on_line` until EOF.
fn read_all_lines<R: BufRead, F>(reader: R, mut on_line: F) -> io::Result<()>
where
    F: FnMut(String) -> io::Result<bool>,
{
    for line_result in reader.lines() {
        let line = match line_result {
            Ok(l) => l,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };

        if !on_line(line)? {
            return Ok(());
        }
    }
    Ok(())
}

/// Tails `path`, reading new lines as they are appended and resetting to offset 0
/// if the file is truncated or rotated, until `stop` becomes `true`.
fn follow_file<F>(path: &Path, stop: &AtomicBool, mut on_line: F) -> io::Result<()>
where
    F: FnMut(String) -> io::Result<bool>,
{
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut pos: u64 = 0;
    let mut buf = String::new();

    while !stop.load(Ordering::Acquire) {
        buf.clear();
        let bytes = match reader.read_line(&mut buf) {
            Ok(n) => n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };

        if bytes > 0 {
            pos += bytes as u64;
            while buf.ends_with(['\n', '\r']) {
                buf.pop();
            }
            let line = std::mem::take(&mut buf);
            if !on_line(line)? {
                return Ok(());
            }
            continue;
        }

        // At EOF: check if the file was truncated or replaced on disk.
        let disk_len = fs::metadata(path).map(|m| m.len()).unwrap_or(pos);
        if disk_len < pos {
            if let Ok(new_file) = File::open(path) {
                reader = BufReader::new(new_file);
            } else {
                reader.seek(SeekFrom::Start(0))?;
            }
            pos = 0;
            continue;
        }

        thread::sleep(Duration::from_millis(FOLLOW_POLL_MS));
    }

    Ok(())
}

fn finish_export(
    export_path: Option<&Path>,
    agg: &LogAggregator,
    total_seen: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(path) = export_path {
        export_summary(path, agg, total_seen)?;
        eprintln!("Exported summary to {}", path.display());
    }
    Ok(())
}

fn run_raw(cli: &Cli, filter: &LogFilter) -> Result<(), Box<dyn std::error::Error>> {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_handler = Arc::clone(&stop);

    ctrlc::set_handler(move || {
        stop_handler.store(true, Ordering::Release);
    })?;

    let mut total_seen: u64 = 0;
    let mut matched_count: u64 = 0;
    let mut export_agg = cli.export.as_ref().map(|_| LogAggregator::new());
    let stdout = io::stdout();
    let mut out = stdout.lock();

    let handle_line = |line: String| -> io::Result<bool> {
        total_seen += 1;
        let level = detect_level(&line);
        if !filter.matches(&line, level) {
            return Ok(true);
        }

        matched_count += 1;
        if let Some(ref mut agg) = export_agg {
            agg.push_with_level(&line, level);
        }
        write_line_handling_pipe(&mut out, &line)
    };

    if let Some(ref path) = cli.file {
        if cli.follow {
            follow_file(path, &stop, handle_line)?;
        } else {
            let file = File::open(path)?;
            read_all_lines(BufReader::new(file), handle_line)?;
        }
    } else {
        let stdin = io::stdin();
        read_all_lines(stdin.lock(), handle_line)?;
    }

    if cli.stats {
        print_raw_stats(matched_count);
    }

    if let Some(ref agg) = export_agg {
        finish_export(cli.export.as_deref(), agg, total_seen)?;
    }

    Ok(())
}

fn run_live_dedup(
    cli: &Cli,
    filter: LogFilter,
    is_tty: bool,
    use_color: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let shared = Arc::new((Mutex::new(SharedState::new()), Condvar::new()));
    let stop = Arc::new(AtomicBool::new(false));

    let ctrlc_shared = Arc::clone(&shared);
    let ctrlc_stop = Arc::clone(&stop);
    ctrlc::set_handler(move || {
        ctrlc_stop.store(true, Ordering::Release);
        let (lock, cvar) = &*ctrlc_shared;
        if let Ok(mut state) = lock.lock() {
            state.interrupted = true;
            cvar.notify_all();
        }
    })?;

    let file_path = cli.file.clone();
    let follow = cli.follow;
    let reader_shared = Arc::clone(&shared);
    let reader_stop = Arc::clone(&stop);

    thread::spawn(move || {
        let (lock, cvar) = &*reader_shared;

        let mut on_line = |line: String| -> io::Result<bool> {
            let level = detect_level(&line);
            let matched = filter.matches(&line, level);

            if let Ok(mut state) = lock.lock() {
                state.total_seen += 1;
                if matched {
                    state.aggregator.push_with_level(&line, level);
                    state.dirty = true;
                }
            }
            Ok(true)
        };

        let result = if let Some(ref path) = file_path {
            if follow {
                follow_file(path, &reader_stop, &mut on_line)
            } else {
                File::open(path).and_then(|f| read_all_lines(BufReader::new(f), &mut on_line))
            }
        } else {
            let stdin = io::stdin();
            read_all_lines(stdin.lock(), &mut on_line)
        };

        if let Ok(mut state) = lock.lock() {
            if let Err(err) = result {
                state.error = Some(err);
            }
            state.done = true;
            cvar.notify_all();
        }
    });

    let (lock, cvar) = &*shared;
    let interval = Duration::from_millis(cli.interval_ms.max(1));
    let mut prev_live_lines = 0usize;

    let mut state = lock
        .lock()
        .map_err(|_| io::Error::other("shared state lock poisoned"))?;

    if is_tty {
        while !state.done && !state.interrupted {
            let (guard, _) = cvar
                .wait_timeout(state, interval)
                .map_err(|_| io::Error::other("shared state lock poisoned"))?;
            state = guard;

            if state.done || state.interrupted {
                break;
            }

            if state.dirty {
                let stdout = io::stdout();
                let mut out = stdout.lock();
                clear_live_block(&mut out, prev_live_lines)?;
                prev_live_lines =
                    render_live_summary(&mut out, &state.aggregator, state.total_seen, use_color)?;
                state.dirty = false;
            }
        }
    } else {
        while !state.done && !state.interrupted {
            state = cvar
                .wait(state)
                .map_err(|_| io::Error::other("shared state lock poisoned"))?;
        }
    }

    if is_tty && prev_live_lines > 0 {
        let stdout = io::stdout();
        let mut out = stdout.lock();
        clear_live_block(&mut out, prev_live_lines)?;
    }

    if let Some(err) = state.error.take() {
        return Err(Box::new(err));
    }

    let stdout = io::stdout();
    print_final_summary(
        &mut stdout.lock(),
        &state.aggregator,
        state.total_seen,
        use_color,
    )?;

    finish_export(cli.export.as_deref(), &state.aggregator, state.total_seen)?;

    if state.interrupted {
        std::process::exit(0);
    }

    Ok(())
}

/// Runs the log reader from stdin or `--file` in raw or live deduplicated mode.
pub fn run(cli: &Cli) -> Result<(), Box<dyn std::error::Error>> {
    // Validate export extension upfront before reading or following a stream.
    if let Some(ref export_path) = cli.export {
        ExportFormat::from_path(export_path)?;
    }

    let is_tty = io::stdout().is_terminal();
    let use_color = !cli.no_color && is_tty;
    colored::control::set_override(use_color);

    let filter = LogFilter::new(cli.level, cli.filter.clone(), cli.ignore_case);

    if cli.raw {
        run_raw(cli, &filter)
    } else {
        run_live_dedup(cli, filter, is_tty, use_color)
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::{BufReader, File, follow_file, read_all_lines};
    use crate::dedup::LogAggregator;

    fn temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("log_pulse_reader_{nanos}_{name}"))
    }

    #[test]
    fn reads_and_aggregates_from_temp_file() {
        let path = temp_path("sample.log");
        fs::write(
            &path,
            "2026-12-03T10:00:01Z INFO User 1 connected\n\
             2026-12-03T10:00:02Z INFO User 2 connected\n\
             2026-12-03T10:00:03Z ERROR Disk full\n",
        )
        .expect("write temp log");

        let mut agg = LogAggregator::new();
        let file = File::open(&path).expect("open temp log");
        read_all_lines(BufReader::new(file), |line| {
            agg.push(&line);
            Ok(true)
        })
        .expect("read temp log");

        assert_eq!(agg.total_lines(), 3);
        assert_eq!(agg.unique_count(), 2);
        assert_eq!(agg.entries()[0].count, 2);
        assert_eq!(agg.entries()[1].count, 1);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn follow_file_handles_append_and_truncation() {
        let path = temp_path("follow.log");
        fs::write(&path, "INFO first\n").expect("create temp log");

        let stop = Arc::new(AtomicBool::new(false));
        let stop_writer = Arc::clone(&stop);
        let path_writer = path.clone();

        let writer_handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            if let Ok(mut f) = OpenOptions::new().append(true).open(&path_writer) {
                let _ = writeln!(f, "INFO second");
            }
            thread::sleep(Duration::from_millis(120));
            // Simulate copytruncate rotation: file shrinks.
            let _ = fs::write(&path_writer, "WARN after_truncate\n");
            thread::sleep(Duration::from_millis(150));
            stop_writer.store(true, Ordering::Release);
        });

        let mut collected = Vec::new();
        follow_file(&path, &stop, |line| {
            collected.push(line);
            Ok(true)
        })
        .expect("follow_file should succeed");

        let _ = writer_handle.join();
        let _ = fs::remove_file(path);

        assert_eq!(
            collected,
            vec!["INFO first", "INFO second", "WARN after_truncate"]
        );
    }
}
