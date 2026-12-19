# Changelog

All notable changes to `rclean` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

[Unreleased]: https://github.com/okayfine996/rclean/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/okayfine996/rclean/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/okayfine996/rclean/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/okayfine996/rclean/releases/tag/v0.1.0
