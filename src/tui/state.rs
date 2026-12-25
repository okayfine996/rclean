use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use crate::anim::{AnimatedValue, FlashTimer};
use crate::apps::{AppCategory, AppCleanSummary, AppCleanerId, AppCleanerInfo, AppScanResult};
use crate::cache::{CacheBucketInfo, CacheCleanSummary, CacheScanResult};
use crate::cleaner::{CleanImpact, CleanMode, CleanSummary};
use crate::cli::{CleanProfile, KindFilter, SortField};
use crate::ecosystem::{ArtifactKind, Ecosystem};
use crate::scanner::{self, ScanResult, TargetInfo};

/// Active view tab inside the unified TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Targets,
    Cache,
    Apps,
}

impl ActiveTab {
    pub fn next(self) -> Self {
        match self {
            Self::Targets => Self::Cache,
            Self::Cache => Self::Apps,
            Self::Apps => Self::Targets,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Targets => Self::Apps,
            Self::Cache => Self::Targets,
            Self::Apps => Self::Cache,
        }
    }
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

impl From<AppCleanSummary> for DoneSummary {
    fn from(s: AppCleanSummary) -> Self {
        Self {
            mode: s.mode,
            label: "app(s)",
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
    Inspect,
    Confirm,
    Cleaning {
        completed: usize,
        total: usize,
        freed_bytes: u64,
        feed: Vec<CleanFeedEntry>,
    },
    Done(DoneSummary),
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
    pub apps_items: Vec<AppCleanerInfo>,
    pub apps_filtered_indices: Vec<usize>,
    pub apps_selected: HashSet<AppCleanerId>,
    pub apps_cursor: usize,
    pub apps_scanning: bool,
    pub apps_category_filter: Option<AppCategory>,
    pub apps_search_query: String,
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
            apps_items: Vec::new(),
            apps_filtered_indices: Vec::new(),
            apps_selected: HashSet::new(),
            apps_cursor: 0,
            apps_scanning: false,
            apps_category_filter: None,
            apps_search_query: String::new(),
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

    /// Returns the search query belonging to the active tab.
    pub fn active_search_query(&self) -> &str {
        match self.active_tab {
            ActiveTab::Targets => &self.search_query,
            ActiveTab::Apps => &self.apps_search_query,
            ActiveTab::Cache => "",
        }
    }

    /// Returns `true` if the active tab has any search query or category/lang/kind filter applied.
    pub fn has_active_filter(&self) -> bool {
        match self.active_tab {
            ActiveTab::Targets => {
                !self.search_query.is_empty()
                    || self.lang_filter.is_some()
                    || self.kind_filter != KindFilter::All
            }
            ActiveTab::Apps => {
                !self.apps_search_query.is_empty() || self.apps_category_filter.is_some()
            }
            ActiveTab::Cache => false,
        }
    }

    /// Clears filters belonging to the active tab and re-applies filtering.
    pub fn clear_active_filter(&mut self, now: Instant) {
        match self.active_tab {
            ActiveTab::Targets => {
                self.search_query.clear();
                self.lang_filter = None;
                self.kind_filter = KindFilter::All;
                self.apply_filter();
            }
            ActiveTab::Apps => {
                self.apps_search_query.clear();
                self.apps_category_filter = None;
                self.apply_apps_filter();
            }
            ActiveTab::Cache => return,
        }
        self.sync_counter_targets(now);
        self.status_message = Some("Filters cleared".to_string());
    }

    pub fn begin_scan(&mut self, now: Instant) {
        self.scanning = true;
        self.cache_scanning = true;
        self.apps_scanning = true;
        self.scan_path = None;
        self.scan_elapsed_ms = None;
        self.items.clear();
        self.selected.clear();
        self.filtered_indices.clear();
        self.cursor = 0;
        self.cache_buckets.clear();
        self.cache_selected.clear();
        self.cache_cursor = 0;
        self.apps_items.clear();
        self.apps_filtered_indices.clear();
        self.apps_selected.clear();
        self.apps_cursor = 0;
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

    pub fn finish_apps_scan(&mut self, res: AppScanResult, now: Instant) {
        self.apps_scanning = false;
        self.apps_items = res
            .items
            .into_iter()
            .filter(|i| i.exists && i.size_bytes > 0)
            .collect();
        self.apps_selected
            .retain(|id| self.apps_items.iter().any(|i| i.id == *id));
        self.apply_apps_filter();
        self.sync_counter_targets(now);
    }

    pub fn sync_counter_targets(&mut self, now: Instant) {
        let total = match self.active_tab {
            ActiveTab::Targets => self.total_reclaimable_bytes(),
            ActiveTab::Cache => self.cache_total_bytes(),
            ActiveTab::Apps => self.apps_total_bytes(),
        };
        let selected = match self.active_tab {
            ActiveTab::Targets => self.selected_total_bytes(),
            ActiveTab::Cache => self.cache_selected_total_bytes(),
            ActiveTab::Apps => self.apps_selected_total_bytes(),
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
        self.switch_tab(self.active_tab.next(), now);
    }

    pub fn prev_tab(&mut self, now: Instant) {
        self.switch_tab(self.active_tab.prev(), now);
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

    pub fn present_app_categories(&self) -> Vec<AppCategory> {
        let mut cats: Vec<AppCategory> = self.apps_items.iter().map(|i| i.category).collect();
        cats.sort();
        cats.dedup();
        cats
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

    pub fn cycle_app_category_filter(&mut self, now: Instant) {
        if self.active_tab != ActiveTab::Apps {
            return;
        }
        let present = self.present_app_categories();
        if present.is_empty() {
            self.apps_category_filter = None;
            return;
        }
        self.apps_category_filter = match self.apps_category_filter {
            None => Some(present[0]),
            Some(current) => match present.iter().position(|&c| c == current) {
                Some(idx) if idx + 1 < present.len() => Some(present[idx + 1]),
                _ => None,
            },
        };
        self.apply_apps_filter();
        self.sync_counter_targets(now);
        self.status_message = Some(match self.apps_category_filter {
            Some(cat) => format!("Category filter: {cat}"),
            None => "Category filter: all".to_string(),
        });
    }

    pub fn apply_apps_filter(&mut self) {
        let query = self.apps_search_query.trim().to_ascii_lowercase();
        let cat_filter = self.apps_category_filter;
        self.apps_filtered_indices = self
            .apps_items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if let Some(cat) = cat_filter
                    && item.category != cat
                {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                item.name.to_ascii_lowercase().contains(&query)
                    || item.slug.contains(&query)
                    || item.category.short_label().contains(&query)
                    || item.description.to_ascii_lowercase().contains(&query)
                    || item.detail.to_ascii_lowercase().contains(&query)
            })
            .map(|(idx, _)| idx)
            .collect();

        if self.apps_filtered_indices.is_empty() {
            self.apps_cursor = 0;
        } else if self.apps_cursor >= self.apps_filtered_indices.len() {
            self.apps_cursor = self.apps_filtered_indices.len() - 1;
        }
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

    pub fn current_app_item(&self) -> Option<&AppCleanerInfo> {
        let idx = *self.apps_filtered_indices.get(self.apps_cursor)?;
        self.apps_items.get(idx)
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
            ActiveTab::Apps => {
                if self.apps_cursor > 0 {
                    self.apps_cursor -= 1;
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
            ActiveTab::Apps => {
                if self.apps_cursor + 1 < self.apps_filtered_indices.len() {
                    self.apps_cursor += 1;
                }
            }
        }
    }

    pub fn page_up(&mut self, step: usize) {
        match self.active_tab {
            ActiveTab::Targets => self.cursor = self.cursor.saturating_sub(step),
            ActiveTab::Cache => self.cache_cursor = self.cache_cursor.saturating_sub(step),
            ActiveTab::Apps => self.apps_cursor = self.apps_cursor.saturating_sub(step),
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
            ActiveTab::Apps => {
                if self.apps_filtered_indices.is_empty() {
                    self.apps_cursor = 0;
                } else {
                    self.apps_cursor =
                        (self.apps_cursor + step).min(self.apps_filtered_indices.len() - 1);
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
            ActiveTab::Apps => {
                let Some(&idx) = self.apps_filtered_indices.get(self.apps_cursor) else {
                    return;
                };
                let item = &self.apps_items[idx];
                if !item.exists || item.size_bytes == 0 {
                    self.status_message = Some("Software cache is empty".to_string());
                    return;
                }
                self.status_message = None;
                let id = item.id;
                let flash_key = item.paths.first().cloned().unwrap_or_default();
                if !self.apps_selected.remove(&id) {
                    self.apps_selected.insert(id);
                }
                if !flash_key.as_os_str().is_empty() {
                    self.flash.trigger(flash_key, now);
                }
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
            ActiveTab::Apps => {
                let mut skipped_redl = 0usize;
                let mut skipped_review = 0usize;
                for &idx in &self.apps_filtered_indices {
                    let item = &self.apps_items[idx];
                    if !item.exists || item.size_bytes == 0 {
                        continue;
                    }
                    match item.impact {
                        CleanImpact::Safe => {
                            self.apps_selected.insert(item.id);
                        }
                        CleanImpact::Redownload => skipped_redl += 1,
                        CleanImpact::Review => skipped_review += 1,
                    }
                }
                if skipped_redl > 0 || skipped_review > 0 {
                    let mut parts = Vec::new();
                    if skipped_redl > 0 {
                        parts.push(format!("{skipped_redl} re-dl"));
                    }
                    if skipped_review > 0 {
                        parts.push(format!("{skipped_review} review"));
                    }
                    self.status_message = Some(format!(
                        "Selected safe apps ({} skipped — Space to select, i to inspect)",
                        parts.join(", ")
                    ));
                } else {
                    self.status_message = Some("Selected all visible safe apps".to_string());
                }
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
            ActiveTab::Apps => {
                let mut has_selectable = false;
                let mut all_selected = true;
                for &idx in &self.apps_filtered_indices {
                    let item = &self.apps_items[idx];
                    if !item.exists || item.size_bytes == 0 || item.impact != CleanImpact::Safe {
                        continue;
                    }
                    has_selectable = true;
                    if !self.apps_selected.contains(&item.id) {
                        all_selected = false;
                        break;
                    }
                }

                if has_selectable && all_selected {
                    for &idx in &self.apps_filtered_indices {
                        self.apps_selected.remove(&self.apps_items[idx].id);
                    }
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
            ActiveTab::Apps => self.apps_selected.clear(),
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

    pub fn toggle_inspect(&mut self) {
        match self.modal {
            TuiModal::Inspect => {
                self.modal = TuiModal::None;
            }
            TuiModal::None => {
                let has_item = match self.active_tab {
                    ActiveTab::Targets => self.current_item().is_some(),
                    ActiveTab::Cache => self.current_cache_bucket().is_some(),
                    ActiveTab::Apps => self.current_app_item().is_some(),
                };
                if has_item {
                    self.modal = TuiModal::Inspect;
                }
            }
            _ => {}
        }
    }

    pub fn active_selected_count(&self) -> usize {
        match self.active_tab {
            ActiveTab::Targets => self.selected.len(),
            ActiveTab::Cache => self.cache_selected.len(),
            ActiveTab::Apps => self.apps_selected.len(),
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

    pub fn selected_apps(&self) -> Vec<AppCleanerInfo> {
        self.apps_items
            .iter()
            .filter(|i| self.apps_selected.contains(&i.id))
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

    pub fn apps_total_bytes(&self) -> u64 {
        self.apps_items.iter().map(|i| i.size_bytes).sum()
    }

    pub fn apps_selected_total_bytes(&self) -> u64 {
        self.apps_items
            .iter()
            .filter(|i| self.apps_selected.contains(&i.id))
            .map(|i| i.size_bytes)
            .sum()
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.scanning
            || self.cache_scanning
            || self.apps_scanning
            || matches!(self.modal, TuiModal::Cleaning { .. } | TuiModal::Done(_))
            || self.total_anim.is_animating(now)
            || self.selected_anim.is_animating(now)
            || self.freed_anim.is_animating(now)
            || self.flash.any_active(now)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::cli::CacheBucket;
    use crate::scanner::ProfileBreakdown;

    pub(super) fn sample_item_eco(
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
            impact: CleanImpact::Safe,
            impact_note: "Auto-rebuilt locally",
            preserved_note: "Preserves source files",
            target_path: target_path.clone(),
            artifact_paths: vec![target_path],
            artifact_sizes: Vec::new(),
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

    pub(in crate::tui) fn sample_item(
        name: &str,
        bytes: u64,
        age_secs: u64,
        locked: bool,
    ) -> TargetInfo {
        sample_item_eco(Ecosystem::Rust, name, bytes, age_secs, locked)
    }

    pub(in crate::tui) fn default_opts() -> TuiOptions {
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
                        impact: CleanImpact::Redownload,
                        impact_note: CacheBucket::CargoRegistryCache.impact_note(),
                        preserved_note: CacheBucket::CargoRegistryCache.preserved_note(),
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
                        impact: CleanImpact::Redownload,
                        impact_note: CacheBucket::CargoGitDb.impact_note(),
                        preserved_note: CacheBucket::CargoGitDb.preserved_note(),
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
        assert_eq!(state.filtered_indices.len(), 1);
        assert_eq!(state.current_item().unwrap().project_name, "web");

        state.cycle_lang_filter(now);
        assert_eq!(state.lang_filter, Some(Ecosystem::Python));
        assert_eq!(state.filtered_indices.len(), 1);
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

    #[test]
    fn tui_state_three_tabs_and_apps_safe_selection() {
        let now = Instant::now();
        let mut state = TuiState::new(Vec::new(), default_opts());

        assert_eq!(state.active_tab, ActiveTab::Targets);
        state.toggle_tab(now);
        assert_eq!(state.active_tab, ActiveTab::Cache);
        state.toggle_tab(now);
        assert_eq!(state.active_tab, ActiveTab::Apps);
        state.toggle_tab(now);
        assert_eq!(state.active_tab, ActiveTab::Targets);
        state.prev_tab(now);
        assert_eq!(state.active_tab, ActiveTab::Apps);

        state.finish_apps_scan(
            AppScanResult {
                items: vec![
                    AppCleanerInfo {
                        id: AppCleanerId::Cursor,
                        slug: "cursor",
                        name: "Cursor",
                        category: AppCategory::Ide,
                        impact: CleanImpact::Safe,
                        impact_note: "Auto-rebuilt on next launch",
                        preserved_note: "Preserves settings",
                        description: "Cursor caches",
                        detail: "Cache".to_string(),
                        paths: vec![PathBuf::from("/fake/cursor")],
                        path_sizes: Vec::new(),
                        exists: true,
                        is_running: false,
                        size_bytes: 1000,
                        file_count: 5,
                    },
                    AppCleanerInfo {
                        id: AppCleanerId::Playwright,
                        slug: "playwright",
                        name: "Playwright Browsers",
                        category: AppCategory::Browser,
                        impact: CleanImpact::Redownload,
                        impact_note: "Re-run npx playwright install",
                        preserved_note: "Preserves tests",
                        description: "Playwright binaries",
                        detail: "ms-playwright".to_string(),
                        paths: vec![PathBuf::from("/fake/pw")],
                        path_sizes: Vec::new(),
                        exists: true,
                        is_running: false,
                        size_bytes: 2000,
                        file_count: 10,
                    },
                    AppCleanerInfo {
                        id: AppCleanerId::XcodeArchives,
                        slug: "xcode-archives",
                        name: "Xcode Archives",
                        category: AppCategory::Apple,
                        impact: CleanImpact::Review,
                        impact_note: "CANNOT be auto-regenerated",
                        preserved_note: "Keep for dSYMs",
                        description: "Xcode archives",
                        detail: "Archives".to_string(),
                        paths: vec![PathBuf::from("/fake/archives")],
                        path_sizes: Vec::new(),
                        exists: true,
                        is_running: false,
                        size_bytes: 5000,
                        file_count: 20,
                    },
                ],
                total_size_bytes: 8000,
                safe_size_bytes: 1000,
                redownload_size_bytes: 2000,
                review_size_bytes: 5000,
                elapsed_ms: 10,
            },
            now,
        );
        assert_eq!(state.apps_items.len(), 3);
        assert_eq!(state.apps_total_bytes(), 8000);

        // `i` toggles the Inspect modal.
        state.toggle_inspect();
        assert!(matches!(state.modal, TuiModal::Inspect));
        state.toggle_inspect();
        assert!(matches!(state.modal, TuiModal::None));

        // `a` selects only Safe apps and skips both Re-download and Review items.
        state.toggle_all_visible();
        assert_eq!(state.apps_selected.len(), 1);
        assert!(state.apps_selected.contains(&AppCleanerId::Cursor));
        assert!(!state.apps_selected.contains(&AppCleanerId::Playwright));
        assert!(!state.apps_selected.contains(&AppCleanerId::XcodeArchives));

        // Individual Space toggle allows opting into Re-download / Review items.
        state.move_down();
        assert_eq!(
            state.current_app_item().unwrap().id,
            AppCleanerId::Playwright
        );
        state.toggle_current_at(now);
        assert_eq!(state.apps_selected.len(), 2);
        assert_eq!(state.apps_selected_total_bytes(), 3000);

        // Category filter cycles Ide -> Apple -> Browser -> None.
        state.cycle_app_category_filter(now);
        assert_eq!(state.apps_category_filter, Some(AppCategory::Ide));
        assert_eq!(state.apps_filtered_indices.len(), 1);
        state.cycle_app_category_filter(now);
        assert_eq!(state.apps_category_filter, Some(AppCategory::Apple));
        state.cycle_app_category_filter(now);
        assert_eq!(state.apps_category_filter, Some(AppCategory::Browser));
        state.cycle_app_category_filter(now);
        assert_eq!(state.apps_category_filter, None);

        // Search filter matches name/slug/description independently from Targets.
        state.apps_search_query = "cursor".to_string();
        state.apply_apps_filter();
        assert_eq!(state.apps_filtered_indices.len(), 1);
        assert_eq!(state.current_app_item().unwrap().id, AppCleanerId::Cursor);
        assert!(state.search_query.is_empty());
    }
}
