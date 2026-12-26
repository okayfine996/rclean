# xclean

**English** | [简体中文](README.zh-CN.md)

[![CI](https://github.com/okayfine996/xclean/actions/workflows/ci.yml/badge.svg)](https://github.com/okayfine996/xclean/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/okayfine996/xclean)](https://github.com/okayfine996/xclean/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/MSRV-1.89%2B-orange.svg)](Cargo.toml)

A fast, safe, interactive CLI & TUI cleaner for multi-language developer build artifacts and global package caches. *(Formerly `rclean`.)*

![xclean demo](assets/demo.gif)

## Supported Ecosystems

| Ecosystem | Project Markers | Build Outputs (`--kind build`) | Dependencies (`--kind deps`) | Global Caches (`xclean cache`) |
| --- | --- | --- | --- | --- |
| **Rust** | `Cargo.toml` | `target` (incl. custom `build.target-dir`) | — | `cargo/registry-cache`, `cargo/registry-src`, `cargo/git-checkouts`, `cargo/git-db`, `cargo/target-dir` |
| **Node / Web** | `package.json` | `.next`, `.nuxt`, `.turbo`, `.svelte-kit`, `.parcel-cache`, `.astro`, `.vite`, `.angular`, `.nx`, `.cache`, `.expo`, `coverage`, `.webpack`, `.rollup.cache`, `.docusaurus`, `storybook-static` | `node_modules` | `npm-cache`, `pnpm-store`, `yarn-cache`, `bun-cache` |
| **Python** | `pyproject.toml`, `setup.py`, `setup.cfg`, `requirements.txt`, `Pipfile`, `poetry.lock`, `uv.lock` | `__pycache__` *(recursive within project)*, `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.tox` | `.venv`, `venv` *(requires `pyvenv.cfg` or `python` binary)* | `pip-cache`, `uv-cache` |
| **Java / Kotlin / Android** | `pom.xml`, `build.gradle`, `build.gradle.kts`, `settings.gradle*` | `target` (Maven), `.gradle`, `.cxx` (NDK), `build` *(requires Gradle/Android indicators)* | — | `gradle-cache`, `maven-repo` |
| **Swift / Xcode** | `Package.swift`, `Podfile`, `*.xcodeproj`, `*.xcworkspace` | `.build` *(`.swiftpm` intentionally skipped to preserve Xcode schemes)* | `Pods` | `xcode-derived-data`, `swiftpm-cache`, `cocoapods-cache` |
| **C / C++** | `CMakeLists.txt` | Any direct subdir with `CMakeCache.txt`, or `cmake-build-*` | — | — |
| **Zig** | `build.zig` | `zig-out`, `.zig-cache`, `zig-cache` | — | `zig-cache` |
| **Flutter / Dart** | `pubspec.yaml` | `.dart_tool`, `build` *(requires `.dart_tool` or Flutter outputs)* | — | `pub-cache` |
| **.NET** | `*.csproj`, `*.fsproj`, `*.vbproj` | `obj`, `bin` *(when `obj/` or `bin/Debug` or `bin/Release` exists)* | — | — |
| **Go** | — | — | — | `go-build-cache`, `go-mod-cache` *(handles read-only files)* |
| **System** | — | — | — | `homebrew-cache` |

## Features

- **Minimalist Animated TUI + Smart CLI**: Opens instantly with live streaming scan, Mole-inspired animations (rotating radar dot, sweeping shimmer bar, rolling ease-out byte counters, selection flash, live cleaning item stream, sparkle completion summary), and unified `Projects` + `Caches` + `Apps` tabs (`Tab` / `1` / `2` / `3` to switch, `l` to cycle language filter, `c` to cycle `all`/`build`/`deps` or software category). Automatically falls back to table/script CLI mode when piped or passed `-y`, `--dry-run`, `--json`, `--quiet`, or `--no-tui`.
- **Dedicated Developer Software Cleanup (`xclean apps`)**: Scans 36 developer applications across 6 categories (IDEs, Apple/Xcode, AI tools, browsers/testing, containers/compilers, and desktop tools) with an explicit 3-tier impact model (`safe` / `re-dl` / `review!`), exact per-directory paths, preserved-data notes, and running-app detection. Never deletes user settings, extensions, chat history, Docker/Colima VM disks, Android AVDs, or Ollama models.
- **Build vs. Dependencies Separation**: Node and Python projects split pure rebuildable build caches (`--kind build`) from downloaded dependencies (`--kind deps`, tagged `[deps]`) so you can safely clear `.next` / `__pycache__` without deleting `node_modules` or `.venv`.
- **Smart Home Scanning**: Running `xclean` with no arguments scans `~` plus the current directory `.` automatically across all supported ecosystems while skipping OS system and media folders under home (`Library`, `Applications`, `Movies`, `Music`, `Pictures`, `Downloads`, `AppData`, etc.).
- **Polyglot Monorepo Friendly**: A directory containing both `Cargo.toml` and `package.json` produces separate, independently selectable entries (`[rust]` and `[node]`). Hidden artifact dirs (`.venv`, `.next`, `.build`, `.gradle`, `.cxx`, `.dart_tool`) are discovered even without `--include-hidden`.
- **Safety First**:
  - Strictly validates project markers and real directory metadata — **never follows or deletes symlinks**.
  - Never touches `.swiftpm` (which may contain committed Xcode schemes).
  - Refuses to clean ambiguous folders (`venv` without `pyvenv.cfg`, Gradle/Flutter `build/` without expected build indicators, CMake dirs without `CMakeCache.txt`, unmarked `target/`).
  - Detects active Rust `.cargo-lock` locks **and** active Python `$VIRTUAL_ENV` environments, skipping them by default (`--include-locked` overrides).
  - Optional `--trash` mode moves artifacts to the OS Trash / Recycle Bin instead of permanent deletion.
  - Re-validates every artifact path immediately before removal.
- **Global Cache Support (20 buckets)**: Respects `CARGO_HOME`, `CARGO_TARGET_DIR`, `PNPM_HOME`, `BUN_INSTALL_CACHE_DIR`, `UV_CACHE_DIR`, `GOCACHE`, `GOMODCACHE`, `GOPATH`, `PUB_CACHE`, and `HOMEBREW_CACHE`.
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

# Only clean pure rebuildable build outputs (preserves node_modules, .venv, Pods)
xclean --kind build --dry-run ~/workspace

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

# Inspect or clean developer software caches (IDEs, AI tools, Xcode, browsers, containers, tools)
xclean apps --dry-run
xclean apps --dry-run -v                  # show exact paths, impact & preserved data
xclean apps --category ide,ai --dry-run
xclean apps --only vscode,cursor,playwright -y
xclean apps --include-redownload --dry-run # include re-downloadable binaries/runtimes
xclean apps --include-review --dry-run     # include Xcode Archives (review!)

# Machine-readable JSON output
xclean --dry-run --json ~/workspace
```

## Developer Software Cleanup (`xclean apps`)

`xclean apps` targets **unambiguous** caches, logs, crash dumps, auto-updater leftovers, and rebuildable binaries for 36 developer tools across macOS, Linux, and Windows. User configs, extensions, databases, chat history, VM disk images (`Docker.raw`, `ext4.vhdx`, Colima Lima disks), Android AVDs, Xcode `Products`, Claude `downloads`/`paste-cache`/`shell-snapshots`, and Ollama models are **never** touched.

Compiler cache directories containing ccache configuration (including a file selected by `CCACHE_CONFIGPATH`) are skipped entirely; independent cache directories remain eligible for cleanup. Use ccache's own cache-clear operation when its cache and configuration share a directory.

Every entry across `Projects`, `Caches`, and `Apps` displays an explicit **3-tier deletion impact**:
- **`safe`**: Auto-rebuilt locally on next launch/build — no data loss, no downloads needed.
- **`re-dl`**: No personal data lost, but requires network re-download or a re-install command (skipped unless `--include-redownload` / `--only`, or toggled manually with `Space` in TUI).
- **`review!`**: Cannot be auto-regenerated (e.g. Xcode `.xcarchive` / dSYMs) — skipped unless `--include-review` / `--only`, or toggled manually with `Space` in TUI.

| Category | Software Cleaners | Impact |
| --- | --- | --- |
| **ide** | VS Code, VS Code Insiders, Cursor, Windsurf, Trae, Zed, JetBrains IDEs, Android Studio | `safe` |
| **apple** | Xcode & CoreSimulator caches/logs (excl. `DerivedData` & `Products`) | `safe` |
| **apple** | Xcode DeviceSupport | `re-dl` |
| **apple** | Xcode Archives (`.xcarchive` & dSYMs) | `review!` |
| **ai** | Claude (`cache`/`debug`/`telemetry`), Codex (`cache`/`log`), Antigravity, Ollama cache/logs | `safe` |
| **ai** | Codex Runtimes, Hugging Face Hub cache (`HUGGINGFACE_HUB_CACHE` / `HF_HOME`) | `re-dl` |
| **browser** | Playwright, Puppeteer, Cypress, Selenium, Electron / electron-builder | `re-dl` |
| **container** | Docker Desktop cache/logs, OrbStack cache/logs, Colima cache, ccache / sccache, Dev CLI caches (`typescript`, `node-gyp`, `prisma`, `SwiftLint`) | `safe` |
| **container** | pre-commit Hooks (`PRE_COMMIT_HOME` / `~/.cache/pre-commit`) | `re-dl` |
| **tools** | Postman, Insomnia, Bruno, Warp, iTerm2, Slack, Discord, Figma | `safe` |

## TUI Shortcuts

| Key | Action |
| --- | --- |
| `Tab` / `Shift+Tab` / `1` / `2` / `3` | Switch between `Projects`, `Caches`, and `Apps` tabs |
| `↑` / `↓` or `j` / `k` | Move cursor (`PageUp` / `PageDown` jumps 10) |
| `i` | Inspect exact directories, per-path sizes, deletion impact & preserved data |
| `l` | Cycle language filter across discovered ecosystems (`Projects` tab) |
| `c` | Cycle kind filter (`all` → `build` → `deps`) on `Projects` or category filter on `Apps` |
| `Space` | Toggle current item (locked Rust projects / active `$VIRTUAL_ENV` cannot be selected) |
| `a` | Smart toggle-all visible selectable items (selects only `safe` items on `Apps`) |
| `n` | Clear selection |
| `o` | Select visible projects older than 7 days |
| `/` | Live search filter (`Projects` and `Apps` tabs) |
| `s` | Cycle sort (`size` → `age` → `name` → `files`) |
| `t` | Switch Trash / Permanent delete mode |
| `r` | Rescan projects, global caches, and software caches with live animation |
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
default_kind = "build"                       # "all" | "build" | "deps"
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
| `-l, --lang <ECOSYSTEM>` | Limit scan/cache to specific ecosystems (comma-separated or repeatable: `rust`, `node`, `python`, `java`, `swift`, `cpp`, `zig`, `flutter`, `dotnet`, `go`, `sys`) |
| `--kind <KIND>` | Filter project artifacts: `all` / `build` / `deps` |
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
| `--include-locked` | Allow cleaning locked Rust targets or active Python `$VIRTUAL_ENV` |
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
