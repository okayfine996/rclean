mod modals;
mod render;
mod state;

pub use state::{
    ActiveTab, CleanFeedEntry, CleanFeedStatus, DoneSummary, TuiModal, TuiOptions, TuiState,
};

use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::widgets::TableState;

use crate::apps::{self, AppCleanSummary, AppCleanerId, AppScanResult};
use crate::cache::{self, CacheCleanSummary, CacheScanResult};
use crate::cleaner::{self, CleanMode, CleanSummary};
use crate::format::{format_bytes, format_duration_ms};
use crate::scanner::{self, ScanConfig, ScanProgress, ScanResult, TargetInfo};

const ANIM_FRAME_MS: u64 = 33;
const IDLE_POLL_MS: u64 = 120;
const TICK_INTERVAL_MS: u64 = 80;

enum WorkerMsg {
    ScanVisiting(PathBuf),
    ScanFound(TargetInfo),
    ScanFinished(ScanResult),
    CacheFinished(CacheScanResult),
    AppsFinished(AppScanResult),
    CleanItem {
        label: String,
        bytes: u64,
        removed: bool,
        cancelled: bool,
        error: Option<String>,
    },
    CleanTargetsFinished(CleanSummary),
    CleanCacheFinished(CacheCleanSummary),
    CleanAppsFinished(AppCleanSummary),
}

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
}

