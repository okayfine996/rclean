use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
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
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Cell, Clear, Paragraph, Row, Table, TableState,
};
use ratatui::{Frame, Terminal};

use crate::anim::{
    AnimatedValue, FlashTimer, indeterminate_bar, radar_frame, smooth_progress_bar, sparkle_frame,
    spinner_frame,
};
use crate::cache::{self, CacheBucketInfo, CacheCleanSummary, CacheScanResult};
use crate::cleaner::{self, CleanMode, CleanSummary};
use crate::cli::{CleanProfile, KindFilter, SortField};
use crate::ecosystem::{ArtifactKind, Ecosystem};
use crate::format::{display_compact_path, format_age, format_bytes, format_duration_ms};
use crate::scanner::{self, ScanConfig, ScanProgress, ScanResult, TargetInfo};

const ONE_MIB_200: u64 = 200 * 1024 * 1024;
const ONE_GIB: u64 = 1024 * 1024 * 1024;
const HIGHLIGHT_BG: Color = Color::Indexed(238);
const ANIM_FRAME_MS: u64 = 33;
const IDLE_POLL_MS: u64 = 120;
const TICK_INTERVAL_MS: u64 = 80;

/// Active view tab inside the unified TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Targets,
    Cache,
}

/// Live status of an individual item inside the Mole-style cleaning feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanFeedStatus {
    Cleaning,
    Done,
    Failed,
    Cancelled,
}

/// One row shown in the live cleaning progress overlay.
#[derive(Debug, Clone)]
pub struct CleanFeedEntry {
    pub label: String,
    pub bytes: u64,
    pub status: CleanFeedStatus,
    pub error: Option<String>,
}

/// Unified summary shown in the completion modal for either tab.
#[derive(Debug, Clone)]
pub struct DoneSummary {
    pub mode: CleanMode,
    pub label: &'static str,
    pub cleaned_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub freed_bytes: u64,
    pub elapsed_ms: u128,
}

impl From<CleanSummary> for DoneSummary {
    fn from(s: CleanSummary) -> Self {
        Self {
            mode: s.mode,
            label: "project(s)",
            cleaned_count: s.cleaned_count,
            failed_count: s.failed_count,
            cancelled_count: s.cancelled_count,
            freed_bytes: s.freed_bytes,
            elapsed_ms: s.elapsed_ms,
        }
    }
}

impl From<CacheCleanSummary> for DoneSummary {
    fn from(s: CacheCleanSummary) -> Self {
        Self {
            mode: s.mode,
            label: "cache bucket(s)",
            cleaned_count: s.cleaned_count,
            failed_count: s.failed_count,
            cancelled_count: s.cancelled_count,
            freed_bytes: s.freed_bytes,
            elapsed_ms: s.elapsed_ms,
        }
    }
}

/// Active modal state inside the TUI.
#[derive(Debug, Clone)]
pub enum TuiModal {
    None,
    Help,
    Confirm,
    Cleaning {
        completed: usize,
        total: usize,
        freed_bytes: u64,
        feed: Vec<CleanFeedEntry>,
    },
    Done(DoneSummary),
}

enum WorkerMsg {
    ScanVisiting(PathBuf),
    ScanFound(TargetInfo),
    ScanFinished(ScanResult),
    CacheFinished(CacheScanResult),
    CleanItem {
        label: String,
        bytes: u64,
        removed: bool,
        cancelled: bool,
        error: Option<String>,
    },
    CleanTargetsFinished(CleanSummary),
    CleanCacheFinished(CacheCleanSummary),
}

/// Configuration options passed into [`TuiState::new`].
#[derive(Debug, Clone, Copy)]
pub struct TuiOptions {
    pub sort: SortField,
    pub delete_mode: CleanMode,
    pub profile: CleanProfile,
    pub allow_locked: bool,
    pub locked_skipped_count: usize,
    pub protected_skipped_count: usize,
    pub kept_recent_count: usize,
}

/// Pure, unit-testable state machine backing the interactive TUI.
#[derive(Debug)]
pub struct TuiState {
    pub active_tab: ActiveTab,
    pub items: Vec<TargetInfo>,
    pub filtered_indices: Vec<usize>,
    pub selected: HashSet<PathBuf>,
    pub cursor: usize,
    pub cache_home: Option<PathBuf>,
    pub cache_buckets: Vec<CacheBucketInfo>,
    pub cache_selected: HashSet<PathBuf>,
    pub cache_cursor: usize,
    pub cache_scanning: bool,
    pub scanning: bool,
    pub scan_path: Option<PathBuf>,
    pub scan_elapsed_ms: Option<u128>,
    pub sort: SortField,
    pub lang_filter: Option<Ecosystem>,
    pub kind_filter: KindFilter,
    pub search_active: bool,
    pub search_query: String,
    pub delete_mode: CleanMode,
    pub profile: CleanProfile,
    pub allow_locked: bool,
    pub modal: TuiModal,
    pub status_message: Option<String>,
    pub should_quit: bool,
    pub final_summary: Option<DoneSummary>,
    pub locked_skipped_count: usize,
    pub protected_skipped_count: usize,
    pub kept_recent_count: usize,
    pub anim_tick: u64,
    pub total_anim: AnimatedValue,
    pub selected_anim: AnimatedValue,
    pub freed_anim: AnimatedValue,
    pub flash: FlashTimer,
}

impl TuiState {
    pub fn new(items: Vec<TargetInfo>, opts: TuiOptions) -> Self {
        let initial_total: u64 = items.iter().map(|i| i.reclaimable_bytes).sum();
        let mut state = Self {
            active_tab: ActiveTab::Targets,
            items,
            filtered_indices: Vec::new(),
            selected: HashSet::new(),
            cursor: 0,
            cache_home: None,
            cache_buckets: Vec::new(),
            cache_selected: HashSet::new(),
            cache_cursor: 0,
            cache_scanning: false,
            scanning: false,
            scan_path: None,
            scan_elapsed_ms: None,
            sort: opts.sort,
            lang_filter: None,
            kind_filter: KindFilter::All,
            search_active: false,
            search_query: String::new(),
            delete_mode: opts.delete_mode,
            profile: opts.profile,
            allow_locked: opts.allow_locked,
            modal: TuiModal::None,
            status_message: None,
            should_quit: false,
            final_summary: None,
            locked_skipped_count: opts.locked_skipped_count,
            protected_skipped_count: opts.protected_skipped_count,
            kept_recent_count: opts.kept_recent_count,
            anim_tick: 0,
            total_anim: AnimatedValue::new(initial_total),
            selected_anim: AnimatedValue::new(0),
            freed_anim: AnimatedValue::new(0),
            flash: FlashTimer::default(),
        };
        state.sort_items();
        state.apply_filter();
        state
    }

    pub fn begin_scan(&mut self, now: Instant) {
        self.scanning = true;
        self.cache_scanning = true;
        self.scan_path = None;
        self.scan_elapsed_ms = None;
        self.items.clear();
        self.selected.clear();
        self.filtered_indices.clear();
        self.cursor = 0;
        self.cache_buckets.clear();
        self.cache_selected.clear();
        self.cache_cursor = 0;
        self.total_anim.set_target(0, now);
        self.selected_anim.set_target(0, now);
        self.status_message = None;
    }

    pub fn push_streamed_target(&mut self, info: TargetInfo, now: Instant) {
        if self.items.iter().any(|i| i.target_path == info.target_path) {
            return;
        }
        self.items.push(info);
        self.sort_items();
        self.sync_counter_targets(now);
    }

