//! `rclean` is a fast, safe, interactive Rust build artifact and Cargo cache cleaner.
//!
//! # Safety Guarantees
//! - Verifies every target is a real non-symlink directory associated with a `Cargo.toml`.
//! - Detects active `.cargo-lock` locks and skips projects currently being built by default.
//! - Re-validates each target immediately before deletion and supports moving items to the OS Trash.
//!
//! # Modules
//! - [`anim`] — Pure animation primitives (spinners, shimmer bars, ease-out counters, flash timers).
//! - [`cli`] — Command-line arguments, subcommands, and human-readable size parsing.
//! - [`config`] — Persistent TOML configuration loading, tilde expansion, and CLI merging.
//! - [`scanner`] — Parallel discovery, custom `build.target-dir` detection, lock checks, and profile breakdowns.
//! - [`cleaner`] — Parallel permanent or Trash deletion with pre-delete safety verification.
//! - [`cache`] — Inspection and cleanup for global `$CARGO_HOME` / `~/.cargo` caches.
//! - [`mod@format`] — Compact path display, tables with usage bars, and JSON report schemas.
//! - [`tui`] — Minimalist full-screen interactive terminal UI built with `ratatui`.

pub mod anim;
pub mod cache;
pub mod cleaner;
pub mod cli;
pub mod config;
pub mod format;
pub mod scanner;
pub mod tui;

use std::io::{self, BufRead, IsTerminal, Write};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::CommandFactory;
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};

use crate::cleaner::CleanMode;
use crate::cli::{CacheArgs, Cli, Command, ConfigAction, ConfigArgs};
use crate::format::{
    CacheJsonReport, JsonReport, Style, format_bytes, format_duration_ms, render_cache_table,
    render_target_table,
};
use crate::scanner::{ScanConfig, ScanResult};
use crate::tui::TuiOptions;

/// Terminal capabilities injected into [`run_with_io`] for testability.
#[derive(Debug, Clone, Copy)]
pub struct IoContext {
    pub stdin_is_tty: bool,
    pub stdout_is_tty: bool,
    pub stderr_is_tty: bool,
}

/// Runs the CLI using process standard streams and a shared cancellation flag.
pub fn run(cli: Cli, cancel: Arc<AtomicBool>) -> Result<i32, String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut stderr = io::stderr();

    let io_ctx = IoContext {
        stdin_is_tty: stdin.is_terminal(),
        stdout_is_tty: stdout.is_terminal(),
        stderr_is_tty: stderr.is_terminal(),
    };

    let mut stdin_lock = stdin.lock();
    let mut stdout_lock = stdout.lock();

    // Pass unlocked `Stderr` so `indicatif`'s background ticker and worker
    // threads can draw without deadlocking on `StderrLock`.
    run_with_io(
        cli,
        cancel,
        &mut stdin_lock,
        &mut stdout_lock,
        &mut stderr,
        io_ctx,
    )
}

/// Runs the CLI with injected readers/writers, cancellation flag, and TTY context.
pub fn run_with_io<R: BufRead, W: Write, E: Write>(
    cli: Cli,
    cancel: Arc<AtomicBool>,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
    io_ctx: IoContext,
) -> Result<i32, String> {
    match cli.command.clone() {
        Some(Command::Completions { shell }) => {
            let mut cmd = Cli::command();
            clap_complete::generate(shell, &mut cmd, "rclean", stdout);
            Ok(0)
        }
        Some(Command::Config(args)) => handle_config(args, &cli, stdout),
        Some(Command::Cache(args)) => handle_cache(args, cancel, stdin, stdout, stderr, io_ctx),
        None => handle_clean(cli, cancel, stdin, stdout, stderr, io_ctx),
    }
}

