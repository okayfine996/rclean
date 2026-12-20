# rclean

**English** | [简体中文](README.zh-CN.md)

[![CI](https://github.com/okayfine996/rclean/actions/workflows/ci.yml/badge.svg)](https://github.com/okayfine996/rclean/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/okayfine996/rclean)](https://github.com/okayfine996/rclean/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/MSRV-1.89%2B-orange.svg)](Cargo.toml)

A fast, safe, interactive CLI & TUI cleaner for Rust Cargo `target` directories and global Cargo caches.

```text
◆ rclean  Targets 3 (9.58 GB) │ Cache 2.84 GB  ·  2 sel (8.73 GB)  [Trash]
────────────────────────────────────────────────────────────────────────────
          SIZE       AGE  PROJECT
› [✓]  5.20 GB   13m ago  blaze [ws]  ~/workspace/blaze
  [✓]  3.53 GB  just now  tabula [custom]  ~/workspace/Tabula/target
  [ ]   865 MB  just now  rclean  .
────────────────────────────────────────────────────────────────────────────
debug 6.10 GB · release 2.40 GB · inc 1.08 GB
Tab switch  Space select  a all  t mode  Enter clean  ? help  q quit
```

## Features

- **Minimalist Animated TUI + Smart CLI**: Opens instantly with live streaming scan, Mole-inspired animations (rotating radar dot, sweeping shimmer bar, rolling ease-out byte counters, selection flash, live cleaning item stream, sparkle completion summary), and unified `Targets` + `Cargo Cache` tabs (`Tab` to switch). Automatically falls back to table/script CLI mode when piped or passed `-y`, `--dry-run`, `--json`, `--quiet`, or `--no-tui`.
- **Smart Home Scanning**: Running `rclean` with no arguments scans `~` plus the current directory `.` automatically while skipping OS system and media folders under home (`Library`, `Applications`, `Movies`, `Music`, `Pictures`, `Downloads`, `AppData`, etc.).
- **Safety First**:
  - Strictly validates `Cargo.toml` and directory metadata — **never follows or deletes symlinks**, and ignores Maven/Java `target` folders.
  - Detects active `.cargo-lock` locks and **skips projects currently being built** by default (`--include-locked` overrides).
  - Optional `--trash` mode moves artifacts to the OS Trash / Recycle Bin instead of permanent deletion.
  - Re-validates every path immediately before removal.
- **Accurate & Flexible**:
  - Detects Cargo `[workspace]` roots and custom `build.target-dir` from `.cargo/config.toml`.
  - Deduplicates Unix hard links and avoids double-counting nested `target` folders.
  - Breaks down `debug`, `release`, `doc`, `incremental`, and `other` sizes and supports `--profile` cleanup.
  - Supports `--min-size`, `--older-than`, `--keep-recent`, wildcard `--exclude`, and persistent `protected` paths.
- **Global Cargo Cache**: Built-in `rclean cache` subcommand to inspect and clean `registry/cache`, `registry/src`, `git/checkouts`, and `git/db`.
- **Script & CI Friendly**: Structured `--json` output, 5 shell completions, `Ctrl+C` graceful cancellation (exit code `130`), and `NO_COLOR` support.

## Installation

### Homebrew (macOS / Linux)

```sh
brew install okayfine996/tap/rclean
```

Or tap first:

```sh
brew tap okayfine996/tap
brew install rclean
```

Upgrade or uninstall:

```sh
brew upgrade rclean
brew uninstall rclean
brew untap okayfine996/tap   # optional: remove the tap
```

### Prebuilt Binary (macOS / Linux)

```sh
curl -fsSL https://raw.githubusercontent.com/okayfine996/rclean/main/install.sh | sh
```

### Cargo

```sh
cargo install --git https://github.com/okayfine996/rclean
```

### From GitHub Releases

Download the prebuilt archive (with `SHA256SUMS.txt`) for macOS (Apple Silicon / Intel), Linux (`x86_64`), or Windows (`x86_64`) from [Releases](https://github.com/okayfine996/rclean/releases).

### From Source

```sh
git clone https://github.com/okayfine996/rclean.git
cd rclean
./install.sh --from-source
```

## Quickstart

```sh
# Launch full-screen TUI (scans ~ and current directory . by default)
rclean

# Scan only the current directory
rclean .

# Preview targets without deleting anything
rclean --dry-run ~/workspace

# Move targets >500MB and older than 7 days to Trash, keeping the 2 most recent projects
rclean --trash --min-size 500MB --older-than 7 --keep-recent 2 -y ~/workspace

# Clean only debug or incremental artifacts while keeping release builds
rclean --profile debug -y ~/workspace
rclean --profile incremental -y ~/workspace

# Inspect or clean global Cargo cache ($CARGO_HOME / ~/.cargo)
rclean cache --dry-run
rclean cache --only registry-cache,git-checkouts -y

# Machine-readable JSON output
rclean --dry-run --json ~/workspace
```

## TUI Shortcuts

| Key | Action |
| --- | --- |
| `Tab` / `1` / `2` | Switch between `Targets` and `Cargo Cache` tabs |
| `↑` / `↓` or `j` / `k` | Move cursor (`PageUp` / `PageDown` jumps 10) |
| `Space` | Toggle current item (locked projects cannot be selected) |
| `a` | Smart toggle-all visible selectable items |
| `n` | Clear selection |
| `o` | Select visible targets older than 7 days |
| `/` | Live search filter (`Targets` tab; `Enter` apply, `Esc` clear) |
| `s` | Cycle sort (`size` → `age` → `name` → `files`) |
| `t` | Switch Trash / Permanent delete mode |
| `r` | Rescan targets and global Cargo cache with live animation |
| `Enter` | Open confirmation modal and start parallel cleanup |
| `?` | Show full shortcut help and `doc` / `other` breakdown |
| `q` / `Esc` / `Ctrl+C` | Quit (press `Esc` during cleanup to cancel remaining work) |

## Configuration

```sh
rclean config init   # Write a starter config.toml
rclean config path   # Print the default config path
rclean config show   # Show effective configuration
```

Example `config.toml`:

```toml
default_paths = ["~/workspace", "~/projects"]
trash = true
min_size = "100MB"
older_than_days = 7
keep_recent = 2
sort = "size"
excludes = ["vendor", "archive*"]
protected = ["~/workspace/production-core"]
include_hidden = false
```

Override with `--config <PATH>` or `RCLEAN_CONFIG`, or bypass with `--no-config`.

## Shell Completions

```sh
# Zsh
rclean completions zsh > "${ZDOTDIR:-$HOME}/.zfunc/_rclean"

# Bash
rclean completions bash > ~/.local/share/bash-completion/completions/rclean

# Fish
rclean completions fish > ~/.config/fish/completions/rclean.fish
```

## CLI Flags

| Flag | Description |
| --- | --- |
| `[PATHS]...` | Root directories or direct `target` paths (defaults to `~` and `.` when unset and unconfigured) |
| `-i, --interactive` | Force full-screen TUI mode (requires a TTY) |
| `--no-tui` | Force classic CLI mode |
| `-y, --yes` | Skip confirmation prompt and delete immediately |
| `-n, --dry-run` | Preview matching directories without deleting |
| `--trash` | Move artifacts to OS Trash / Recycle Bin |
| `-p, --profile <PROFILE>` | Clean `all` / `debug` / `release` / `doc` / `incremental` |
| `-d, --max-depth <N>` | Maximum traversal depth |
| `-m, --min-size <SIZE>` | Minimum reclaimable size (1024-based: `B`/`K`/`M`/`G`/`T`) |
| `-o, --older-than <DAYS>` | Only targets unmodified for at least `N` days |
| `-k, --keep-recent <N>` | Keep the `N` most recently modified projects |
| `-e, --exclude <PATTERN>` | Exclude directory names or `*` wildcard patterns |
| `--include-hidden` | Traverse hidden dirs (still skips `.git`/`.hg`/`.svn`/`node_modules`) |
| `--include-locked` | Allow cleaning targets locked by Cargo `.cargo-lock` |
| `--sort <FIELD>` | Sort order: `size` / `age` / `name` / `files` |
| `-j, --jobs <N>` | Parallel worker threads (`>= 1`) |
| `-q, --quiet` | Suppress table output; print errors and concise result |
| `-v, --verbose` | Print loaded config path and scan warnings |
| `--json` | Emit JSON report (requires `--yes` or `--dry-run`) |
| `--no-color` | Disable ANSI colors |

## Exit Codes

- `0` — Success (including no matches, `--dry-run`, or aborted prompt)
- `1` — One or more targets failed to delete
- `2` — Invalid arguments, config, or missing path
- `130` — Interrupted by `Ctrl+C` or cancel signal

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), and [SECURITY.md](SECURITY.md).

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