    pub fn finish_scan(&mut self, res: ScanResult, now: Instant) {
        self.scanning = false;
        self.scan_path = None;
        self.scan_elapsed_ms = Some(res.elapsed_ms);
        self.locked_skipped_count = res.locked_skipped_count;
        self.protected_skipped_count = res.protected_skipped_count;
        self.kept_recent_count = res.kept_recent_count;
        self.items = res.targets;
        self.sort_items();
        self.sync_counter_targets(now);
    }

    pub fn finish_cache_scan(&mut self, res: CacheScanResult, now: Instant) {
        self.cache_scanning = false;
        self.cache_home = Some(res.cargo_home);
        self.cache_buckets = res
            .buckets
            .into_iter()
            .filter(|b| b.exists && b.size_bytes > 0)
            .collect();
        self.cache_selected
            .retain(|p| self.cache_buckets.iter().any(|b| b.exists && &b.path == p));
        if self.cache_buckets.is_empty() {
            self.cache_cursor = 0;
        } else if self.cache_cursor >= self.cache_buckets.len() {
            self.cache_cursor = self.cache_buckets.len() - 1;
        }
        self.sync_counter_targets(now);
    }

    pub fn sync_counter_targets(&mut self, now: Instant) {
        let total = match self.active_tab {
            ActiveTab::Targets => self.total_reclaimable_bytes(),
            ActiveTab::Cache => self.cache_total_bytes(),
        };
        let selected = match self.active_tab {
            ActiveTab::Targets => self.selected_total_bytes(),
            ActiveTab::Cache => self.cache_selected_total_bytes(),
        };
        self.total_anim.set_target(total, now);
        self.selected_anim.set_target(selected, now);
    }