fn handle_config<W: Write>(args: ConfigArgs, cli: &Cli, stdout: &mut W) -> Result<i32, String> {
    let target_path = cli
        .config
        .clone()
        .or_else(config::default_config_path)
        .ok_or_else(|| "unable to determine default config file path".to_string())?;

    match args.action {
        ConfigAction::Path => {
            writeln!(stdout, "{}", target_path.display()).map_err(|e| e.to_string())?;
            Ok(0)
        }
        ConfigAction::Init { force } => {
            config::init_config(&target_path, force)?;
            writeln!(stdout, "Initialized config at {}", target_path.display())
                .map_err(|e| e.to_string())?;
            Ok(0)
        }
        ConfigAction::Show => {
            let (cfg, loaded_from) = config::load_config(cli.config.as_deref(), cli.no_config)?;
            match loaded_from {
                Some(path) => writeln!(stdout, "# Loaded from: {}", path.display())
                    .map_err(|e| e.to_string())?,
                None => writeln!(stdout, "# No config file loaded (showing defaults)")
                    .map_err(|e| e.to_string())?,
            }
            let rendered = toml::to_string_pretty(&cfg)
                .map_err(|e| format!("failed to serialize config: {e}"))?;
            write!(stdout, "{rendered}").map_err(|e| e.to_string())?;
            Ok(0)
        }
    }
}

fn handle_cache<R: BufRead, W: Write, E: Write>(
    args: CacheArgs,
    cancel: Arc<AtomicBool>,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
    io_ctx: IoContext,
) -> Result<i32, String> {
    if let Some(jobs) = args.jobs
        && jobs == 0
    {
        return Err("--jobs must be at least 1".to_string());
    }
    if args.json && !args.yes && !args.dry_run {
        return Err("--json requires --yes or --dry-run to avoid interactive prompts".to_string());
    }

    let no_color_env = std::env::var_os("NO_COLOR").is_some();
    let out_style = Style {
        enabled: io_ctx.stdout_is_tty && !args.no_color && !no_color_env && !args.json,
    };
    let err_style = Style {
        enabled: io_ctx.stderr_is_tty && !args.no_color && !no_color_env && !args.json,
    };

    let cargo_home = cache::resolve_cargo_home(args.cargo_home.as_deref())?;
    let pool = build_pool(args.jobs)?;
    let scan = run_in_pool(pool.as_ref(), || {
        cache::scan_cargo_cache(&cargo_home, &args.only)
    });
    let mode = if args.trash {
        CleanMode::Trash
    } else {
        CleanMode::Permanent
    };

    let existing_count = scan.buckets.iter().filter(|b| b.exists).count();

    if !args.quiet && !args.json {
        writeln!(
            stdout,
            "{}",
            out_style.bold(&format!("Cargo home: {}", scan.cargo_home.display()))
        )
        .map_err(|e| e.to_string())?;
        let table = render_cache_table(&scan.buckets, &out_style);
        write!(stdout, "{table}").map_err(|e| e.to_string())?;
        writeln!(
            stdout,
            "{}",
            out_style.bold(&format!(
                "Found {} cache bucket(s) ({} total) in {}",
                existing_count,
                format_bytes(scan.total_size_bytes),
                format_duration_ms(scan.elapsed_ms)
            ))
        )
        .map_err(|e| e.to_string())?;
    }

    if existing_count == 0 {
        if args.json {
            write_cache_json_report(stdout, "empty", mode, &scan, Vec::new(), 0, 0, 0, 0, 0)?;
        }
        return Ok(0);
    }

    if args.dry_run {
        if args.json {
            write_cache_json_report(stdout, "dry_run", mode, &scan, Vec::new(), 0, 0, 0, 0, 0)?;
        } else if !args.quiet {
            writeln!(
                stdout,
                "{}",
                out_style.yellow("Dry run enabled: nothing was deleted.")
            )
            .map_err(|e| e.to_string())?;
        }
        return Ok(0);
    }

    if !args.yes {
        let action = match mode {
            CleanMode::Permanent => "Clean",
            CleanMode::Trash => "Move to Trash",
        };
        write!(
            stdout,
            "{action} {existing_count} Cargo cache bucket(s) and free {}? [y/N] ",
            format_bytes(scan.total_size_bytes)
        )
        .map_err(|e| e.to_string())?;
        stdout.flush().map_err(|e| e.to_string())?;

        let mut answer = String::new();
        stdin.read_line(&mut answer).map_err(|e| e.to_string())?;
        let normalized = answer.trim().to_ascii_lowercase();
        if normalized != "y" && normalized != "yes" {
            writeln!(stdout, "Aborted. Nothing was deleted.").map_err(|e| e.to_string())?;
            return Ok(0);
        }
    }

    let summary = cache::clean_cargo_cache(&cargo_home, &scan.buckets, mode, &cancel);

    if !args.json {
        for item in summary
            .results
            .iter()
            .filter(|r| !r.removed && !r.cancelled)
        {
            writeln!(
                stderr,
                "{} failed to remove {}: {}",
                err_style.red("Error:"),
                item.path.display(),
                item.error.as_deref().unwrap_or("unknown error")
            )
            .map_err(|e| e.to_string())?;
        }
    }

    if args.json {
        let report_mode = if summary.cancelled_count > 0 {
            "cancelled"
        } else {
            "cleaned"
        };
        write_cache_json_report(
            stdout,
            report_mode,
            mode,
            &scan,
            summary.results,
            summary.cleaned_count,
            summary.failed_count,
            summary.cancelled_count,
            summary.freed_bytes,
            summary.elapsed_ms,
        )?;
    } else if summary.cancelled_count > 0 {
        writeln!(
            stdout,
            "{}",
            out_style.yellow(&format!(
                "Cancelled: cleaned {} bucket(s), freed {} ({} skipped).",
                summary.cleaned_count,
                format_bytes(summary.freed_bytes),
                summary.cancelled_count
            ))
        )
        .map_err(|e| e.to_string())?;
        return Ok(130);
    } else {
        let verb = match mode {
            CleanMode::Permanent => "Cleaned",
            CleanMode::Trash => "Moved to Trash:",
        };
        let msg = format!(
            "{verb} {} cache bucket(s), freed {} in {}{}.",
            summary.cleaned_count,
            format_bytes(summary.freed_bytes),
            format_duration_ms(summary.elapsed_ms),
            if summary.failed_count > 0 {
                format!(" ({} failed)", summary.failed_count)
            } else {
                String::new()
            }
        );
        if summary.failed_count > 0 {
            writeln!(stdout, "{}", out_style.yellow(&msg)).map_err(|e| e.to_string())?;
        } else {
            writeln!(stdout, "{}", out_style.green(&msg)).map_err(|e| e.to_string())?;
        }
    }

    Ok(if summary.cancelled_count > 0 {
        130
    } else if summary.failed_count > 0 {
        1
    } else {
        0
    })
}

