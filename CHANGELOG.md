# Changelog

All notable changes to `xclean` (formerly `rclean`) will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed
- Protect ccache configuration by skipping affected compiler cache roots during discovery and rechecking before deletion.

## [0.4.0] - 2026-12-25

### Added
- Dedicated developer software cleanup (`xclean apps` subcommand and 3rd TUI tab `Apps`) covering 36 developer tools across 6 categories (`ide`, `apple`, `ai`, `browser`, `container`, `tools`) via a declarative `AppSpec` registry (`src/apps.rs`), with running-app detection and per-directory size breakdowns.
- Unified 3-tier deletion impact model (`safe`, `re-dl`, `review!`) with explicit `impact_note` and `preserved_note` metadata across `Projects`, `Caches`, and `Apps`, plus `--include-redownload` / `--include-review` (alias `--include-caution`) flags.
- New `i` Inspect modal in the TUI (with automatic line wrapping for narrow terminals), 2-line live impact footer, inline `[safe]` / `[re-dl]` badges in `Caches`, skipped-count summaries in `Projects`, impact preview in the Confirm modal, and `-v` / `--verbose` per-path breakdown in `xclean cache` and `xclean apps`.
- Added `zig-cache` (`ZIG_GLOBAL_CACHE_DIR`) as the 21st global cache bucket.

### Changed
- Parallelized `xclean apps` and `xclean cache` cleanup with `--jobs` support and added live per-item streaming progress in the TUI `Caches` and `Apps` cleaning modals.
- Added read-only file handling (`remove_directory_force_readonly`) for `pre-commit` caches and as a permanent-delete fallback, and hardened base-directory safety guards (`/` and `~` plus `cache_dir`, `config_dir`, and `data_local_dir`).
- Split monolithic `src/tui.rs` into focused modules (`src/tui/{mod.rs, state.rs, render.rs, modals.rs}`), consolidated shared path helpers in `src/cleaner.rs`, and deduplicated CLI handler helpers in `src/lib.rs`.
- Expanded test coverage with `handle_key` interaction tests, `ratatui::backend::TestBackend` 80×24 render smoke tests, partial-failure accounting tests, and `apps` CLI integration tests.

### Fixed
- Isolated search queries between the `Projects` and `Apps` TUI tabs, and updated `Esc` in normal mode to clear active filters before quitting.
- Tightened macOS Xcode process marker matching to `xcode.app/contents/macos/xcode` to avoid false `[running]` tags from Command Line Tools (`git`, `mcpbridge`).
- Displayed both `review!` and `re-dl` warnings simultaneously in the TUI Confirm modal when both are selected.
- Accurately accounted for `removed_paths` and `freed_bytes` on partial failures or mid-item cancellation in `xclean apps` and updated TUI state accordingly.

## [0.3.0] - 2026-12-24

### Added
- Artifact classification separating pure rebuildable outputs (`--kind build`) from downloaded dependencies (`--kind deps`, tagged `[deps]`), plus `default_kind` in `config.toml` and `c` key to cycle `all` / `build` / `deps` in the TUI.
- Recursive `__pycache__` collection inside Python projects (stopping at nested subprojects with their own markers) with grouped summary labels (e.g. `__pycache__ (x14)`).
- Expanded Node/Web build artifact detection (`.nx`, `.cache`, `.expo`, `coverage`, `.webpack`, `.rollup.cache`, `.docusaurus`, `storybook-static`) and Android NDK `.cxx` detection.
- 6 new global cache buckets (20 total): `cargo/target-dir` (`CARGO_TARGET_DIR`), `bun-cache` (`BUN_INSTALL_CACHE_DIR`), `swiftpm-cache`, `cocoapods-cache`, `pub-cache` (`PUB_CACHE`), and `homebrew-cache` (`HOMEBREW_CACHE`), plus `PNPM_HOME` / macOS XDG fallback for `pnpm-store`.
- Active Python virtual environment guard: detects `$VIRTUAL_ENV` and skips cleaning it unless `--include-locked` is passed.
- New `sys` ecosystem alias for system-level caches like Homebrew.

### Changed
- **Safety**: Removed `.swiftpm` from Swift cleanup so committed Xcode schemes are never deleted.
- **Safety**: Added indicator validation for Gradle `build/` and Flutter `build/` directories, and generalized CMake detection to any direct subdirectory containing `CMakeCache.txt` (or named `cmake-build-*`).
- **CI/Release**: Consolidated `aarch64-apple-darwin` and `x86_64-apple-darwin` builds onto a single `macos-latest` runner job, added `paths-ignore: ["assets/**"]`, `concurrency` cancellation, job timeouts, grouped Dependabot updates, and upgraded actions (`checkout@v7`, `upload-artifact@v7`, `download-artifact@v8`, `action-gh-release@v3`).

## [0.2.0] - 2026-12-23