    pub fn switch_tab(&mut self, tab: ActiveTab, now: Instant) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.search_active = false;
            self.status_message = None;
            self.sync_counter_targets(now);
        }
    }

    pub fn toggle_tab(&mut self, now: Instant) {
        let next = match self.active_tab {
            ActiveTab::Targets => ActiveTab::Cache,
            ActiveTab::Cache => ActiveTab::Targets,
        };
        self.switch_tab(next, now);
    }

    pub fn sort_items(&mut self) {
        scanner::sort_targets(&mut self.items, self.sort);
        self.apply_filter();
    }

    pub fn present_ecosystems(&self) -> Vec<Ecosystem> {
        let mut ecos: Vec<Ecosystem> = self.items.iter().map(|i| i.ecosystem).collect();
        ecos.sort();
        ecos.dedup();
        ecos
    }

    pub fn cycle_lang_filter(&mut self, now: Instant) {
        if self.active_tab != ActiveTab::Targets {
            return;
        }
        let present = self.present_ecosystems();
        if present.is_empty() {
            self.lang_filter = None;
            return;
        }
        self.lang_filter = match self.lang_filter {
            None => Some(present[0]),
            Some(current) => match present.iter().position(|&e| e == current) {
                Some(idx) if idx + 1 < present.len() => Some(present[idx + 1]),
                _ => None,
            },
        };
        self.apply_filter();
        self.sync_counter_targets(now);
        self.status_message = Some(match self.lang_filter {
            Some(eco) => format!("Language filter: {eco}"),
            None => "Language filter: all".to_string(),
        });
    }

    pub fn cycle_kind_filter(&mut self, now: Instant) {
        if self.active_tab != ActiveTab::Targets {
            return;
        }
        self.kind_filter = self.kind_filter.next();
        self.apply_filter();
        self.sync_counter_targets(now);
        self.status_message = Some(format!("Kind filter: {}", self.kind_filter));
    }

    pub fn apply_filter(&mut self) {
        let query = self.search_query.trim().to_ascii_lowercase();
        let lang_filter = self.lang_filter;
        let kind_filter = self.kind_filter;
        self.filtered_indices = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if !kind_filter.matches(item.kind) {
                    return false;
                }
                if let Some(eco) = lang_filter
                    && item.ecosystem != eco
                {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                item.project_name.to_ascii_lowercase().contains(&query)
                    || item.ecosystem.short_label().contains(&query)
                    || item
                        .target_path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&query)
            })
            .map(|(idx, _)| idx)
            .collect();

        if self.filtered_indices.is_empty() {
            self.cursor = 0;
        } else if self.cursor >= self.filtered_indices.len() {
            self.cursor = self.filtered_indices.len() - 1;
        }
    }

    pub fn current_item(&self) -> Option<&TargetInfo> {
        let idx = *self.filtered_indices.get(self.cursor)?;
        self.items.get(idx)
    }

    pub fn current_cache_bucket(&self) -> Option<&CacheBucketInfo> {
        self.cache_buckets.get(self.cache_cursor)
    }

    pub fn move_up(&mut self) {
        match self.active_tab {
            ActiveTab::Targets => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                }
            }
            ActiveTab::Cache => {
                if self.cache_cursor > 0 {
                    self.cache_cursor -= 1;
                }
            }
        }
    }

    pub fn move_down(&mut self) {
        match self.active_tab {
            ActiveTab::Targets => {
                if self.cursor + 1 < self.filtered_indices.len() {
                    self.cursor += 1;
                }
            }
            ActiveTab::Cache => {
                if self.cache_cursor + 1 < self.cache_buckets.len() {
                    self.cache_cursor += 1;
                }
            }
        }
    }

    pub fn page_up(&mut self, step: usize) {
        match self.active_tab {
            ActiveTab::Targets => self.cursor = self.cursor.saturating_sub(step),
            ActiveTab::Cache => self.cache_cursor = self.cache_cursor.saturating_sub(step),
        }
    }

    pub fn page_down(&mut self, step: usize) {
        match self.active_tab {
            ActiveTab::Targets => {
                if self.filtered_indices.is_empty() {
                    self.cursor = 0;
                } else {
                    self.cursor = (self.cursor + step).min(self.filtered_indices.len() - 1);
                }
            }
            ActiveTab::Cache => {
                if self.cache_buckets.is_empty() {
                    self.cache_cursor = 0;
                } else {
                    self.cache_cursor =
                        (self.cache_cursor + step).min(self.cache_buckets.len() - 1);
                }
            }
        }
    }

    pub fn toggle_current(&mut self) {
        self.toggle_current_at(Instant::now());
    }

    pub fn toggle_current_at(&mut self, now: Instant) {
        match self.active_tab {
            ActiveTab::Targets => {
                let Some(&idx) = self.filtered_indices.get(self.cursor) else {
                    return;
                };
                let item = &self.items[idx];
                if item.is_locked && !self.allow_locked {
                    let msg = if item.ecosystem == Ecosystem::Python
                        && item.kind == ArtifactKind::Deps
                    {
                        format!(
                            "'{}' is active via $VIRTUAL_ENV (pass --include-locked to override)",
                            item.project_name
                        )
                    } else {
                        format!(
                            "'{}' is locked by Cargo (pass --include-locked to override)",
                            item.project_name
                        )
                    };
                    self.status_message = Some(msg);
                    return;
                }
                self.status_message = None;
                let path = item.target_path.clone();
                if !self.selected.remove(&path) {
                    self.selected.insert(path.clone());
                }
                self.flash.trigger(path, now);
            }
            ActiveTab::Cache => {
                let Some(bucket) = self.cache_buckets.get(self.cache_cursor) else {
                    return;
                };
                if !bucket.exists || bucket.size_bytes == 0 {
                    self.status_message = Some("Bucket is empty".to_string());
                    return;
                }
                self.status_message = None;
                let path = bucket.path.clone();
                if !self.cache_selected.remove(&path) {
                    self.cache_selected.insert(path.clone());
                }
                self.flash.trigger(path, now);
            }
        }
        self.sync_counter_targets(now);
    }

    pub fn select_all_visible(&mut self) {
        let now = Instant::now();
        match self.active_tab {
            ActiveTab::Targets => {
                let mut skipped_locked = 0usize;
                for &idx in &self.filtered_indices {
                    let item = &self.items[idx];
                    if item.is_locked && !self.allow_locked {
                        skipped_locked += 1;
                        continue;
                    }
                    self.selected.insert(item.target_path.clone());
                }
                if skipped_locked > 0 {
                    self.status_message = Some(format!(
                        "Selected visible targets ({skipped_locked} locked skipped)"
                    ));
                } else {
                    self.status_message = Some("Selected all visible targets".to_string());
                }
            }
            ActiveTab::Cache => {
                for bucket in &self.cache_buckets {
                    if bucket.exists && bucket.size_bytes > 0 {
                        self.cache_selected.insert(bucket.path.clone());
                    }
                }
                self.status_message = Some("Selected all non-empty cache buckets".to_string());
            }
        }
        self.sync_counter_targets(now);
    }

    /// Toggles selection for all selectable items in the active tab.
    pub fn toggle_all_visible(&mut self) {
        let now = Instant::now();
        match self.active_tab {
            ActiveTab::Targets => {
                let mut has_selectable = false;
                let mut all_selected = true;
                for &idx in &self.filtered_indices {
                    let item = &self.items[idx];
                    if item.is_locked && !self.allow_locked {
                        continue;
                    }
                    has_selectable = true;
                    if !self.selected.contains(&item.target_path) {
                        all_selected = false;
                        break;
                    }
                }

                if has_selectable && all_selected {
                    for &idx in &self.filtered_indices {
                        self.selected.remove(&self.items[idx].target_path);
                    }
                    self.status_message = Some("Selection cleared".to_string());
                } else {
                    self.select_all_visible();
                }
            }
            ActiveTab::Cache => {
                let mut has_selectable = false;
                let mut all_selected = true;
                for bucket in &self.cache_buckets {
                    if !bucket.exists || bucket.size_bytes == 0 {
                        continue;
                    }
                    has_selectable = true;
                    if !self.cache_selected.contains(&bucket.path) {
                        all_selected = false;
                        break;
                    }
                }

                if has_selectable && all_selected {
                    self.cache_selected.clear();
                    self.status_message = Some("Selection cleared".to_string());
                } else {
                    self.select_all_visible();
                }
            }
        }
        self.sync_counter_targets(now);
    }

    pub fn clear_selection(&mut self) {
        let now = Instant::now();
        match self.active_tab {
            ActiveTab::Targets => self.selected.clear(),
            ActiveTab::Cache => self.cache_selected.clear(),
        }
        self.status_message = Some("Selection cleared".to_string());
        self.sync_counter_targets(now);
    }

    pub fn select_older_than_days(&mut self, days: u64, now_secs: u64) {
        if self.active_tab != ActiveTab::Targets {
            return;
        }
        let cutoff = now_secs.saturating_sub(days.saturating_mul(86_400));
        let mut count = 0usize;
        for &idx in &self.filtered_indices {
            let item = &self.items[idx];
            if item.is_locked && !self.allow_locked {
                continue;
            }
            if matches!(item.last_modified_secs, Some(ts) if ts <= cutoff) {
                self.selected.insert(item.target_path.clone());
                count += 1;
            }
        }
        self.status_message = Some(format!("Selected {count} target(s) older than {days}d"));
        self.sync_counter_targets(Instant::now());
    }

    pub fn cycle_sort(&mut self) {
        if self.active_tab != ActiveTab::Targets {
            return;
        }
        self.sort = self.sort.next();
        self.sort_items();
        self.status_message = Some(format!("Sorted by {}", self.sort));
    }

    pub fn toggle_delete_mode(&mut self) {
        self.delete_mode = match self.delete_mode {
            CleanMode::Permanent => CleanMode::Trash,
            CleanMode::Trash => CleanMode::Permanent,
        };
        let label = match self.delete_mode {
            CleanMode::Permanent => "Permanent delete",
            CleanMode::Trash => "Move to Trash",
        };
        self.status_message = Some(format!("Mode: {label}"));
    }

    pub fn toggle_help(&mut self) {
        self.modal = match self.modal {
            TuiModal::Help => TuiModal::None,
            TuiModal::None => TuiModal::Help,
            ref other => other.clone(),
        };
    }

    pub fn active_selected_count(&self) -> usize {
        match self.active_tab {
            ActiveTab::Targets => self.selected.len(),
            ActiveTab::Cache => self.cache_selected.len(),
        }
    }

    pub fn selected_targets(&self) -> Vec<TargetInfo> {
        self.items
            .iter()
            .filter(|i| self.selected.contains(&i.target_path))
            .cloned()
            .collect()
    }

    pub fn selected_cache_buckets(&self) -> Vec<CacheBucketInfo> {
        self.cache_buckets
            .iter()
            .filter(|b| self.cache_selected.contains(&b.path))
            .cloned()
            .collect()
    }

    pub fn selected_total_bytes(&self) -> u64 {
        self.items
            .iter()
            .filter(|i| self.selected.contains(&i.target_path))
            .map(|i| i.reclaimable_bytes)
            .sum()
    }

    pub fn total_reclaimable_bytes(&self) -> u64 {
        self.items.iter().map(|i| i.reclaimable_bytes).sum()
    }

    pub fn cache_total_bytes(&self) -> u64 {
        self.cache_buckets.iter().map(|b| b.size_bytes).sum()
    }

    pub fn cache_selected_total_bytes(&self) -> u64 {
        self.cache_buckets
            .iter()
            .filter(|b| self.cache_selected.contains(&b.path))
            .map(|b| b.size_bytes)
            .sum()
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.scanning
            || self.cache_scanning
            || matches!(self.modal, TuiModal::Cleaning { .. } | TuiModal::Done(_))
            || self.total_anim.is_animating(now)
            || self.selected_anim.is_animating(now)
            || self.freed_anim.is_animating(now)
            || self.flash.any_active(now)
    }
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
    run_tui_loop(state, cwd, cancel, tx, rx)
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

    thread::spawn(move || {
        if let Ok(result) = cache::scan_caches(None, &[], &cache_langs) {
            let _ = tx.send(WorkerMsg::CacheFinished(result));
        }
    });
}

fn run_tui_loop(
    mut state: TuiState,
    cwd: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
    tx: mpsc::Sender<WorkerMsg>,
    rx: mpsc::Receiver<WorkerMsg>,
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
        });

        guard
            .terminal
            .draw(|f| {
                draw_ui(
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
                None,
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
        });

        guard
            .terminal
            .draw(|f| {
                draw_ui(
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
                Some((&scan_config, jobs)),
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
                for bucket in &mut state.cache_buckets {
                    if removed_paths.contains(&bucket.path) {
                        bucket.exists = false;
                        bucket.size_bytes = 0;
                        bucket.file_count = 0;
                    }
                }
                state.cache_selected.retain(|p| !removed_paths.contains(p));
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
                state.search_query.clear();
                state.apply_filter();
            }
            KeyCode::Enter => {
                state.search_active = false;
            }
            KeyCode::Backspace => {
                state.search_query.pop();
                state.apply_filter();
            }
            KeyCode::Char(c) => {
                state.search_query.push(c);
                state.apply_filter();
            }
            _ => {}
        }
        return;
    }

    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => state.should_quit = true,
        KeyCode::Tab => state.toggle_tab(now),
        KeyCode::Char('1') => state.switch_tab(ActiveTab::Targets, now),
        KeyCode::Char('2') => state.switch_tab(ActiveTab::Cache, now),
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
        KeyCode::Char('c') => state.cycle_kind_filter(now),
        KeyCode::Char('t') => state.toggle_delete_mode(),
        KeyCode::Char('?') => state.toggle_help(),
        KeyCode::Char('r') => {
            if !state.scanning
                && !state.cache_scanning
                && let Some((cfg, jobs)) = rescan_ctx
            {
                cancel.store(false, Ordering::Relaxed);
                state.begin_scan(now);
                spawn_scan_workers(cfg.clone(), jobs, Arc::clone(cancel), tx.clone());
            }
        }
        KeyCode::Char('/') if state.active_tab == ActiveTab::Targets => {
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
                let summary = cache::clean_caches(&cargo_home, &buckets, mode, &cancel_bg);
                for item in &summary.results {
                    let _ = tx_bg.send(WorkerMsg::CleanItem {
                        label: item.bucket.id().to_string(),
                        bytes: item.size_bytes,
                        removed: item.removed,
                        cancelled: item.cancelled,
                        error: item.error.clone(),
                    });
                }
                let _ = tx_bg.send(WorkerMsg::CleanCacheFinished(summary));
            });
        }
    }
}