fn handle_clean<R: BufRead, W: Write, E: Write>(
    cli: Cli,
    cancel: Arc<AtomicBool>,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
    io_ctx: IoContext,
) -> Result<i32, String> {
    if let Some(jobs) = cli.jobs
        && jobs == 0
    {
        return Err("--jobs must be at least 1".to_string());
    }

    if cli.json && !cli.yes && !cli.dry_run {
        return Err("--json requires --yes or --dry-run to avoid interactive prompts".to_string());
    }

    if cli.interactive && !(io_ctx.stdin_is_tty && io_ctx.stdout_is_tty) {
        return Err("--interactive requires a TTY terminal".to_string());
    }

    let (user_cfg, loaded_cfg_path) = config::load_config(cli.config.as_deref(), cli.no_config)?;
    let settings = config::resolve_settings(&cli, &user_cfg, loaded_cfg_path)?;

    for path in &settings.paths {
        if !path.exists() {
            return Err(format!("path does not exist: {}", path.display()));
        }
    }

    let use_tui = if cli.interactive {
        true
    } else if cli.no_tui || cli.yes || cli.dry_run || cli.json || cli.quiet {
        false
    } else {
        io_ctx.stdin_is_tty && io_ctx.stdout_is_tty && io_ctx.stderr_is_tty
    };

    let no_color_env = std::env::var_os("NO_COLOR").is_some();
    let out_style = Style {
        enabled: io_ctx.stdout_is_tty && !cli.no_color && !no_color_env && !cli.json,
    };
    let err_style = Style {
        enabled: io_ctx.stderr_is_tty && !cli.no_color && !no_color_env && !cli.json,
    };

    let delete_mode = if settings.trash {
        CleanMode::Trash
    } else {
        CleanMode::Permanent
    };

    let scan_config = ScanConfig {
        roots: settings.paths.clone(),
        max_depth: settings.max_depth,
        min_size: settings.min_size,
        older_than_days: settings.older_than_days,
        keep_recent: settings.keep_recent,
        excludes: settings.excludes.clone(),
        protected_paths: settings.protected_paths.clone(),
        include_hidden: settings.include_hidden,
        include_locked: cli.include_locked,
        profile: cli.profile,
        sort: settings.sort,
    };

    let cwd = std::env::current_dir().ok();

    if use_tui {
        return tui::run_tui_interactive(
            scan_config,
            TuiOptions {
                sort: settings.sort,
                delete_mode,
                profile: cli.profile,
                allow_locked: cli.include_locked,
                locked_skipped_count: 0,
                protected_skipped_count: 0,
                kept_recent_count: 0,
            },
            cwd,
            cli.jobs,
            cancel,
        );
    }

    let pool = build_pool(cli.jobs)?;

    let show_progress = io_ctx.stderr_is_tty && !cli.quiet && !cli.json;
    let home_dir = dirs::home_dir();

    let spinner = if show_progress {
        let pb = ProgressBar::with_draw_target(None, ProgressDrawTarget::stderr());
        pb.set_style(
            ProgressStyle::with_template("{spinner:.cyan} {msg}")
                .unwrap_or_else(|_| ProgressStyle::default_spinner()),
        );
        let root_label = settings
            .paths
            .iter()
            .map(|p| {
                if home_dir.as_deref() == Some(p.as_path()) {
                    "~".to_string()
                } else {
                    format::display_compact_path(p, None, home_dir.as_deref())
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        pb.set_message(format!(
            "Scanning {root_label} for Rust target directories..."
        ));
        pb.enable_steady_tick(Duration::from_millis(80));
        Some(pb)
    } else {
        None
    };

    let scan_result = run_in_pool(pool.as_ref(), || {
        scanner::scan_targets_with_options(&scan_config, &cancel, false)
    });

    if let Some(pb) = spinner {
        pb.finish_and_clear();
    }

    if scan_result.cancelled {
        if cli.json {
            write_json_report(
                stdout,
                "cancelled",
                delete_mode,
                cli.profile,
                &scan_result,
                Vec::new(),
                0,
                0,
                0,
                0,
                0,
            )?;
        } else if !cli.quiet {
            writeln!(stdout, "Scan cancelled.").map_err(|e| e.to_string())?;
        }
        return Ok(130);
    }

    if cli.verbose && !cli.json {
        if let Some(cfg_path) = &settings.config_path {
            writeln!(
                stderr,
                "{} loaded config {}",
                err_style.dim("Info:"),
                cfg_path.display()
            )
            .map_err(|e| e.to_string())?;
        }
        for warning in &scan_result.warnings {
            writeln!(
                stderr,
                "{} {}: {}",
                err_style.yellow("Warning:"),
                warning.path.display(),
                warning.message
            )
            .map_err(|e| e.to_string())?;
        }
    }

    if scan_result.targets.is_empty() {
        if cli.json {
            write_json_report(
                stdout,
                "empty",
                delete_mode,
                cli.profile,
                &scan_result,
                Vec::new(),
                0,
                0,
                0,
                0,
                0,
            )?;
        } else if !cli.quiet {
            let skipped = format_skip_notes(&scan_result);
            if skipped.is_empty() {
                writeln!(stdout, "No Rust target directories found.").map_err(|e| e.to_string())?;
            } else {
                writeln!(
                    stdout,
                    "No matching Rust target directories found ({skipped})."
                )
                .map_err(|e| e.to_string())?;
            }
        }
        return Ok(0);
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if !cli.quiet && !cli.json {
        let table = render_target_table(
            &scan_result.targets,
            cwd.as_deref(),
            home_dir.as_deref(),
            now_secs,
            &out_style,
        );
        write!(stdout, "{table}").map_err(|e| e.to_string())?;

        let count = scan_result.targets.len();
        let noun = if count == 1 {
            "directory"
        } else {
            "directories"
        };
        let profile_note = if cli.profile == cli::CleanProfile::All {
            String::new()
        } else {
            format!(" [profile: {}]", cli.profile)
        };
        let summary_line = format!(
            "Found {count} Rust target {noun} ({} reclaimable){} in {}",
            format_bytes(scan_result.total_reclaimable_bytes),
            profile_note,
            format_duration_ms(scan_result.elapsed_ms)
        );
        let skip_notes = format_skip_notes(&scan_result);
        if skip_notes.is_empty() {
            writeln!(stdout, "{}", out_style.bold(&summary_line)).map_err(|e| e.to_string())?;
        } else {
            writeln!(
                stdout,
                "{} {}",
                out_style.bold(&summary_line),
                out_style.dim(&format!("({skip_notes})"))
            )
            .map_err(|e| e.to_string())?;
        }
    }

    if cli.dry_run {
        if cli.json {
            write_json_report(
                stdout,
                "dry_run",
                delete_mode,
                cli.profile,
                &scan_result,
                Vec::new(),
                0,
                0,
                0,
                0,
                0,
            )?;
        } else if !cli.quiet {
            writeln!(
                stdout,
                "{}",
                out_style.yellow("Dry run enabled: nothing was deleted.")
            )
            .map_err(|e| e.to_string())?;
        }
        return Ok(0);
    }

    if !cli.yes {
        let count = scan_result.targets.len();
        let noun = if count == 1 {
            "directory"
        } else {
            "directories"
        };
        let action = match delete_mode {
            CleanMode::Permanent => "Clean",
            CleanMode::Trash => "Move to Trash",
        };
        write!(
            stdout,
            "{action} {count} target {noun} and free {}? [y/N] ",
            format_bytes(scan_result.total_reclaimable_bytes)
        )
        .map_err(|e| e.to_string())?;
        stdout.flush().map_err(|e| e.to_string())?;

        let mut answer = String::new();
        stdin.read_line(&mut answer).map_err(|e| e.to_string())?;
        let normalized = answer.trim().to_ascii_lowercase();
        if normalized != "y" && normalized != "yes" {
            writeln!(stdout, "Aborted. Nothing was deleted.").map_err(|e| e.to_string())?;
            return Ok(0);
        }
    }

    let progress_bar = if show_progress {
        let pb = ProgressBar::with_draw_target(
            Some(scan_result.targets.len() as u64),
            ProgressDrawTarget::stderr(),
        );
        pb.set_style(
            ProgressStyle::with_template("{spinner:.green} [{bar:30.cyan/dim}] {pos}/{len} {msg}")
                .unwrap_or_else(|_| ProgressStyle::default_bar())
                .progress_chars("=> "),
        );
        pb.set_message("Cleaning target directories...");
        Some(pb)
    } else {
        None
    };

    let clean_summary = run_in_pool(pool.as_ref(), || {
        cleaner::clean_targets(
            &scan_result.targets,
            delete_mode,
            cli.profile,
            cli.include_locked,
            &cancel,
            |item| {
                if let Some(ref pb) = progress_bar {
                    pb.inc(1);
                    if let Some(name) = item.target_path.parent().and_then(|p| p.file_name()) {
                        pb.set_message(name.to_string_lossy().into_owned());
                    }
                }
            },
        )
    });

    if let Some(pb) = progress_bar {
        pb.finish_and_clear();
    }

    if !cli.json {
        for item in clean_summary
            .results
            .iter()
            .filter(|r| !r.removed && !r.cancelled)
        {
            writeln!(
                stderr,
                "{} failed to remove {}: {}",
                err_style.red("Error:"),
                item.target_path.display(),
                item.error.as_deref().unwrap_or("unknown error")
            )
            .map_err(|e| e.to_string())?;
        }
    }

    if cli.json {
        let mode = if clean_summary.cancelled_count > 0 {
            "cancelled"
        } else {
            "cleaned"
        };
        write_json_report(
            stdout,
            mode,
            delete_mode,
            cli.profile,
            &scan_result,
            clean_summary.results,
            clean_summary.cleaned_count,
            clean_summary.failed_count,
            clean_summary.cancelled_count,
            clean_summary.freed_bytes,
            clean_summary.elapsed_ms,
        )?;
    } else {
        let verb = match delete_mode {
            CleanMode::Permanent => "Cleaned",
            CleanMode::Trash => "Moved to Trash:",
        };
        let mut details = Vec::new();
        if clean_summary.failed_count > 0 {
            details.push(format!("{} failed", clean_summary.failed_count));
        }
        if clean_summary.cancelled_count > 0 {
            details.push(format!("{} cancelled", clean_summary.cancelled_count));
        }
        let suffix = if details.is_empty() {
            String::new()
        } else {
            format!(" ({})", details.join(", "))
        };
        let msg = format!(
            "{verb} {} target(s), freed {} in {}{suffix}.",
            clean_summary.cleaned_count,
            format_bytes(clean_summary.freed_bytes),
            format_duration_ms(clean_summary.elapsed_ms),
        );
        if clean_summary.failed_count > 0 || clean_summary.cancelled_count > 0 {
            writeln!(stdout, "{}", out_style.yellow(&msg)).map_err(|e| e.to_string())?;
        } else {
            writeln!(stdout, "{}", out_style.green(&msg)).map_err(|e| e.to_string())?;
        }
    }

    Ok(if clean_summary.cancelled_count > 0 {
        130
    } else if clean_summary.failed_count > 0 {
        1
    } else {
        0
    })
}

fn format_skip_notes(scan: &ScanResult) -> String {
    let mut parts = Vec::new();
    if scan.locked_skipped_count > 0 {
        parts.push(format!("{} locked", scan.locked_skipped_count));
    }
    if scan.protected_skipped_count > 0 {
        parts.push(format!("{} protected", scan.protected_skipped_count));
    }
    if scan.kept_recent_count > 0 {
        parts.push(format!("{} kept recent", scan.kept_recent_count));
    }
    if scan.filtered_out_count > 0 {
        parts.push(format!("{} filtered out", scan.filtered_out_count));
    }
    parts.join(", ")
}

fn build_pool(jobs: Option<usize>) -> Result<Option<rayon::ThreadPool>, String> {
    match jobs {
        Some(n) => Ok(Some(
            rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .build()
                .map_err(|e| format!("failed to create thread pool with {n} threads: {e}"))?,
        )),
        None => Ok(None),
    }
}

fn run_in_pool<T, F>(pool: Option<&rayon::ThreadPool>, f: F) -> T
where
    T: Send,
    F: FnOnce() -> T + Send,
{
    match pool {
        Some(p) => p.install(f),
        None => f(),
    }
}

#[allow(clippy::too_many_arguments)]
fn write_json_report<W: Write>(
    stdout: &mut W,
    mode: &'static str,
    delete_mode: CleanMode,
    profile: cli::CleanProfile,
    scan: &ScanResult,
    results: Vec<cleaner::CleanItemResult>,
    cleaned_count: usize,
    failed_count: usize,
    cancelled_count: usize,
    freed_bytes: u64,
    clean_elapsed_ms: u128,
) -> Result<(), String> {
    let report = JsonReport {
        mode,
        delete_mode,
        profile,
        matched_count: scan.targets.len(),
        filtered_out_count: scan.filtered_out_count,
        locked_skipped_count: scan.locked_skipped_count,
        protected_skipped_count: scan.protected_skipped_count,
        kept_recent_count: scan.kept_recent_count,
        total_size_bytes: scan.total_size_bytes,
        total_reclaimable_bytes: scan.total_reclaimable_bytes,
        cleaned_count,
        failed_count,
        cancelled_count,
        freed_bytes,
        cancelled: scan.cancelled || cancelled_count > 0,
        scan_elapsed_ms: scan.elapsed_ms,
        clean_elapsed_ms,
        targets: scan.targets.clone(),
        results,
        warnings: scan.warnings.clone(),
    };

    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("failed to serialize JSON report: {e}"))?;
    writeln!(stdout, "{json}").map_err(|e| e.to_string())
}

#[allow(clippy::too_many_arguments)]
fn write_cache_json_report<W: Write>(
    stdout: &mut W,
    mode: &'static str,
    delete_mode: CleanMode,
    scan: &cache::CacheScanResult,
    results: Vec<cache::CacheCleanItemResult>,
    cleaned_count: usize,
    failed_count: usize,
    cancelled_count: usize,
    freed_bytes: u64,
    clean_elapsed_ms: u128,
) -> Result<(), String> {
    let report = CacheJsonReport {
        mode,
        delete_mode,
        cargo_home: scan.cargo_home.display().to_string(),
        total_size_bytes: scan.total_size_bytes,
        cleaned_count,
        failed_count,
        cancelled_count,
        freed_bytes,
        scan_elapsed_ms: scan.elapsed_ms,
        clean_elapsed_ms,
        buckets: scan.buckets.clone(),
        results,
    };

    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("failed to serialize JSON report: {e}"))?;
    writeln!(stdout, "{json}").map_err(|e| e.to_string())
}