impl TerminalGuard {
    fn enter() -> Result<Self, String> {
        enable_raw_mode().map_err(|e| format!("failed to enable raw mode: {e}"))?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen)
            .map_err(|e| format!("failed to enter alternate screen: {e}"))?;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal =
            Terminal::new(backend).map_err(|e| format!("failed to initialize terminal: {e}"))?;
        terminal
            .clear()
            .map_err(|e| format!("failed to clear terminal: {e}"))?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

/// Launches the TUI with pre-scanned targets (kept for direct library callers).
pub fn run_tui(
    state: TuiState,
    cwd: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
) -> Result<i32, String> {
    let (tx, rx) = mpsc::channel();
    run_tui_event_loop(state, cwd, cancel, tx, rx, None)
}

fn spawn_scan_workers(
    scan_config: ScanConfig,
    jobs: Option<usize>,
    cancel: Arc<AtomicBool>,
    tx: mpsc::Sender<WorkerMsg>,
) {
    let cache_langs = scan_config.ecosystems.clone();
    let tx_targets = tx.clone();
    let cancel_targets = Arc::clone(&cancel);
    thread::spawn(move || {
        let run_scan = || {
            scanner::scan_targets_streaming(&scan_config, &cancel_targets, true, |ev| match ev {
                ScanProgress::Visiting(path) => {
                    let _ = tx_targets.send(WorkerMsg::ScanVisiting(path));
                }
                ScanProgress::Found(info) => {
                    let _ = tx_targets.send(WorkerMsg::ScanFound(info));
                }
            })
        };

        let result = match jobs {
            Some(n) => match rayon::ThreadPoolBuilder::new().num_threads(n).build() {
                Ok(pool) => pool.install(run_scan),
                Err(_) => run_scan(),
            },
            None => run_scan(),
        };

        let _ = tx_targets.send(WorkerMsg::ScanFinished(result));
    });

    let tx_cache = tx.clone();
    thread::spawn(move || {
        if let Ok(result) = cache::scan_caches(None, &[], &cache_langs) {
            let _ = tx_cache.send(WorkerMsg::CacheFinished(result));
        }
    });

    thread::spawn(move || {
        let result = apps::scan_apps(&[], &[]);
        let _ = tx.send(WorkerMsg::AppsFinished(result));
    });
}

/// Launches the live animated TUI with rescan (`r`) support.
pub fn run_tui_interactive(
    scan_config: ScanConfig,
    opts: TuiOptions,
    cwd: Option<PathBuf>,
    jobs: Option<usize>,
    cancel: Arc<AtomicBool>,
) -> Result<i32, String> {
    let mut state = TuiState::new(Vec::new(), opts);
    state.begin_scan(Instant::now());

    let (tx, rx) = mpsc::channel();
    spawn_scan_workers(scan_config.clone(), jobs, Arc::clone(&cancel), tx.clone());
    run_tui_event_loop(state, cwd, cancel, tx, rx, Some((&scan_config, jobs)))
}

fn run_tui_event_loop(
    mut state: TuiState,
    cwd: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
    tx: mpsc::Sender<WorkerMsg>,
    rx: mpsc::Receiver<WorkerMsg>,
    rescan_ctx: Option<(&ScanConfig, Option<usize>)>,
) -> Result<i32, String> {
    let mut guard = TerminalGuard::enter()?;
    let mut table_state = TableState::default();
    let mut last_tick = Instant::now();
    let home = dirs::home_dir();

    loop {
        let now = Instant::now();
        if now.duration_since(last_tick) >= Duration::from_millis(TICK_INTERVAL_MS) {
            state.anim_tick = state.anim_tick.wrapping_add(1);
            last_tick = now;
        }

        if cancel.load(Ordering::Relaxed) && !matches!(state.modal, TuiModal::Cleaning { .. }) {
            break;
        }

        drain_worker_messages(&mut state, &rx, now);

        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        table_state.select(match state.active_tab {
            ActiveTab::Targets => {
                if state.filtered_indices.is_empty() {
                    None
                } else {
                    Some(state.cursor)
                }
            }
            ActiveTab::Cache => {
                if state.cache_buckets.is_empty() {
                    None
                } else {
                    Some(state.cache_cursor)
                }
            }
            ActiveTab::Apps => {
                if state.apps_filtered_indices.is_empty() {
                    None
                } else {
                    Some(state.apps_cursor)
                }
            }
        });

        guard
            .terminal
            .draw(|f| {
                render::draw_ui(
                    f,
                    &state,
                    &mut table_state,
                    cwd.as_deref(),
                    home.as_deref(),
                    now_secs,
                    now,
                )
            })
            .map_err(|e| format!("failed to draw TUI frame: {e}"))?;

        if state.should_quit {
            break;
        }

        let poll_ms = if state.is_animating(now) {
            ANIM_FRAME_MS
        } else {
            IDLE_POLL_MS
        };

        if event::poll(Duration::from_millis(poll_ms))
            .map_err(|e| format!("terminal event poll failed: {e}"))?
            && let Event::Key(key) =
                event::read().map_err(|e| format!("failed to read key event: {e}"))?
            && key.kind == KeyEventKind::Press
        {
            handle_key(
                &mut state,
                key,
                &cancel,
                &tx,
                now_secs,
                Instant::now(),
                rescan_ctx,
            );
        }
    }

    drop(guard);

    if let Some(summary) = &state.final_summary {
        let mode_verb = match summary.mode {
            CleanMode::Permanent => "Cleaned",
            CleanMode::Trash => "Moved to Trash:",
        };
        if summary.failed_count > 0 {
            eprintln!(
                "{mode_verb} {} {}, freed {} in {} ({} failed).",
                summary.cleaned_count,
                summary.label,
                format_bytes(summary.freed_bytes),
                format_duration_ms(summary.elapsed_ms),
                summary.failed_count
            );
            return Ok(1);
        }
        println!(
            "{mode_verb} {} {}, freed {} in {}.",
            summary.cleaned_count,
            summary.label,
            format_bytes(summary.freed_bytes),
            format_duration_ms(summary.elapsed_ms)
        );
    }

    Ok(0)
}

fn drain_worker_messages(state: &mut TuiState, rx: &mpsc::Receiver<WorkerMsg>, now: Instant) {
    while let Ok(msg) = rx.try_recv() {
        match msg {
            WorkerMsg::ScanVisiting(path) => {
                if state.scanning {
                    state.scan_path = Some(path);
                }
            }
            WorkerMsg::ScanFound(info) => {
                if state.scanning {
                    state.push_streamed_target(info, now);
                }
            }
            WorkerMsg::ScanFinished(res) => {
                state.finish_scan(res, now);
            }
            WorkerMsg::CacheFinished(res) => {
                state.finish_cache_scan(res, now);
            }
            WorkerMsg::AppsFinished(res) => {
                state.finish_apps_scan(res, now);
            }
            WorkerMsg::CleanItem {
                label,
                bytes,
                removed,
                cancelled,
                error,
            } => {
                if let TuiModal::Cleaning {
                    ref mut completed,
                    ref mut freed_bytes,
                    ref mut feed,
                    ..
                } = state.modal
                {
                    *completed += 1;
                    if removed {
                        *freed_bytes = freed_bytes.saturating_add(bytes);
                        state.freed_anim.set_target(*freed_bytes, now);
                    }
                    let status = if cancelled {
                        CleanFeedStatus::Cancelled
                    } else if removed {
                        CleanFeedStatus::Done
                    } else {
                        CleanFeedStatus::Failed
                    };
                    if let Some(entry) = feed
                        .iter_mut()
                        .find(|e| e.label == label && e.status == CleanFeedStatus::Cleaning)
                    {
                        entry.status = status;
                        entry.error = error;
                    } else {
                        feed.push(CleanFeedEntry {
                            label,
                            bytes,
                            status,
                            error,
                        });
                    }
                }
            }
            WorkerMsg::CleanTargetsFinished(summary) => {
                let removed_paths: HashSet<PathBuf> = summary
                    .results
                    .iter()
                    .filter(|r| r.removed)
                    .map(|r| r.target_path.clone())
                    .collect();
                state
                    .items
                    .retain(|i| !removed_paths.contains(&i.target_path));
                state.selected.retain(|p| !removed_paths.contains(p));
                state.apply_filter();
                state.sync_counter_targets(now);
                state.freed_anim.set_target(summary.freed_bytes, now);
                let done: DoneSummary = summary.into();
                state.final_summary = Some(done.clone());
                state.modal = TuiModal::Done(done);
            }
            WorkerMsg::CleanCacheFinished(summary) => {
                let removed_paths: HashSet<PathBuf> = summary
                    .results
                    .iter()
                    .filter(|r| r.removed)
                    .map(|r| r.path.clone())
                    .collect();
                state
                    .cache_buckets
                    .retain(|b| !removed_paths.contains(&b.path));
                state.cache_selected.retain(|p| !removed_paths.contains(p));
                if state.cache_buckets.is_empty() {
                    state.cache_cursor = 0;
                } else if state.cache_cursor >= state.cache_buckets.len() {
                    state.cache_cursor = state.cache_buckets.len() - 1;
                }
                state.sync_counter_targets(now);
                state.freed_anim.set_target(summary.freed_bytes, now);
                let done: DoneSummary = summary.into();
                state.final_summary = Some(done.clone());
                state.modal = TuiModal::Done(done);
            }
            WorkerMsg::CleanAppsFinished(summary) => {
                let mut fully_removed: HashSet<AppCleanerId> = HashSet::new();
                for res in &summary.results {
                    if res.removed {
                        fully_removed.insert(res.id);
                    } else if !res.removed_paths.is_empty()
                        && let Some(item) = state.apps_items.iter_mut().find(|i| i.id == res.id)
                    {
                        let removed_set: HashSet<&PathBuf> = res.removed_paths.iter().collect();
                        item.paths.retain(|p| !removed_set.contains(p));
                        item.path_sizes.retain(|ps| !removed_set.contains(&ps.path));
                        item.size_bytes = item.path_sizes.iter().map(|ps| ps.size_bytes).sum();
                        item.file_count = item.path_sizes.iter().map(|ps| ps.file_count).sum();
                        if item.paths.is_empty() {
                            fully_removed.insert(res.id);
                        }
                    }
                }
                state.apps_items.retain(|i| !fully_removed.contains(&i.id));
                state.apps_selected.retain(|id| !fully_removed.contains(id));
                state.apply_apps_filter();
                state.sync_counter_targets(now);
                state.freed_anim.set_target(summary.freed_bytes, now);
                let done: DoneSummary = summary.into();
                state.final_summary = Some(done.clone());
                state.modal = TuiModal::Done(done);
            }
        }
    }
}

fn handle_key(
    state: &mut TuiState,
    key: KeyEvent,
    cancel: &Arc<AtomicBool>,
    tx: &mpsc::Sender<WorkerMsg>,
    now_secs: u64,
    now: Instant,
    rescan_ctx: Option<(&ScanConfig, Option<usize>)>,
) {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        cancel.store(true, Ordering::Relaxed);
        if !matches!(state.modal, TuiModal::Cleaning { .. }) {
            state.should_quit = true;
        }
        return;
    }