fn draw_ui(
    f: &mut Frame<'_>,
    state: &TuiState,
    table_state: &mut TableState,
    cwd: Option<&Path>,
    home: Option<&Path>,
    now_secs: u64,
    now: Instant,
) {
    let area = f.area();
    let show_scan = state.active_tab == ActiveTab::Targets && state.scanning;
    let show_search = state.active_tab == ActiveTab::Targets
        && (state.search_active || !state.search_query.is_empty());

    let mut constraints = vec![Constraint::Length(2)];
    if show_scan {
        constraints.push(Constraint::Length(1));
    }
    if show_search {
        constraints.push(Constraint::Length(1));
    }
    constraints.push(Constraint::Min(4));
    constraints.push(Constraint::Length(1));
    constraints.push(Constraint::Length(1));
    constraints.push(Constraint::Length(1));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    let mut ci = 0usize;
    draw_header(f, chunks[ci], state, now);
    ci += 1;

    if show_scan {
        draw_scan_bar(f, chunks[ci], state, home, now);
        ci += 1;
    }

    if show_search {
        draw_search_bar(f, chunks[ci], state);
        ci += 1;
    }

    match state.active_tab {
        ActiveTab::Targets => {
            draw_targets_table(f, chunks[ci], state, table_state, cwd, home, now_secs, now)
        }
        ActiveTab::Cache => draw_cache_table(f, chunks[ci], state, table_state, home, now),
    }
    ci += 1;

    draw_rule(f, chunks[ci]);
    ci += 1;

    draw_detail_line(f, chunks[ci], state, now);
    ci += 1;

    draw_footer(f, chunks[ci], state);

    match &state.modal {
        TuiModal::None => {}
        TuiModal::Help => draw_help_modal(f, area, state),
        TuiModal::Confirm => draw_confirm_modal(f, area, state),
        TuiModal::Cleaning {
            completed,
            total,
            feed,
            ..
        } => draw_cleaning_modal(f, area, state, *completed, *total, feed, now),
        TuiModal::Done(summary) => draw_done_modal(f, area, summary, state.anim_tick),
    }
}

fn draw_rule(f: &mut Frame<'_>, area: Rect) {
    let rule = "─".repeat(area.width as usize);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            rule,
            Style::default().fg(Color::DarkGray),
        ))),
        area,
    );
}