### Added
- Multi-language project artifact discovery & cleanup (`src/ecosystem.rs`): **Rust**, **Node/Web**, **Python**, **Java/Kotlin** (Maven & Gradle), **Swift/Xcode** (SPM & CocoaPods), **C/C++** (CMake), **Zig**, **Flutter/Dart**, and **.NET**.
- Polyglot monorepo support (e.g. a directory containing both `Cargo.toml` and `package.json` yields separate `[rust]` and `[node]` entries).
- Automatic discovery of hidden artifact directories (`.venv`, `.next`, `.build`, `.gradle`, `.dart_tool`) even without `--include-hidden`.
- Strict safety verification for ambiguous artifact names (`venv` requires `pyvenv.cfg` or `python` binary, CMake `build/` requires `CMakeCache.txt`, `.NET` `bin/` requires `obj/` or `bin/Debug`/`bin/Release`, `target/` requires `Cargo.toml` or `pom.xml`).
- Global developer cache cleanup (`xclean cache`) expanded to 14 buckets across Cargo, npm/pnpm/yarn, pip/uv, Gradle/Maven, Go (`go-build-cache` / `go-mod-cache` with read-only removal), and Xcode `DerivedData`.
- Language filter flag (`-l` / `--lang`), config option `default_langs`, colored `LANG` column in CLI tables, colored ecosystem badges in TUI, and `l` shortcut to cycle language filters in the TUI.

### Changed
- Renamed package, binary, config directory, env var, and Homebrew formula from `rclean` / `RCLEAN_CONFIG` to `xclean` / `XCLEAN_CONFIG`.
- TUI tabs renamed to `Projects` and `Caches`; empty cache buckets are hidden from the `Caches` tab.
- Maven `pom.xml` + `target` is now recognized as a valid Java target (use `--lang rust` to scan Rust only).

## [0.1.2] - 2026-12-19

### Added
- Homebrew tap support (`brew install okayfine996/tap/rclean`) with shell completions and automated formula generation in `release.yml`.

## [0.1.1] - 2026-12-19

### Added
- Mole-inspired TUI animations (`src/anim.rs`): Braille spinner, rotating header radar dot, sweeping hairline scan shimmer, cubic ease-out rolling byte counters, tactile toggle flash, live cleaning item stream, and sparkle completion modal.
- Unified `Targets` + `Cargo Cache` two-tab TUI (`Tab` / `1` / `2`) with instant startup, streaming scan results (`scanner::scan_targets_streaming`), and live rescan (`r`).

### Changed
- Default scan paths now include both the user home directory (`~`) and the current working directory (`.`), deduplicated when `cwd` is already `~`.

## [0.1.0] - 2026-12-19

### Added
- Minimalist full-screen interactive TUI (`ratatui` + `crossterm`) with smart toggle-all (`a`), live `/` search filter, sort cycling (`s`), Trash/Permanent toggle (`t`), on-demand help & profile breakdown modal (`?`), confirmation modal, and live progress gauge.
- Automatic mode switching: launches TUI when attached to a TTY, or classic CLI mode when piped or passed `-y`, `--dry-run`, `--json`, `--quiet`, or `--no-tui`.
- Smart default scan root: scans user home directory (`~`) by default while skipping OS system and media folders (`Library`, `Applications`, `Movies`, `Music`, `Pictures`, `Downloads`, `AppData`, etc.).
- Compact path formatting (`~/...` inside home, relative paths inside cwd) and upgraded CLI table with Unicode usage bars.
- Safe OS Trash support (`--trash`) via `trash` crate.
- Profile-scoped cleanup (`--profile all|debug|release|doc|incremental`).
- Active Cargo build protection using `.cargo-lock` non-blocking lock detection (`--include-locked` to override).
- Custom `build.target-dir` discovery from `.cargo/config.toml` / `.cargo/config`.
- Retention policy (`--keep-recent N`), size filter (`--min-size`), and age filter (`--older-than`).
- Persistent TOML configuration (`rclean config init|show|path`, `RCLEAN_CONFIG`, `--config`, `--no-config`) with protected path lists.
- Global Cargo cache management subcommand (`rclean cache`).
- Shell completion generator (`rclean completions bash|zsh|fish|powershell|elvish`).
- Graceful `Ctrl+C` cancellation across scan, clean, cache, and TUI flows (exit code `130`).
- Dual licensing (`MIT OR Apache-2.0`), bilingual docs (`README.md` / `README.zh-CN.md`), community templates, CI, automated multi-platform releases with `SHA256SUMS.txt`, and cross-platform `install.sh`.

[Unreleased]: https://github.com/okayfine996/xclean/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/okayfine996/xclean/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/okayfine996/xclean/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/okayfine996/xclean/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/okayfine996/rclean/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/okayfine996/rclean/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/okayfine996/rclean/releases/tag/v0.1.0
