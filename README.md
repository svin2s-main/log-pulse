# log-pulse

**Cut through noisy log streams in seconds.**

When a service starts failing, logs often flood your terminal with thousands of nearly identical lines differing only by timestamps, request UUIDs, IP addresses, or user IDs. `log-pulse` normalizes dynamic values on the fly, groups repeated messages into deduplicated templates with live `[xN]` counters, and lets you filter and export clean summaries — with zero configuration.

## Features

- **Smart Normalization:** Automatically replaces ISO timestamps (`<TS>`), UUIDs (`<UUID>`), IPv4 addresses (`<IP>`), and numeric IDs (`<NUM>`) using precompiled regular expressions.
- **Live Deduplication:** Streams logs and periodically refreshes a compact terminal summary (`[xN]` count, colored log level, normalized template, and latest sample line), falling back cleanly on pipes and non-TTY outputs.
- **Level Detection & Filtering:** Detects `ERROR`/`ERR`/`FATAL`, `WARN`/`WARNING`, `INFO`, and `DEBUG`/`TRACE` markers without false positives inside words, and filters by `--level` and `--filter` (with optional `--ignore-case`).
- **Flexible Input (`stdin` & `--file --follow`):** Pipe from any command or read directly from a log file, including `-f`/`--follow` tailing that handles file truncation and rotation.
- **One-Flag Export (`.json` & `.md`):** Save the final aggregated report (counts, levels, templates, first/last samples, and totals) to JSON or Markdown.
- **Zero Config:** Single self-contained binary with sensible defaults.

## Quick Start / Usage

### 1. Pipe from `stdin` (including the built-in demo)

```bash
cargo run --example demo_logs | cargo run --release
```

Example output:

```text
[x10] INFO  <TS> INFO Request <UUID> completed in <NUM> ms for user <NUM>
  sample: 2026-12-03T19:15:32Z INFO Request 550e8400-e29b-41d4-a716-446655440022 completed in 34 ms for user 1154
[x5] WARN  <TS> WARN High memory usage: <NUM>% on worker-<NUM>
  sample: 2026-12-03T19:15:33Z WARN High memory usage: 83% on worker-23
[x5] DEBUG <TS> DEBUG Cache hit for session <IP>:<NUM>
  sample: 2026-12-03T19:15:34Z DEBUG Cache hit for session 192.168.1.19:8080
[x5] ERROR <TS> ERROR [req=<UUID>] Database connection timeout for user <NUM> from <IP>
  sample: 2026-12-03T19:15:35Z ERROR [req=550e8400-e29b-41d4-a716-446655440025] Database connection timeout for user 1175 from 10.0.1.20
Processed lines: 25 (matched: 25) | Unique templates: 4
```

### 2. Filter errors and warnings by substring

```bash
kubectl logs -f my-pod | log-pulse --level warn --filter timeout --ignore-case
```

### 3. Follow a growing log file and export a report on `Ctrl+C`

```bash
log-pulse --file /var/log/app.log --follow --export summary.md
```

### 4. Export a JSON summary from an existing log file

```bash
log-pulse --file app.log --export summary.json
```

## CLI Options

| Flag | Description | Default |
| :--- | :--- | :--- |
| `--file <PATH>` | Read log lines from a file instead of `stdin` | `stdin` |
| `-f, --follow` | Keep waiting for new lines appended to `--file` until `Ctrl+C` (requires `--file`) | `false` |
| `--export <PATH>` | Export final summary to a `.json` or `.md` file on completion | — |
| `--raw` | Output matching lines as-is without aggregation | `false` |
| `--stats` | Print total processed line count on EOF or `Ctrl+C` (in `--raw` mode) | `false` |
| `--level <LEVEL>` | Show only entries at or above this level (`debug`, `info`, `warn`, `error`) | all levels |
| `--filter <SUBSTRING>` | Show only lines containing this substring | — |
| `-i, --ignore-case` | Perform case-insensitive substring matching for `--filter` | `false` |
| `--interval-ms <MS>` | Live terminal refresh interval in milliseconds | `300` |
| `--no-color` | Disable colored output | `false` |
| `-h, --help` | Print help | — |
| `-V, --version` | Print version | — |

## Installation

Build and install locally from source:

```bash
cargo install --path .
```

Or build the optimized release binary directly:

```bash
cargo build --release
# Binary will be at target/release/log-pulse (or target/release/log-pulse.exe on Windows)
```
