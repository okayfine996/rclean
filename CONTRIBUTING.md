# Contributing to xclean

Thank you for your interest in contributing to **xclean**! Bug reports, feature ideas, documentation improvements, and pull requests are all welcome.

## Development Setup

1. Install Rust **1.89+** via [rustup](https://rustup.rs/).
2. Fork and clone the repository:
   ```bash
   git clone https://github.com/okayfine996/xclean.git
   cd xclean
   ```
3. Run the test suite to verify your environment:
   ```bash
   cargo test --all-targets
   ```

## Architecture Overview

```text
src/
├── main.rs      # Thin entrypoint installing Ctrl+C signal handler
├── lib.rs       # Command router, auto-TUI vs CLI dispatch, orchestration
├── cli.rs       # Clap definitions, subcommands, size parser
├── config.rs    # TOML config loading, tilde expansion, CLI override merging
├── scanner.rs   # Parallel target discovery, safety checks, lock detection, breakdowns
├── cleaner.rs   # Parallel Permanent/Trash removal with pre-delete re-validation
├── cache.rs     # Global Cargo cache ($CARGO_HOME) inspection and cleanup
├── format.rs    # Compact paths, CLI tables, usage bars, JSON report schemas
└── tui.rs       # Minimalist full-screen TUI built with ratatui + crossterm
tests/
└── cli_integration.rs  # Isolated end-to-end CLI tests
```

## Quality Checks

Before opening a pull request, please run:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
cargo test --all-targets
```

If you modify `install.sh`, also check syntax with:

```bash
sh -n install.sh
```

## Safety & Design Guidelines

- **Never follow or delete symlinks** during traversal or removal (`walkdir::WalkDir::follow_links(false)` and `fs::symlink_metadata`).
- **Avoid `unsafe`** code.
- **Keep tests isolated**: always pass `--no-config` or `--config <tmp>` and `--cargo-home <tmp>` in integration tests, and never invoke `trash::delete` in automated tests.
- **Support Windows, macOS, and Linux**: use `Path`/`PathBuf` APIs rather than assuming `/` separators.

## Commit Conventions

Please use concise [Conventional Commits](https://www.conventionalcommits.org/), for example:
- `feat: add --older-than support to cache command`
- `fix: handle custom target-dir with trailing slash`
- `docs: clarify Windows config path`
- `chore: update dependencies`

## Pull Request Checklist

- [ ] Changes are focused and minimal.
- [ ] Unit and/or integration tests cover new behavior or bug fixes.
- [ ] Formatting, clippy, docs, and tests pass locally.
- [ ] Documentation (`README.md`, `README.zh-CN.md`, `CHANGELOG.md`) is updated if user-facing behavior changed.

## License

By contributing, you agree that your contributions will be dual-licensed under **MIT OR Apache-2.0**.