    match state.modal {
        TuiModal::Help => {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter
            ) {
                state.modal = TuiModal::None;
            }
            return;
        }
        TuiModal::Inspect => {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Char('i') | KeyCode::Char('q') | KeyCode::Enter
            ) {
                state.modal = TuiModal::None;
            }
            return;
        }
        TuiModal::Done(_) => {
            match key.code {
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char(' ') => {
                    cancel.store(false, Ordering::Relaxed);
                    state.modal = TuiModal::None;
                    state.status_message = Some("Cleanup complete".to_string());
                }
                KeyCode::Char('q') => state.should_quit = true,
                _ => {}
            }
            return;
        }
        TuiModal::Cleaning { .. } => {
            if key.code == KeyCode::Esc || key.code == KeyCode::Char('q') {
                cancel.store(true, Ordering::Relaxed);
            }
            return;
        }
        TuiModal::Confirm => {
            match key.code {
                KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                    start_clean_worker(state, cancel, tx, now);
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Char('q') => {
                    state.modal = TuiModal::None;
                }
                _ => {}
            }
            return;
        }
        TuiModal::None => {}
    }

    if state.search_active {
        match key.code {
            KeyCode::Esc => {
                state.search_active = false;
                match state.active_tab {
                    ActiveTab::Targets => {
                        state.search_query.clear();
                        state.apply_filter();
                    }
                    ActiveTab::Apps => {
                        state.apps_search_query.clear();
                        state.apply_apps_filter();
                    }
                    ActiveTab::Cache => {}
                }
            }
            KeyCode::Enter => {
                state.search_active = false;
            }
            KeyCode::Backspace => match state.active_tab {
                ActiveTab::Targets => {
                    state.search_query.pop();
                    state.apply_filter();
                }
                ActiveTab::Apps => {
                    state.apps_search_query.pop();
                    state.apply_apps_filter();
                }
                ActiveTab::Cache => {}
            },
            KeyCode::Char(c) => match state.active_tab {
                ActiveTab::Targets => {
                    state.search_query.push(c);
                    state.apply_filter();
                }
                ActiveTab::Apps => {
                    state.apps_search_query.push(c);
                    state.apply_apps_filter();
                }
                ActiveTab::Cache => {}
            },
            _ => {}
        }
        return;
    }

    match key.code {
        KeyCode::Char('q') => state.should_quit = true,
        KeyCode::Esc => {
            if state.has_active_filter() {
                state.clear_active_filter(now);
            } else {
                state.should_quit = true;
            }
        }
        KeyCode::Tab => state.toggle_tab(now),
        KeyCode::BackTab => state.prev_tab(now),
        KeyCode::Char('1') => state.switch_tab(ActiveTab::Targets, now),
        KeyCode::Char('2') => state.switch_tab(ActiveTab::Cache, now),
        KeyCode::Char('3') => state.switch_tab(ActiveTab::Apps, now),
        KeyCode::Up | KeyCode::Char('k') => state.move_up(),
        KeyCode::Down | KeyCode::Char('j') => state.move_down(),
        KeyCode::PageUp => state.page_up(10),
        KeyCode::PageDown => state.page_down(10),
        KeyCode::Char(' ') => state.toggle_current_at(now),
        KeyCode::Char('a') => state.toggle_all_visible(),
        KeyCode::Char('n') => state.clear_selection(),
        KeyCode::Char('o') => state.select_older_than_days(7, now_secs),
        KeyCode::Char('s') => state.cycle_sort(),
        KeyCode::Char('l') => state.cycle_lang_filter(now),
        KeyCode::Char('c') => match state.active_tab {
            ActiveTab::Targets => state.cycle_kind_filter(now),
            ActiveTab::Apps => state.cycle_app_category_filter(now),
            ActiveTab::Cache => {}
        },
        KeyCode::Char('t') => state.toggle_delete_mode(),
        KeyCode::Char('i') => state.toggle_inspect(),
        KeyCode::Char('?') => state.toggle_help(),
        KeyCode::Char('r') => {
            if !state.scanning
                && !state.cache_scanning
                && !state.apps_scanning
                && let Some((cfg, jobs)) = rescan_ctx
            {
                cancel.store(false, Ordering::Relaxed);
                state.begin_scan(now);
                spawn_scan_workers(cfg.clone(), jobs, Arc::clone(cancel), tx.clone());
            }
        }
        KeyCode::Char('/') if matches!(state.active_tab, ActiveTab::Targets | ActiveTab::Apps) => {
            state.search_active = true;
            state.status_message = None;
        }
        KeyCode::Enter => {
            if state.active_selected_count() == 0 {
                state.status_message = Some("Select items with Space (or 'a' for all)".to_string());
            } else {
                state.modal = TuiModal::Confirm;
            }
        }
        _ => {}
    }
}

