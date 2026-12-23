# xclean

**English** | [简体中文](README.zh-CN.md)

[![CI](https://github.com/okayfine996/xclean/actions/workflows/ci.yml/badge.svg)](https://github.com/okayfine996/xclean/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/okayfine996/xclean)](https://github.com/okayfine996/xclean/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/MSRV-1.89%2B-orange.svg)](Cargo.toml)

A fast, safe, interactive CLI & TUI cleaner for multi-language developer build artifacts and global package caches. *(Formerly `rclean`.)*

![xclean demo](assets/demo.gif)

## Supported Ecosystems

| Ecosystem | Project Markers | Detected Artifacts | Global Caches (`xclean cache`) |
| --- | --- | --- | --- |
| **Rust** | `Cargo.toml` | `target` (incl. custom `build.target-dir`) | `cargo/registry-cache`, `cargo/registry-src`, `cargo/git-checkouts`, `cargo/git-db` |
| **Node / Web** | `package.json` | `node_modules`, `.next`, `.nuxt`, `.turbo`, `.svelte-kit`, `.parcel-cache`, `.astro`, `.vite`, `.angular` | `npm-cache`, `pnpm-store`, `yarn-cache` |
| **Python** | `pyproject.toml`, `setup.py`, `setup.cfg`, `requirements.txt`, `Pipfile`, `poetry.lock`, `uv.lock` | `.venv`, `venv` *(requires `pyvenv.cfg` or `python` binary)*, `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.tox` | `pip-cache`, `uv-cache` |
| **Java / Kotlin** | `pom.xml`, `build.gradle`, `build.gradle.kts`, `settings.gradle*` | `target` (Maven), `build`, `.gradle` (Gradle) | `gradle-cache`, `maven-repo` |
| **Swift / Xcode** | `Package.swift`, `Podfile`, `*.xcodeproj`, `*.xcworkspace` | `.build`, `.swiftpm`, `Pods` | `xcode-derived-data` |
| **C / C++** | `CMakeLists.txt` | `build` *(requires `CMakeCache.txt`)*, `cmake-build-*` | — |
| **Zig** | `build.zig` | `zig-out`, `.zig-cache`, `zig-cache` | — |
| **Flutter / Dart** | `pubspec.yaml` | `build`, `.dart_tool` | — |
| **.NET** | `*.csproj`, `*.fsproj`, `*.vbproj` | `obj`, `bin` *(when `obj/` or `bin/Debug` or `bin/Release` exists)* | — |
| **Go** | — | — | `go-build-cache`, `go-mod-cache` *(handles read-only files)* |

## Features

- **Minimalist Animated TUI + Smart CLI**: Opens instantly with live streaming scan, Mole-inspired animations (rotating radar dot, sweeping shimmer bar, rolling ease-out byte counters, selection flash, live cleaning item stream, sparkle completion summary), and unified `Projects` + `Caches` tabs (`Tab` to switch, `l` to cycle language filter). Automatically falls back to table/script CLI mode when piped or passed `-y`, `--dry-run`, `--json`, `--quiet`, or `--no-tui`.
- **Smart Home Scanning**: Running `xclean` with no arguments scans `~` plus the current directory `.` automatically across all supported ecosystems while skipping OS system and media folders under home (`Library`, `Applications`, `Movies`, `Music`, `Pictures`, `Downloads`, `AppData`, etc.).
- **Polyglot Monorepo Friendly**: A directory containing both `Cargo.toml` and `package.json` produces separate, independently selectable entries (`[rust]` and `[node]`). Hidden artifact dirs (`.venv`, `.next`, `.build`, `.gradle`, `.dart_tool`) are discovered even without `--include-hidden`.
- **Safety First**:
  - Strictly validates project markers and real directory metadata — **never follows or deletes symlinks**.
  - Refuses to clean ambiguous folders (`venv` without `pyvenv.cfg`, CMake `build/` without `CMakeCache.txt`, unmarked `target/`).
  - Detects active Rust `.cargo-lock` locks and **skips Cargo projects currently being built** by default (`--include-locked` overrides).
  - Optional `--trash` mode moves artifacts to the OS Trash / Recycle Bin instead of permanent deletion.
  - Re-validates every artifact path immediately before removal.
- **Accurate & Flexible**:
  - Detects Cargo `[workspace]` roots and custom `build.target-dir` from `.cargo/config.toml`.
  - Deduplicates Unix hard links and prunes inside heavy artifact trees.
  - Breaks down Rust `debug`, `release`, `doc`, `incremental`, and `other` sizes and supports `--profile` cleanup.
  - Supports `--lang`, `--min-size`, `--older-than`, `--keep-recent`, wildcard `--exclude`, and persistent `protected` paths.
- **Script & CI Friendly**: Structured `--json` output, 5 shell completions, `Ctrl+C` graceful cancellation (exit code `130`), and `NO_COLOR` support.

## Installation

### Homebrew (macOS / Linux)

```sh
brew install okayfine996/tap/xclean
```

### Prebuilt Binary (macOS / Linux)

```sh
curl -fsSL https://raw.githubusercontent.com/okayfine996/xclean/main/install.sh | sh
```

### Cargo

```sh
cargo install --git https://github.com/okayfine996/xclean
```

### From Source

```sh
git clone https://github.com/okayfine996/xclean.git
cd xclean
./install.sh --from-source
```

## Quickstart

```sh
# Launch full-screen TUI (scans ~ and current directory . across all ecosystems)
xclean

# Scan only the current directory
xclean .

# Filter to specific languages
xclean --lang rust,node --dry-run ~/workspace
xclean -l python,cpp ~/workspace

# Move artifacts >500MB and older than 7 days to Trash, keeping the 2 most recent projects
xclean --trash --min-size 500MB --older-than 7 --keep-recent 2 -y ~/workspace

# Clean only Rust debug or incremental artifacts while keeping release builds
xclean --lang rust --profile debug -y ~/workspace

# Inspect or clean global developer caches across all ecosystems
xclean cache --dry-run
xclean cache --lang node,python --dry-run
xclean cache --only cargo-registry-cache,npm-cache,uv-cache -y

# Machine-readable JSON output
xclean --dry-run --json ~/workspace
```

## TUI Shortcuts

| Key | Action |
| --- | --- |
| `Tab` / `1` / `2` | Switch between `Projects` and `Caches` tabs |
| `↑` / `↓` or `j` / `k` | Move cursor (`PageUp` / `PageDown` jumps 10) |
| `l` | Cycle language filter across discovered ecosystems (`Projects` tab) |
| `Space` | Toggle current item (locked Rust projects cannot be selected) |
| `a` | Smart toggle-all visible selectable items |
| `n` | Clear selection |
| `o` | Select visible projects older than 7 days |
| `/` | Live search filter (`Projects` tab; matches name, path, or language) |
| `s` | Cycle sort (`size` → `age` → `name` → `files`) |
| `t` | Switch Trash / Permanent delete mode |
| `r` | Rescan projects and global caches with live animation |
| `Enter` | Open confirmation modal and start parallel cleanup |
| `?` | Show full shortcut help and detail breakdown |
| `q` / `Esc` / `Ctrl+C` | Quit (press `Esc` during cleanup to cancel remaining work) |

## Configuration

```sh
xclean config init   # Write a starter config.toml
xclean config path   # Print the default config path
xclean config show   # Show effective configuration
```

Example `config.toml`:

```toml
default_paths = ["~/workspace", "~/projects"]
default_langs = ["rust", "node", "python"]   # empty = all supported ecosystems
trash = true
min_size = "100MB"
older_than_days = 7
keep_recent = 2
sort = "size"
excludes = ["vendor", "archive*"]
protected = ["~/workspace/production-core"]
include_hidden = false
```

Override with `--config <PATH>` or `XCLEAN_CONFIG`, or bypass with `--no-config`.

## Shell Completions

```sh
# Zsh
xclean completions zsh > "${ZDOTDIR:-$HOME}/.zfunc/_xclean"

# Bash
xclean completions bash > ~/.local/share/bash-completion/completions/xclean

# Fish
xclean completions fish > ~/.config/fish/completions/xclean.fish
```

## CLI Flags

| Flag | Description |
| --- | --- |
| `[PATHS]...` | Root directories or direct artifact paths (defaults to `~` and `.` when unset and unconfigured) |
| `-l, --lang <ECOSYSTEM>` | Limit scan/cache to specific ecosystems (comma-separated or repeatable: `rust`, `node`, `python`, `java`, `swift`, `cpp`, `zig`, `flutter`, `dotnet`, `go`) |
| `-i, --interactive` | Force full-screen TUI mode (requires a TTY) |
| `--no-tui` | Force classic CLI mode |
| `-y, --yes` | Skip confirmation prompt and delete immediately |
| `-n, --dry-run` | Preview matching directories without deleting |
| `--trash` | Move artifacts to OS Trash / Recycle Bin |
| `-p, --profile <PROFILE>` | Clean Rust `all` / `debug` / `release` / `doc` / `incremental` |
| `-d, --max-depth <N>` | Maximum traversal depth |
| `-m, --min-size <SIZE>` | Minimum reclaimable size (1024-based: `B`/`K`/`M`/`G`/`T`) |
| `-o, --older-than <DAYS>` | Only projects unmodified for at least `N` days |
| `-k, --keep-recent <N>` | Keep the `N` most recently modified projects |
| `-e, --exclude <PATTERN>` | Exclude directory names or `*` wildcard patterns |
| `--include-hidden` | Traverse hidden dirs (still skips `.git`/`.hg`/`.svn`) |
| `--include-locked` | Allow cleaning Rust targets locked by `.cargo-lock` |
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