fn draw_header(f: &mut Frame<'_>, area: Rect, state: &TuiState, now: Instant) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let busy =
        state.scanning || state.cache_scanning || matches!(state.modal, TuiModal::Cleaning { .. });
    let brand_dot = if busy {
        radar_frame(state.anim_tick)
    } else {
        "◆"
    };

    let targets_bytes = format_bytes(state.total_reclaimable_bytes());
    let cache_label = if state.cache_scanning {
        format!("Caches {}", spinner_frame(state.anim_tick))
    } else {
        format!("Caches {}", format_bytes(state.cache_total_bytes()))
    };

    let targets_style = if state.active_tab == ActiveTab::Targets {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let cache_style = if state.active_tab == ActiveTab::Cache {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let (mode_label, mode_color) = match state.delete_mode {
        CleanMode::Permanent => ("[Del]", Color::Red),
        CleanMode::Trash => ("[Trash]", Color::Green),
    };

    let mut spans = vec![
        Span::styled(
            format!("{brand_dot} xclean"),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!("Projects {} ({targets_bytes})", state.items.len()),
            targets_style,
        ),
        Span::styled(" │ ", Style::default().fg(Color::DarkGray)),
        Span::styled(cache_label, cache_style),
    ];

    let sel_count = state.active_selected_count();
    if sel_count > 0 {
        let animated_sel = format_bytes(state.selected_anim.value(now));
        spans.push(Span::styled("  ·  ", Style::default().fg(Color::DarkGray)));
        spans.push(Span::styled(
            format!("{sel_count} sel ({animated_sel})"),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
    }

    spans.push(Span::raw("  "));
    spans.push(Span::styled(
        mode_label,
        Style::default().fg(mode_color).add_modifier(Modifier::BOLD),
    ));

    if state.active_tab == ActiveTab::Targets
        && let Some(eco) = state.lang_filter
    {
        spans.push(Span::styled(
            format!(" · lang: {eco}"),
            Style::default()
                .fg(ecosystem_color(eco))
                .add_modifier(Modifier::BOLD),
        ));
    }

    if state.active_tab == ActiveTab::Targets && state.kind_filter != KindFilter::All {
        spans.push(Span::styled(
            format!(" · kind: {}", state.kind_filter),
            Style::default()
                .fg(if state.kind_filter == KindFilter::Build {
                    Color::Green
                } else {
                    Color::Yellow
                })
                .add_modifier(Modifier::BOLD),
        ));
    }

    if state.active_tab == ActiveTab::Targets && state.sort != SortField::Size {
        spans.push(Span::styled(
            format!(" · {}", state.sort),
            Style::default().fg(Color::Gray),
        ));
    }

    f.render_widget(Paragraph::new(Line::from(spans)), rows[0]);
    draw_rule(f, rows[1]);
}

fn draw_scan_bar(
    f: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    home: Option<&Path>,
    now: Instant,
) {
    let spin = spinner_frame(state.anim_tick);
    let shimmer = indeterminate_bar(state.anim_tick, 14);
    let found = format_bytes(state.total_anim.value(now));
    let current = state
        .scan_path
        .as_deref()
        .map(|p| display_compact_path(p, None, home))
        .unwrap_or_else(|| "starting...".to_string());

    let line = Line::from(vec![
        Span::styled(format!("{spin} "), Style::default().fg(Color::Cyan)),
        Span::styled(shimmer, Style::default().fg(Color::Cyan)),
        Span::styled(
            format!("  {found}  "),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(current, Style::default().fg(Color::DarkGray)),
    ]);
    f.render_widget(Paragraph::new(line), area);
}

fn draw_search_bar(f: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let cursor = if state.search_active { "▌" } else { "" };
    let line = Line::from(vec![
        Span::styled(
            "/ ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(&state.search_query, Style::default().fg(Color::White)),
        Span::styled(cursor, Style::default().fg(Color::Cyan)),
        Span::styled(
            format!("  ({} matches)", state.filtered_indices.len()),
            Style::default().fg(Color::DarkGray),
        ),
    ]);
    f.render_widget(Paragraph::new(line), area);
}

fn ecosystem_color(eco: Ecosystem) -> Color {
    match eco {
        Ecosystem::Rust => Color::Red,
        Ecosystem::Node => Color::Green,
        Ecosystem::Python => Color::Yellow,
        Ecosystem::Java => Color::Magenta,
        Ecosystem::Swift => Color::Cyan,
        Ecosystem::Go => Color::Cyan,
        Ecosystem::Cpp => Color::Blue,
        Ecosystem::Zig => Color::Yellow,
        Ecosystem::Flutter => Color::Blue,
        Ecosystem::Dotnet => Color::Magenta,
        Ecosystem::System => Color::Cyan,
    }
}

fn format_display_location(item: &TargetInfo, cwd: Option<&Path>, home: Option<&Path>) -> String {
    let target_for_display = if item.is_custom_target_dir {
        item.target_path.as_path()
    } else {
        item.project_path.as_path()
    };

    if let Some(base) = cwd
        && let Ok(rel) = target_for_display.strip_prefix(base)
    {
        if rel.as_os_str().is_empty() {
            return ".".to_string();
        }
        return rel.display().to_string();
    }

    display_compact_path(target_for_display, cwd, home)
}

#[allow(clippy::too_many_arguments)]
fn draw_targets_table(
    f: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    table_state: &mut TableState,
    cwd: Option<&Path>,
    home: Option<&Path>,
    now_secs: u64,
    now: Instant,
) {
    let header = Row::new(vec![
        Cell::from(""),
        Cell::from("SIZE").style(Style::default().fg(Color::DarkGray)),
        Cell::from("AGE").style(Style::default().fg(Color::DarkGray)),
        Cell::from("PROJECT").style(Style::default().fg(Color::DarkGray)),
    ])
    .height(1);

    let rows: Vec<Row<'_>> = state
        .filtered_indices
        .iter()
        .enumerate()
        .map(|(view_idx, &idx)| {
            let item = &state.items[idx];
            let is_active = view_idx == state.cursor;
            let locked_blocked = item.is_locked && !state.allow_locked;
            let is_selected = state.selected.contains(&item.target_path);
            let is_flashing = state.flash.is_active(&item.target_path, now);

            let pointer = if is_active { "› " } else { "  " };
            let (check, check_color) = if locked_blocked {
                ("[L]", Color::Red)
            } else if is_flashing {
                if is_selected {
                    ("[✓]", Color::White)
                } else {
                    ("[ ]", Color::Cyan)
                }
            } else if is_selected {
                ("[✓]", Color::Green)
            } else if is_active {
                ("[ ]", Color::Gray)
            } else {
                ("[ ]", Color::DarkGray)
            };

            let marker_cell = Cell::from(Line::from(vec![
                Span::styled(
                    pointer,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    check,
                    Style::default()
                        .fg(check_color)
                        .add_modifier(if is_selected || is_flashing {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ),
            ]));

            let size_color = if locked_blocked {
                Color::DarkGray
            } else if is_flashing {
                Color::White
            } else if item.reclaimable_bytes >= ONE_GIB {
                Color::Red
            } else if item.reclaimable_bytes >= ONE_MIB_200 {
                Color::Yellow
            } else {
                Color::Cyan
            };

            let size_cell = Cell::from(format!("{:>9}", format_bytes(item.reclaimable_bytes)))
                .style(Style::default().fg(size_color));

            let age_color = if is_active {
                Color::Gray
            } else {
                Color::DarkGray
            };
            let age_cell = Cell::from(format!(
                "{:>8}",
                format_age(item.last_modified_secs, now_secs)
            ))
            .style(Style::default().fg(age_color));

            let mut tags = Vec::new();
            if item.kind == ArtifactKind::Deps {
                tags.push("deps");
            }
            if item.is_workspace {
                tags.push("ws");
            }
            if item.is_custom_target_dir {
                tags.push("custom");
            }
            if item.is_locked {
                tags.push("locked");
            }

            let name_color = if locked_blocked {
                Color::Gray
            } else {
                Color::White
            };
            let loc = format_display_location(item, cwd, home);
            let loc_color = if is_active {
                Color::Gray
            } else {
                Color::DarkGray
            };

            let mut project_spans = vec![
                Span::styled(
                    format!("[{:^7}] ", item.ecosystem.short_label()),
                    Style::default()
                        .fg(ecosystem_color(item.ecosystem))
                        .add_modifier(if is_active || is_selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ),
                Span::styled(
                    item.project_name.clone(),
                    Style::default().fg(name_color).add_modifier(
                        if is_active || is_selected || is_flashing {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        },
                    ),
                ),
            ];
            if !tags.is_empty() {
                project_spans.push(Span::styled(
                    format!(" [{}]", tags.join(",")),
                    Style::default().fg(if item.is_locked {
                        Color::Red
                    } else {
                        Color::Yellow
                    }),
                ));
            }
            project_spans.push(Span::styled(
                format!("  {loc}"),
                Style::default().fg(loc_color),
            ));

            let row_style = if is_active {
                Style::default().bg(HIGHLIGHT_BG)
            } else {
                Style::default()
            };

            Row::new(vec![
                marker_cell,
                size_cell,
                age_cell,
                Cell::from(Line::from(project_spans)),
            ])
            .style(row_style)
        })
        .collect();

    if rows.is_empty() && !state.scanning {
        let msg = if state.search_query.is_empty()
            && state.lang_filter.is_none()
            && state.kind_filter == KindFilter::All
        {
            "No project build artifacts found. Press Tab for Caches or r to rescan."
        } else if !state.search_query.is_empty() {
            "No matching projects. Press Esc to clear filter."
        } else if state.kind_filter != KindFilter::All {
            "No projects for this filter. Press c (kind) or l (lang) to cycle."
        } else {
            "No projects for this language. Press l to cycle language filter."
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                msg,
                Style::default().fg(Color::DarkGray),
            ))),
            area,
        );
        return;
    }

    let table = Table::new(
        rows,
        [
            Constraint::Length(6),
            Constraint::Length(10),
            Constraint::Length(9),
            Constraint::Min(20),
        ],
    )
    .header(header)
    .column_spacing(1);

    f.render_stateful_widget(table, area, table_state);
}

fn draw_cache_table(
    f: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    table_state: &mut TableState,
    _home: Option<&Path>,
    now: Instant,
) {
    if state.cache_scanning {
        let line = Line::from(vec![
            Span::styled(
                format!("{} ", spinner_frame(state.anim_tick)),
                Style::default().fg(Color::Cyan),
            ),
            Span::styled(
                indeterminate_bar(state.anim_tick, 18),
                Style::default().fg(Color::Cyan),
            ),
            Span::styled(
                "  Inspecting global developer caches...",
                Style::default().fg(Color::Gray),
            ),
        ]);
        f.render_widget(Paragraph::new(line), area);
        return;
    }

    let header = Row::new(vec![
        Cell::from(""),
        Cell::from("SIZE").style(Style::default().fg(Color::DarkGray)),
        Cell::from("FILES").style(Style::default().fg(Color::DarkGray)),
        Cell::from("BUCKET").style(Style::default().fg(Color::DarkGray)),
    ])
    .height(1);

    let rows: Vec<Row<'_>> = state
        .cache_buckets
        .iter()
        .enumerate()
        .map(|(idx, bucket)| {
            let is_active = idx == state.cache_cursor;
            let is_selected = state.cache_selected.contains(&bucket.path);
            let is_flashing = state.flash.is_active(&bucket.path, now);
            let empty = !bucket.exists || bucket.size_bytes == 0;

            let pointer = if is_active { "› " } else { "  " };
            let (check, check_color) = if empty {
                ("[-]", Color::DarkGray)
            } else if is_flashing {
                if is_selected {
                    ("[✓]", Color::White)
                } else {
                    ("[ ]", Color::Cyan)
                }
            } else if is_selected {
                ("[✓]", Color::Green)
            } else if is_active {
                ("[ ]", Color::Gray)
            } else {
                ("[ ]", Color::DarkGray)
            };

            let size_text = if empty {
                "-".to_string()
            } else {
                format_bytes(bucket.size_bytes)
            };
            let size_color = if empty {
                Color::DarkGray
            } else if bucket.size_bytes >= ONE_GIB {
                Color::Red
            } else if bucket.size_bytes >= ONE_MIB_200 {
                Color::Yellow
            } else {
                Color::Cyan
            };

            let row_style = if is_active {
                Style::default().bg(HIGHLIGHT_BG)
            } else {
                Style::default()
            };

            Row::new(vec![
                Cell::from(Line::from(vec![
                    Span::styled(
                        pointer,
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(check, Style::default().fg(check_color)),
                ])),
                Cell::from(format!("{size_text:>9}")).style(Style::default().fg(size_color)),
                Cell::from(format!("{:>8}", bucket.file_count)).style(Style::default().fg(
                    if is_active {
                        Color::Gray
                    } else {
                        Color::DarkGray
                    },
                )),
                Cell::from(Line::from(vec![
                    Span::styled(
                        format!("[{:^6}] ", bucket.ecosystem.short_label()),
                        Style::default()
                            .fg(if empty {
                                Color::DarkGray
                            } else {
                                ecosystem_color(bucket.ecosystem)
                            })
                            .add_modifier(if is_active || is_selected {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                    ),
                    Span::styled(
                        bucket.id,
                        Style::default()
                            .fg(if empty { Color::DarkGray } else { Color::White })
                            .add_modifier(if is_active || is_selected {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                    ),
                    Span::styled(
                        format!("  {}", bucket.label),
                        Style::default().fg(if is_active {
                            Color::Gray
                        } else {
                            Color::DarkGray
                        }),
                    ),
                ])),
            ])
            .style(row_style)
        })
        .collect();

    if rows.is_empty() {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "No non-empty global developer caches found. Press r to rescan.",
                Style::default().fg(Color::DarkGray),
            ))),
            area,
        );
        return;
    }

    let table = Table::new(
        rows,
        [
            Constraint::Length(6),
            Constraint::Length(10),
            Constraint::Length(9),
            Constraint::Min(20),
        ],
    )
    .header(header)
    .column_spacing(1);

    f.render_stateful_widget(table, area, table_state);
}

fn draw_detail_line(f: &mut Frame<'_>, area: Rect, state: &TuiState, _now: Instant) {
    let line = if let Some(msg) = &state.status_message {
        Line::from(Span::styled(
            msg.as_str(),
            Style::default().fg(Color::Yellow),
        ))
    } else if state.active_tab == ActiveTab::Cache {
        let text = if let Some(bucket) = state.current_cache_bucket() {
            format!(
                "{} · {}",
                bucket.ecosystem.short_label(),
                bucket.path.display()
            )
        } else {
            "Global caches across Cargo, Node, Python, Java, Go, and Xcode".to_string()
        };
        Line::from(Span::styled(text, Style::default().fg(Color::DarkGray)))
    } else if let Some(item) = state.current_item() {
        let detail = if item.ecosystem == Ecosystem::Rust {
            format!(
                "debug {} · release {} · inc {}",
                format_bytes(item.breakdown.debug_bytes),
                format_bytes(item.breakdown.release_bytes),
                format_bytes(item.breakdown.incremental_bytes),
            )
        } else {
            format!(
                "artifacts: {} · {} files",
                item.artifact_summary, item.file_count
            )
        };
        let mut spans = vec![Span::styled(detail, Style::default().fg(Color::DarkGray))];
        if item.is_locked {
            spans.push(Span::styled(
                " · LOCKED",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ));
        } else if let Some(ms) = state.scan_elapsed_ms {
            spans.push(Span::styled(
                format!(" · scanned in {}", format_duration_ms(ms)),
                Style::default().fg(Color::DarkGray),
            ));
        }
        Line::from(spans)
    } else if state.scanning {
        Line::from(Span::styled(
            "Streaming projects as they are discovered...",
            Style::default().fg(Color::DarkGray),
        ))
    } else {
        Line::from(Span::styled(
            "Press r to rescan or Tab to inspect Caches.",
            Style::default().fg(Color::DarkGray),
        ))
    };

    f.render_widget(Paragraph::new(line), area);
}

fn draw_footer(f: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let line = if state.search_active {
        Line::from(vec![
            key_span("Type"),
            label_span(" filter  "),
            key_span("Enter"),
            label_span(" apply  "),
            key_span("Esc"),
            label_span(" clear"),
        ])
    } else {
        Line::from(vec![
            key_span("Tab"),
            label_span(" switch  "),
            key_span("l"),
            label_span(" lang  "),
            key_span("c"),
            label_span(" kind  "),
            key_span("Space"),
            label_span(" select  "),
            key_span("a"),
            label_span(" all  "),
            key_span("t"),
            label_span(" mode  "),
            key_span("Enter"),
            label_span(" clean  "),
            key_span("?"),
            label_span(" help  "),
            key_span("q"),
            label_span(" quit"),
        ])
    };

    f.render_widget(Paragraph::new(line), area);
}

fn key_span(label: &'static str) -> Span<'static> {
    Span::styled(
        label,
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )
}

fn label_span(text: &'static str) -> Span<'static> {
    Span::styled(text, Style::default().fg(Color::Gray))
}

fn draw_help_modal(f: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let popup = centered_fixed_rect(58, 17, area);
    f.render_widget(Clear, popup);

    let mut lines = vec![
        Line::from(vec![
            key_span("  Tab / 1 2 "),
            label_span("Switch Projects / Caches"),
        ]),
        Line::from(vec![
            key_span("  ↑/↓ j/k   "),
            label_span("Move cursor (PgUp/PgDn jump 10)"),
        ]),
        Line::from(vec![
            key_span("  Space     "),
            label_span("Toggle selected item"),
        ]),
        Line::from(vec![
            key_span("  a / n     "),
            label_span("Toggle all visible / clear all"),
        ]),
        Line::from(vec![
            key_span("  o         "),
            label_span("Select projects older than 7 days"),
        ]),
        Line::from(vec![
            key_span("  l         "),
            label_span("Cycle language filter (Projects)"),
        ]),
        Line::from(vec![
            key_span("  c         "),
            label_span("Cycle kind filter (all / build / deps)"),
        ]),
        Line::from(vec![
            key_span("  /         "),
            label_span("Live search filter (Projects)"),
        ]),
        Line::from(vec![
            key_span("  s         "),
            label_span("Cycle sort (size / age / name / files)"),
        ]),
        Line::from(vec![
            key_span("  t         "),
            label_span("Switch Trash / Permanent delete"),
        ]),
        Line::from(vec![
            key_span("  r         "),
            label_span("Rescan projects and caches"),
        ]),
        Line::from(vec![
            key_span("  Enter     "),
            label_span("Confirm & clean selected items"),
        ]),
    ];

    if state.active_tab == ActiveTab::Targets
        && let Some(item) = state.current_item()
    {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!(
                "  [{}] {}  ({} files)",
                item.ecosystem.short_label(),
                item.project_name,
                item.file_count
            ),
            Style::default().fg(Color::White),
        )));
        let detail = if item.ecosystem == Ecosystem::Rust {
            format!(
                "  doc {} · other {}",
                format_bytes(item.breakdown.doc_bytes),
                format_bytes(item.breakdown.other_bytes)
            )
        } else {
            format!("  artifacts: {}", item.artifact_summary)
        };
        lines.push(Line::from(Span::styled(
            detail,
            Style::default().fg(Color::DarkGray),
        )));
    }

    let block = Block::default()
        .title(" Help (Esc / ? to close) ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Cyan));

    f.render_widget(Paragraph::new(lines).block(block), popup);
}

fn draw_confirm_modal(f: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let popup = centered_fixed_rect(54, 7, area);
    f.render_widget(Clear, popup);

    let (action_label, color) = match state.delete_mode {
        CleanMode::Trash => ("MOVE TO TRASH", Color::Green),
        CleanMode::Permanent => ("PERMANENTLY DELETE", Color::Red),
    };

    let (count, bytes, noun) = match state.active_tab {
        ActiveTab::Targets => (
            state.selected.len(),
            state.selected_total_bytes(),
            "project(s)",
        ),
        ActiveTab::Cache => (
            state.cache_selected.len(),
            state.cache_selected_total_bytes(),
            "cache bucket(s)",
        ),
    };

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("About to "),
            Span::styled(
                action_label,
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(" {count} {noun}")),
        ]),
        Line::from(vec![
            Span::styled(
                format!("Reclaimable: {}", format_bytes(bytes)),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            if state.active_tab == ActiveTab::Targets {
                Span::styled(
                    format!("  ·  profile: {}", state.profile),
                    Style::default().fg(Color::Gray),
                )
            } else {
                Span::raw("")
            },
        ]),
        Line::from(""),
        Line::from(vec![
            key_span("Enter/y"),
            label_span(" confirm   "),
            key_span("Esc/n"),
            label_span(" cancel"),
        ]),
    ];

    let block = Block::default()
        .title(" Confirm ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(color));

    f.render_widget(
        Paragraph::new(lines)
            .block(block)
            .alignment(Alignment::Center),
        popup,
    );
}

fn draw_cleaning_modal(
    f: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    completed: usize,
    total: usize,
    feed: &[CleanFeedEntry],
    now: Instant,
) {
    let feed_rows = feed.len().min(6);
    let height = (6 + feed_rows).clamp(8, 12) as u16;
    let popup = centered_fixed_rect(60, height, area);
    f.render_widget(Clear, popup);

    let block = Block::default()
        .title(format!(" {} Cleaning... ", spinner_frame(state.anim_tick)))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Cyan));

    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let ratio = if total == 0 {
        1.0
    } else {
        (completed as f64 / total as f64).clamp(0.0, 1.0)
    };
    let bar_w = inner.width.saturating_sub(20).clamp(10, 34) as usize;
    let bar = smooth_progress_bar(ratio, bar_w);
    let freed_str = format_bytes(state.freed_anim.value(now));

    let mut lines = vec![
        Line::from(vec![
            Span::styled(bar, Style::default().fg(Color::Cyan)),
            Span::styled(
                format!("  {completed}/{total}  "),
                Style::default().fg(Color::White),
            ),
            Span::styled(
                freed_str,
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
    ];

    // Show finished items first (most recent) plus active items up to 6 lines.
    let mut shown = 0usize;
    for entry in feed
        .iter()
        .filter(|e| e.status == CleanFeedStatus::Cleaning)
    {
        if shown >= 6 {
            break;
        }
        lines.push(Line::from(vec![
            Span::styled(
                format!("  {} ", spinner_frame(state.anim_tick)),
                Style::default().fg(Color::Cyan),
            ),
            Span::styled(&entry.label, Style::default().fg(Color::White)),
            Span::styled(
                format!("  {}", format_bytes(entry.bytes)),
                Style::default().fg(Color::DarkGray),
            ),
        ]));
        shown += 1;
    }

    for entry in feed
        .iter()
        .rev()
        .filter(|e| e.status != CleanFeedStatus::Cleaning)
    {
        if shown >= 6 {
            break;
        }
        let (glyph, color) = match entry.status {
            CleanFeedStatus::Done => ("✓", Color::Green),
            CleanFeedStatus::Failed => ("✗", Color::Red),
            CleanFeedStatus::Cancelled => ("○", Color::DarkGray),
            CleanFeedStatus::Cleaning => ("⠋", Color::Cyan),
        };
        lines.push(Line::from(vec![
            Span::styled(format!("  {glyph} "), Style::default().fg(color)),
            Span::styled(&entry.label, Style::default().fg(Color::Gray)),
            Span::styled(
                format!("  {}", format_bytes(entry.bytes)),
                Style::default().fg(Color::DarkGray),
            ),
        ]));
        shown += 1;
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Esc to cancel remaining items",
        Style::default().fg(Color::DarkGray),
    )));

    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_done_modal(f: &mut Frame<'_>, area: Rect, summary: &DoneSummary, tick: u64) {
    let popup = centered_fixed_rect(54, 8, area);
    f.render_widget(Clear, popup);

    let title_color = if summary.failed_count > 0 || summary.cancelled_count > 0 {
        Color::Yellow
    } else {
        Color::Green
    };

    let verb = match summary.mode {
        CleanMode::Permanent => "Cleaned",
        CleanMode::Trash => "Moved to Trash",
    };
    let sparkle = sparkle_frame(tick / 2);

    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(
                format!("{sparkle} "),
                Style::default()
                    .fg(title_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("Freed {}", format_bytes(summary.freed_bytes)),
                Style::default()
                    .fg(title_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(format!(
            "{verb} {} {} in {}",
            summary.cleaned_count,
            summary.label,
            format_duration_ms(summary.elapsed_ms)
        )),
    ];

    if summary.failed_count > 0 || summary.cancelled_count > 0 {
        lines.push(Line::from(Span::styled(
            format!(
                "Failed: {}  ·  Cancelled: {}",
                summary.failed_count, summary.cancelled_count
            ),
            Style::default().fg(Color::Yellow),
        )));
    } else {
        lines.push(Line::from(""));
    }

    lines.push(Line::from(vec![
        key_span("Enter"),
        label_span(" continue   "),
        key_span("q"),
        label_span(" quit"),
    ]));

    let block = Block::default()
        .title(" Done ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(title_color));

    f.render_widget(
        Paragraph::new(lines)
            .block(block)
            .alignment(Alignment::Center),
        popup,
    );
}

fn centered_fixed_rect(max_width: u16, height: u16, area: Rect) -> Rect {
    let w = max_width.min(area.width.saturating_sub(2)).max(1);
    let h = height.min(area.height.saturating_sub(2)).max(1);
    let x = area.x + (area.width.saturating_sub(w)) / 2;
    let y = area.y + (area.height.saturating_sub(h)) / 2;
    Rect::new(x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::CacheBucket;
    use crate::scanner::ProfileBreakdown;

    fn sample_item_eco(
        eco: Ecosystem,
        name: &str,
        bytes: u64,
        age_secs: u64,
        locked: bool,
    ) -> TargetInfo {
        let target_path = PathBuf::from(format!("/work/{name}/target"));
        TargetInfo {
            ecosystem: eco,
            kind: ArtifactKind::Build,
            target_path: target_path.clone(),
            artifact_paths: vec![target_path],
            artifact_summary: "target".to_string(),
            project_path: PathBuf::from(format!("/work/{name}")),
            project_name: name.to_string(),
            is_workspace: false,
            is_custom_target_dir: false,
            is_locked: locked,
            size_bytes: bytes,
            reclaimable_bytes: bytes,
            file_count: 10,
            last_modified_secs: Some(age_secs),
            breakdown: ProfileBreakdown::default(),
        }
    }

    fn sample_item(name: &str, bytes: u64, age_secs: u64, locked: bool) -> TargetInfo {
        sample_item_eco(Ecosystem::Rust, name, bytes, age_secs, locked)
    }

    fn default_opts() -> TuiOptions {
        TuiOptions {
            sort: SortField::Size,
            delete_mode: CleanMode::Permanent,
            profile: CleanProfile::All,
            allow_locked: false,
            locked_skipped_count: 0,
            protected_skipped_count: 0,
            kept_recent_count: 0,
        }
    }

    #[test]
    fn tui_state_selection_navigation_and_locked_guard() {
        let now = 10_000_000;
        let items = vec![
            sample_item("alpha", 500, now - 10 * 86_400, false),
            sample_item("beta", 900, now - 100, true),
            sample_item("gamma", 200, now - 20 * 86_400, false),
        ];

        let mut state = TuiState::new(items, default_opts());

        assert_eq!(state.current_item().unwrap().project_name, "beta");
        state.toggle_current();
        assert!(state.selected.is_empty());

        state.move_down();
        assert_eq!(state.current_item().unwrap().project_name, "alpha");
        state.toggle_current();
        assert_eq!(state.selected.len(), 1);
        assert_eq!(state.selected_total_bytes(), 500);

        state.toggle_all_visible();
        assert_eq!(state.selected.len(), 2);

        state.toggle_all_visible();
        assert!(state.selected.is_empty());

        state.select_older_than_days(7, now);
        assert_eq!(state.selected.len(), 2);
    }

    #[test]
    fn tui_state_filter_sort_mode_and_help_toggle() {
        let items = vec![
            sample_item("zeta", 100, 300, false),
            sample_item("alpha", 500, 100, false),
        ];
        let mut state = TuiState::new(items, default_opts());

        state.search_query = "zet".to_string();
        state.apply_filter();
        assert_eq!(state.filtered_indices.len(), 1);
        assert_eq!(state.current_item().unwrap().project_name, "zeta");

        state.search_query.clear();
        state.apply_filter();
        state.cycle_sort();
        assert_eq!(state.sort, SortField::Age);
        assert_eq!(state.current_item().unwrap().project_name, "alpha");

        state.toggle_delete_mode();
        assert_eq!(state.delete_mode, CleanMode::Trash);

        state.toggle_help();
        assert!(matches!(state.modal, TuiModal::Help));
        state.toggle_help();
        assert!(matches!(state.modal, TuiModal::None));
    }

    #[test]
    fn tui_state_streams_targets_and_manages_cache_tab() {
        let t0 = Instant::now();
        let mut state = TuiState::new(Vec::new(), default_opts());
        state.begin_scan(t0);
        assert!(state.scanning);
        assert!(state.is_animating(t0));

        let a = sample_item("alpha", 1024, 100, false);
        let b = sample_item("beta", 2048, 200, false);
        state.push_streamed_target(a.clone(), t0);
        state.push_streamed_target(a.clone(), t0); // deduplicated
        state.push_streamed_target(b.clone(), t0);
        assert_eq!(state.items.len(), 2);
        assert_eq!(state.current_item().unwrap().project_name, "beta");

        state.finish_scan(
            ScanResult {
                targets: vec![b, a],
                warnings: Vec::new(),
                filtered_out_count: 0,
                locked_skipped_count: 0,
                protected_skipped_count: 0,
                kept_recent_count: 0,
                total_size_bytes: 3072,
                total_reclaimable_bytes: 3072,
                cancelled: false,
                elapsed_ms: 42,
            },
            t0,
        );
        assert!(!state.scanning);
        assert_eq!(state.scan_elapsed_ms, Some(42));

        // Cache tab workflow (empty buckets are filtered out automatically).
        state.finish_cache_scan(
            CacheScanResult {
                cargo_home: PathBuf::from("/fake/.cargo"),
                buckets: vec![
                    CacheBucketInfo {
                        ecosystem: Ecosystem::Rust,
                        bucket: CacheBucket::CargoRegistryCache,
                        id: CacheBucket::CargoRegistryCache.id(),
                        label: CacheBucket::CargoRegistryCache.label(),
                        path: PathBuf::from("/fake/.cargo/registry/cache"),
                        exists: true,
                        size_bytes: 4096,
                        file_count: 10,
                    },
                    CacheBucketInfo {
                        ecosystem: Ecosystem::Rust,
                        bucket: CacheBucket::CargoGitDb,
                        id: CacheBucket::CargoGitDb.id(),
                        label: CacheBucket::CargoGitDb.label(),
                        path: PathBuf::from("/fake/.cargo/git/db"),
                        exists: false,
                        size_bytes: 0,
                        file_count: 0,
                    },
                ],
                total_size_bytes: 4096,
                elapsed_ms: 5,
            },
            t0,
        );
        assert_eq!(state.cache_buckets.len(), 1);
        state.switch_tab(ActiveTab::Cache, t0);
        state.toggle_current_at(t0);
        assert_eq!(state.cache_selected.len(), 1);
        assert_eq!(state.cache_selected_total_bytes(), 4096);
        assert!(state.flash.any_active(t0));
    }

    #[test]
    fn tui_state_cycle_lang_filter() {
        let now = Instant::now();
        let items = vec![
            sample_item_eco(Ecosystem::Node, "web", 300, 100, false),
            sample_item_eco(Ecosystem::Rust, "api", 500, 200, false),
            sample_item_eco(Ecosystem::Python, "ml", 400, 300, false),
        ];
        let mut state = TuiState::new(items, default_opts());
        assert_eq!(state.lang_filter, None);
        assert_eq!(state.filtered_indices.len(), 3);

        state.cycle_lang_filter(now);
        assert_eq!(state.lang_filter, Some(Ecosystem::Rust));
        assert_eq!(state.filtered_indices.len(), 1);
        assert_eq!(state.current_item().unwrap().project_name, "api");

        state.cycle_lang_filter(now);
        assert_eq!(state.lang_filter, Some(Ecosystem::Node));
        assert_eq!(state.current_item().unwrap().project_name, "web");

        state.cycle_lang_filter(now);
        assert_eq!(state.lang_filter, Some(Ecosystem::Python));
        assert_eq!(state.current_item().unwrap().project_name, "ml");

        state.cycle_lang_filter(now);
        assert_eq!(state.lang_filter, None);
        assert_eq!(state.filtered_indices.len(), 3);
    }

    #[test]
    fn tui_state_cycle_kind_filter() {
        let now = Instant::now();
        let build_item = sample_item_eco(Ecosystem::Node, "web-build", 200, 100, false);
        let mut deps_item = sample_item_eco(Ecosystem::Node, "web-deps", 500, 100, false);
        deps_item.kind = ArtifactKind::Deps;

        let mut state = TuiState::new(vec![build_item, deps_item], default_opts());
        assert_eq!(state.kind_filter, KindFilter::All);
        assert_eq!(state.filtered_indices.len(), 2);

        state.cycle_kind_filter(now);
        assert_eq!(state.kind_filter, KindFilter::Build);
        assert_eq!(state.filtered_indices.len(), 1);
        assert_eq!(state.current_item().unwrap().project_name, "web-build");

        state.cycle_kind_filter(now);
        assert_eq!(state.kind_filter, KindFilter::Deps);
        assert_eq!(state.filtered_indices.len(), 1);
        assert_eq!(state.current_item().unwrap().project_name, "web-deps");

        state.cycle_kind_filter(now);
        assert_eq!(state.kind_filter, KindFilter::All);
        assert_eq!(state.filtered_indices.len(), 2);
    }
}