fn start_clean_worker(
    state: &mut TuiState,
    cancel: &Arc<AtomicBool>,
    tx: &mpsc::Sender<WorkerMsg>,
    _now: Instant,
) {
    let mode = state.delete_mode;
    cancel.store(false, Ordering::Relaxed);
    state.freed_anim.snap(0);

    match state.active_tab {
        ActiveTab::Targets => {
            let targets = state.selected_targets();
            if targets.is_empty() {
                state.modal = TuiModal::None;
                return;
            }
            let feed: Vec<CleanFeedEntry> = targets
                .iter()
                .map(|t| CleanFeedEntry {
                    label: format!("[{}] {}", t.ecosystem.short_label(), t.project_name),
                    bytes: t.reclaimable_bytes,
                    status: CleanFeedStatus::Cleaning,
                    error: None,
                })
                .collect();
            let labels: std::collections::HashMap<PathBuf, String> = targets
                .iter()
                .map(|t| {
                    (
                        t.target_path.clone(),
                        format!("[{}] {}", t.ecosystem.short_label(), t.project_name),
                    )
                })
                .collect();
            let total = targets.len();
            let profile = state.profile;
            let allow_locked = state.allow_locked;
            let cancel_bg = Arc::clone(cancel);
            let tx_bg = tx.clone();

            state.modal = TuiModal::Cleaning {
                completed: 0,
                total,
                freed_bytes: 0,
                feed,
            };

            thread::spawn(move || {
                let summary = cleaner::clean_targets(
                    &targets,
                    mode,
                    profile,
                    allow_locked,
                    &cancel_bg,
                    |item| {
                        let label = labels
                            .get(&item.target_path)
                            .cloned()
                            .unwrap_or_else(|| item.target_path.display().to_string());
                        let _ = tx_bg.send(WorkerMsg::CleanItem {
                            label,
                            bytes: item.size_bytes,
                            removed: item.removed,
                            cancelled: item.cancelled,
                            error: item.error.clone(),
                        });
                    },
                );
                let _ = tx_bg.send(WorkerMsg::CleanTargetsFinished(summary));
            });
        }
        ActiveTab::Cache => {
            let buckets = state.selected_cache_buckets();
            let Some(cargo_home) = state.cache_home.clone() else {
                state.modal = TuiModal::None;
                return;
            };
            if buckets.is_empty() {
                state.modal = TuiModal::None;
                return;
            }
            let feed: Vec<CleanFeedEntry> = buckets
                .iter()
                .map(|b| CleanFeedEntry {
                    label: b.id.to_string(),
                    bytes: b.size_bytes,
                    status: CleanFeedStatus::Cleaning,
                    error: None,
                })
                .collect();
            let total = buckets.len();
            let cancel_bg = Arc::clone(cancel);
            let tx_bg = tx.clone();

            state.modal = TuiModal::Cleaning {
                completed: 0,
                total,
                freed_bytes: 0,
                feed,
            };

            thread::spawn(move || {
                let summary = cache::clean_caches_with_progress(
                    &cargo_home,
                    &buckets,
                    mode,
                    &cancel_bg,
                    |item| {
                        let _ = tx_bg.send(WorkerMsg::CleanItem {
                            label: item.bucket.id().to_string(),
                            bytes: item.size_bytes,
                            removed: item.removed,
                            cancelled: item.cancelled,
                            error: item.error.clone(),
                        });
                    },
                );
                let _ = tx_bg.send(WorkerMsg::CleanCacheFinished(summary));
            });
        }
        ActiveTab::Apps => {
            let items = state.selected_apps();
            if items.is_empty() {
                state.modal = TuiModal::None;
                return;
            }
            let feed: Vec<CleanFeedEntry> = items
                .iter()
                .map(|i| CleanFeedEntry {
                    label: format!("[{}] {}", i.category.short_label(), i.name),
                    bytes: i.size_bytes,
                    status: CleanFeedStatus::Cleaning,
                    error: None,
                })
                .collect();
            let total = items.len();
            let cancel_bg = Arc::clone(cancel);
            let tx_bg = tx.clone();

            state.modal = TuiModal::Cleaning {
                completed: 0,
                total,
                freed_bytes: 0,
                feed,
            };

            thread::spawn(move || {
                let summary = apps::clean_apps_with_progress(&items, mode, &cancel_bg, |item| {
                    let _ = tx_bg.send(WorkerMsg::CleanItem {
                        label: format!("[{}] {}", item.category.short_label(), item.name),
                        bytes: item.size_bytes,
                        removed: item.removed,
                        cancelled: item.cancelled,
                        error: item.error.clone(),
                    });
                });
                let _ = tx_bg.send(WorkerMsg::CleanAppsFinished(summary));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{AppCategory, AppCleanerInfo};
    use crate::cleaner::{CleanImpact, PathSizeInfo};
    use crate::tui::state::tests::{default_opts, sample_item};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn handle_key_isolates_search_per_tab_and_esc_clears_before_quit() {
        let now = Instant::now();
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, _rx) = mpsc::channel();

        let mut state = TuiState::new(
            vec![
                sample_item("alpha", 500, 100, false),
                sample_item("beta", 300, 100, false),
            ],
            default_opts(),
        );
        state.finish_apps_scan(
            AppScanResult {
                items: vec![
                    AppCleanerInfo {
                        id: AppCleanerId::Cursor,
                        slug: "cursor",
                        name: "Cursor",
                        category: AppCategory::Ide,
                        impact: CleanImpact::Safe,
                        impact_note: "safe",
                        preserved_note: "kept",
                        description: "caches",
                        detail: "Cache".to_string(),
                        paths: vec![PathBuf::from("/fake/cursor")],
                        path_sizes: Vec::new(),
                        exists: true,
                        is_running: false,
                        size_bytes: 100,
                        file_count: 1,
                    },
                    AppCleanerInfo {
                        id: AppCleanerId::Zed,
                        slug: "zed",
                        name: "Zed",
                        category: AppCategory::Ide,
                        impact: CleanImpact::Safe,
                        impact_note: "safe",
                        preserved_note: "kept",
                        description: "logs",
                        detail: "logs".to_string(),
                        paths: vec![PathBuf::from("/fake/zed")],
                        path_sizes: Vec::new(),
                        exists: true,
                        is_running: false,
                        size_bytes: 200,
                        file_count: 2,
                    },
                ],
                total_size_bytes: 300,
                safe_size_bytes: 300,
                redownload_size_bytes: 0,
                review_size_bytes: 0,
                elapsed_ms: 1,
            },
            now,
        );

        // Search on Projects for "alpha".
        handle_key(
            &mut state,
            key(KeyCode::Char('/')),
            &cancel,
            &tx,
            0,
            now,
            None,
        );
        for c in "alpha".chars() {
            handle_key(
                &mut state,
                key(KeyCode::Char(c)),
                &cancel,
                &tx,
                0,
                now,
                None,
            );
        }
        handle_key(&mut state, key(KeyCode::Enter), &cancel, &tx, 0, now, None);
        assert_eq!(state.search_query, "alpha");
        assert_eq!(state.filtered_indices.len(), 1);

        // Switch to Apps — its search query must remain untouched and show both apps.
        handle_key(
            &mut state,
            key(KeyCode::Char('3')),
            &cancel,
            &tx,
            0,
            now,
            None,
        );
        assert_eq!(state.active_tab, ActiveTab::Apps);
        assert_eq!(state.active_search_query(), "");
        assert_eq!(state.apps_filtered_indices.len(), 2);

        // Back to Projects: first Esc clears filter (does NOT quit); second Esc quits.
        handle_key(
            &mut state,
            key(KeyCode::Char('1')),
            &cancel,
            &tx,
            0,
            now,
            None,
        );
        handle_key(&mut state, key(KeyCode::Esc), &cancel, &tx, 0, now, None);
        assert!(!state.should_quit);
        assert_eq!(state.search_query, "");
        assert_eq!(state.filtered_indices.len(), 2);

        handle_key(&mut state, key(KeyCode::Esc), &cancel, &tx, 0, now, None);
        assert!(state.should_quit);
    }

    #[test]
    fn drain_partial_app_cleanup_updates_remaining_paths_and_bytes() {
        let now = Instant::now();
        let (tx, rx) = mpsc::channel();
        let mut state = TuiState::new(Vec::new(), default_opts());
        let p1 = PathBuf::from("/fake/jb/old");
        let p2 = PathBuf::from("/fake/jb/new");

        state.finish_apps_scan(
            AppScanResult {
                items: vec![AppCleanerInfo {
                    id: AppCleanerId::Jetbrains,
                    slug: "jetbrains",
                    name: "JetBrains IDEs",
                    category: AppCategory::Ide,
                    impact: CleanImpact::Safe,
                    impact_note: "safe",
                    preserved_note: "kept",
                    description: "caches",
                    detail: "old, new".to_string(),
                    paths: vec![p1.clone(), p2.clone()],
                    path_sizes: vec![
                        PathSizeInfo {
                            path: p1.clone(),
                            size_bytes: 500,
                            file_count: 5,
                        },
                        PathSizeInfo {
                            path: p2.clone(),
                            size_bytes: 300,
                            file_count: 3,
                        },
                    ],
                    exists: true,
                    is_running: false,
                    size_bytes: 800,
                    file_count: 8,
                }],
                total_size_bytes: 800,
                safe_size_bytes: 800,
                redownload_size_bytes: 0,
                review_size_bytes: 0,
                elapsed_ms: 1,
            },
            now,
        );

        let _ = tx.send(WorkerMsg::CleanAppsFinished(AppCleanSummary {
            results: vec![apps::AppCleanItemResult {
                id: AppCleanerId::Jetbrains,
                slug: "jetbrains",
                name: "JetBrains IDEs",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                paths: vec![p1.clone(), p2.clone()],
                removed_paths: vec![p1],
                size_bytes: 500,
                removed: false,
                cancelled: false,
                error: Some("permission denied".to_string()),
            }],
            cleaned_count: 0,
            failed_count: 1,
            cancelled_count: 0,
            freed_bytes: 500,
            mode: CleanMode::Permanent,
            elapsed_ms: 5,
        }));

        drain_worker_messages(&mut state, &rx, now);
        assert_eq!(state.apps_items.len(), 1);
        assert_eq!(state.apps_items[0].paths, vec![p2]);
        assert_eq!(state.apps_items[0].size_bytes, 300);
        assert_eq!(state.apps_items[0].file_count, 3);
        assert_eq!(state.final_summary.as_ref().unwrap().freed_bytes, 500);
    }
}
