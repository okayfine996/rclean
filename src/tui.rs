use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
    Block, BorderType, Borders, Cell, Clear, Gauge, Paragraph, Row, Table, TableState,
};
use ratatui::{Frame, Terminal};

use crate::cleaner::{self, CleanMode, CleanSummary};
use crate::cli::{CleanProfile, SortField};
use crate::format::{display_compact_path, format_age, format_bytes, format_duration_ms};
use crate::scanner::{self, TargetInfo};

const ONE_MIB_200: u64 = 200 * 1024 * 1024;
const ONE_GIB: u64 = 1024 * 1024 * 1024;
const HIGHLIGHT_BG: Color = Color::Indexed(238);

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
        current: String,
    },
    Done(CleanSummary),
}

enum WorkerMsg {
    Progress {
        completed: usize,
        total: usize,
        freed_bytes: u64,
        current: String,
    },
    Finished(CleanSummary),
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
    pub items: Vec<TargetInfo>,
    pub filtered_indices: Vec<usize>,
    pub selected: HashSet<PathBuf>,
    pub cursor: usize,
    pub sort: SortField,
    pub search_active: bool,
    pub search_query: String,
    pub delete_mode: CleanMode,
    pub profile: CleanProfile,
    pub allow_locked: bool,
    pub modal: TuiModal,
    pub status_message: Option<String>,
    pub should_quit: bool,
    pub final_summary: Option<CleanSummary>,
    pub locked_skipped_count: usize,
    pub protected_skipped_count: usize,
    pub kept_recent_count: usize,
}

impl TuiState {
    pub fn new(items: Vec<TargetInfo>, opts: TuiOptions) -> Self {
        let mut state = Self {
            items,
            filtered_indices: Vec::new(),
            selected: HashSet::new(),
            cursor: 0,
            sort: opts.sort,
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
        };
        state.sort_items();
        state.apply_filter();
        state
    }

    pub fn sort_items(&mut self) {
        scanner::sort_targets(&mut self.items, self.sort);
        self.apply_filter();
    }

    pub fn apply_filter(&mut self) {
        let query = self.search_query.trim().to_ascii_lowercase();
        self.filtered_indices = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if query.is_empty() {
                    return true;
                }
                item.project_name.to_ascii_lowercase().contains(&query)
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

    pub fn move_up(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.cursor + 1 < self.filtered_indices.len() {
            self.cursor += 1;
        }
    }

    pub fn page_up(&mut self, step: usize) {
        self.cursor = self.cursor.saturating_sub(step);
    }

    pub fn page_down(&mut self, step: usize) {
        if self.filtered_indices.is_empty() {
            self.cursor = 0;
        } else {
            self.cursor = (self.cursor + step).min(self.filtered_indices.len() - 1);
        }
    }

    pub fn toggle_current(&mut self) {
        let Some(&idx) = self.filtered_indices.get(self.cursor) else {
            return;
        };
        let item = &self.items[idx];
        if item.is_locked && !self.allow_locked {
            self.status_message = Some(format!(
                "'{}' is locked by Cargo (pass --include-locked to override)",
                item.project_name
            ));
            return;
        }
        self.status_message = None;
        if !self.selected.remove(&item.target_path) {
            self.selected.insert(item.target_path.clone());
        }
    }

    pub fn select_all_visible(&mut self) {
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

    /// Toggles selection for all unlocked visible items: clears if every
    /// unlocked visible item is already selected, otherwise selects them all.
    pub fn toggle_all_visible(&mut self) {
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

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.status_message = Some("Selection cleared".to_string());
    }

    pub fn select_older_than_days(&mut self, days: u64, now_secs: u64) {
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
    }

    pub fn cycle_sort(&mut self) {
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

    pub fn selected_targets(&self) -> Vec<TargetInfo> {
        self.items
            .iter()
            .filter(|i| self.selected.contains(&i.target_path))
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

/// Launches the full-screen interactive TUI and returns the final exit code.
pub fn run_tui(
    mut state: TuiState,
    cwd: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
) -> Result<i32, String> {
    let mut guard = TerminalGuard::enter()?;
    let mut table_state = TableState::default();
    let mut worker_rx: Option<mpsc::Receiver<WorkerMsg>> = None;
    let home = dirs::home_dir();

    loop {
        if cancel.load(Ordering::Relaxed) && !matches!(state.modal, TuiModal::Cleaning { .. }) {
            break;
        }

        if let Some(rx) = &worker_rx {
            let mut finished = None;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    WorkerMsg::Progress {
                        completed,
                        total,
                        freed_bytes,
                        current,
                    } => {
                        state.modal = TuiModal::Cleaning {
                            completed,
                            total,
                            freed_bytes,
                            current,
                        };
                    }
                    WorkerMsg::Finished(summary) => {
                        finished = Some(summary);
                    }
                }
            }

            if let Some(summary) = finished {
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
                state.final_summary = Some(summary.clone());
                state.modal = TuiModal::Done(summary);
                worker_rx = None;
            }
        }

        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        table_state.select(if state.filtered_indices.is_empty() {
            None
        } else {
            Some(state.cursor)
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
                )
            })
            .map_err(|e| format!("failed to draw TUI frame: {e}"))?;

        if state.should_quit {
            break;
        }

        if event::poll(Duration::from_millis(50))
            .map_err(|e| format!("terminal event poll failed: {e}"))?
            && let Event::Key(key) =
                event::read().map_err(|e| format!("failed to read key event: {e}"))?
            && key.kind == KeyEventKind::Press
        {
            handle_key(&mut state, key, &cancel, &mut worker_rx, now_secs);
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
                "{mode_verb} {} target(s), freed {} in {} ({} failed).",
                summary.cleaned_count,
                format_bytes(summary.freed_bytes),
                format_duration_ms(summary.elapsed_ms),
                summary.failed_count
            );
            return Ok(1);
        }
        println!(
            "{mode_verb} {} target(s), freed {} in {}.",
            summary.cleaned_count,
            format_bytes(summary.freed_bytes),
            format_duration_ms(summary.elapsed_ms)
        );
    }

    Ok(0)
}

fn handle_key(
    state: &mut TuiState,
    key: KeyEvent,
    cancel: &Arc<AtomicBool>,
    worker_rx: &mut Option<mpsc::Receiver<WorkerMsg>>,
    now_secs: u64,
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
            if matches!(
                key.code,
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char(' ')
            ) {
                state.should_quit = true;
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
                    let targets = state.selected_targets();
                    if targets.is_empty() {
                        state.modal = TuiModal::None;
                        return;
                    }
                    let total = targets.len();
                    let mode = state.delete_mode;
                    let profile = state.profile;
                    let allow_locked = state.allow_locked;
                    let cancel_bg = Arc::clone(cancel);
                    let (tx, rx) = mpsc::channel();
                    *worker_rx = Some(rx);
                    state.modal = TuiModal::Cleaning {
                        completed: 0,
                        total,
                        freed_bytes: 0,
                        current: "Starting...".to_string(),
                    };

                    thread::spawn(move || {
                        let done_count = std::sync::atomic::AtomicUsize::new(0);
                        let freed_sum = std::sync::atomic::AtomicU64::new(0);
                        let summary = cleaner::clean_targets(
                            &targets,
                            mode,
                            profile,
                            allow_locked,
                            &cancel_bg,
                            |item| {
                                let completed = done_count.fetch_add(1, Ordering::Relaxed) + 1;
                                let freed_bytes = if item.removed {
                                    freed_sum.fetch_add(item.size_bytes, Ordering::Relaxed)
                                        + item.size_bytes
                                } else {
                                    freed_sum.load(Ordering::Relaxed)
                                };
                                let current = item
                                    .target_path
                                    .parent()
                                    .and_then(|p| p.file_name())
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| item.target_path.display().to_string());
                                let _ = tx.send(WorkerMsg::Progress {
                                    completed,
                                    total,
                                    freed_bytes,
                                    current,
                                });
                            },
                        );
                        let _ = tx.send(WorkerMsg::Finished(summary));
                    });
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
        KeyCode::Up | KeyCode::Char('k') => state.move_up(),
        KeyCode::Down | KeyCode::Char('j') => state.move_down(),
        KeyCode::PageUp => state.page_up(10),
        KeyCode::PageDown => state.page_down(10),
        KeyCode::Char(' ') => state.toggle_current(),
        KeyCode::Char('a') => state.toggle_all_visible(),
        KeyCode::Char('n') => state.clear_selection(),
        KeyCode::Char('o') => state.select_older_than_days(7, now_secs),
        KeyCode::Char('s') => state.cycle_sort(),
        KeyCode::Char('t') => state.toggle_delete_mode(),
        KeyCode::Char('?') => state.toggle_help(),
        KeyCode::Char('/') => {
            state.search_active = true;
            state.status_message = None;
        }
        KeyCode::Enter => {
            if state.selected.is_empty() {
                state.status_message =
                    Some("Select targets with Space (or 'a' for all)".to_string());
            } else {
                state.modal = TuiModal::Confirm;
            }
        }
        _ => {}
    }
}

fn draw_ui(
    f: &mut Frame<'_>,
    state: &TuiState,
    table_state: &mut TableState,
    cwd: Option<&Path>,
    home: Option<&Path>,
    now_secs: u64,
) {
    let area = f.area();
    let show_search = state.search_active || !state.search_query.is_empty();

    let mut constraints = vec![Constraint::Length(2)];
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
    draw_header(f, chunks[ci], state);
    ci += 1;

    if show_search {
        draw_search_bar(f, chunks[ci], state);
        ci += 1;
    }

    draw_table(f, chunks[ci], state, table_state, cwd, home, now_secs);
    ci += 1;

    draw_rule(f, chunks[ci]);
    ci += 1;

    draw_detail_line(f, chunks[ci], state);
    ci += 1;

    draw_footer(f, chunks[ci], state);

    match &state.modal {
        TuiModal::None => {}
        TuiModal::Help => draw_help_modal(f, area, state),
        TuiModal::Confirm => draw_confirm_modal(f, area, state),
        TuiModal::Cleaning {
            completed,
            total,
            freed_bytes,
            current,
        } => draw_cleaning_modal(f, area, *completed, *total, *freed_bytes, current),
        TuiModal::Done(summary) => draw_done_modal(f, area, summary),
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

fn draw_header(f: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let total_bytes = state.total_reclaimable_bytes();
    let selected_count = state.selected.len();
    let selected_bytes = state.selected_total_bytes();

    let (mode_label, mode_color) = match state.delete_mode {
        CleanMode::Permanent => ("[Delete]", Color::Red),
        CleanMode::Trash => ("[Trash]", Color::Green),
    };

    let mut spans = vec![
        Span::styled(
            "rclean",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "  {} targets · {}",
                state.items.len(),
                format_bytes(total_bytes)
            ),
            Style::default().fg(Color::Gray),
        ),
    ];

    if selected_count > 0 {
        spans.push(Span::styled("  ·  ", Style::default().fg(Color::DarkGray)));
        spans.push(Span::styled(
            format!(
                "{selected_count} selected ({})",
                format_bytes(selected_bytes)
            ),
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

    if state.profile != CleanProfile::All {
        spans.push(Span::styled(
            format!(" · profile: {}", state.profile),
            Style::default().fg(Color::Gray),
        ));
    }
    if state.sort != SortField::Size {
        spans.push(Span::styled(
            format!(" · sort: {}", state.sort),
            Style::default().fg(Color::Gray),
        ));
    }

    f.render_widget(Paragraph::new(Line::from(spans)), rows[0]);
    draw_rule(f, rows[1]);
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

fn draw_table(
    f: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    table_state: &mut TableState,
    cwd: Option<&Path>,
    home: Option<&Path>,
    now_secs: u64,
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

            let pointer = if is_active { "› " } else { "  " };
            let (check, check_color) = if locked_blocked {
                ("[L]", Color::Red)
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
                        .add_modifier(if is_selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ),
            ]));

            let size_color = if locked_blocked {
                Color::DarkGray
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

            let mut project_spans = vec![Span::styled(
                item.project_name.clone(),
                Style::default()
                    .fg(name_color)
                    .add_modifier(if is_active || is_selected {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            )];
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

fn draw_detail_line(f: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let line = if let Some(msg) = &state.status_message {
        Line::from(Span::styled(
            msg.as_str(),
            Style::default().fg(Color::Yellow),
        ))
    } else if let Some(item) = state.current_item() {
        let mut spans = vec![Span::styled(
            format!(
                "debug {} · release {} · inc {}",
                format_bytes(item.breakdown.debug_bytes),
                format_bytes(item.breakdown.release_bytes),
                format_bytes(item.breakdown.incremental_bytes),
            ),
            Style::default().fg(Color::DarkGray),
        )];
        if item.is_locked {
            spans.push(Span::styled(
                " · LOCKED",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ));
        }
        Line::from(spans)
    } else {
        Line::from(Span::styled(
            "No matching targets. Press Esc to clear filter.",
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
            key_span("Space"),
            label_span(" select  "),
            key_span("a"),
            label_span(" all  "),
            key_span("t"),
            label_span(" trash/del  "),
            key_span("/"),
            label_span(" filter  "),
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
    let popup = centered_fixed_rect(58, 13, area);
    f.render_widget(Clear, popup);

    let mut lines = vec![
        Line::from(vec![
            key_span("  ↑/↓ j/k   "),
            label_span("Move cursor (PgUp/PgDn jump 10)"),
        ]),
        Line::from(vec![
            key_span("  Space     "),
            label_span("Toggle selected target"),
        ]),
        Line::from(vec![
            key_span("  a / n     "),
            label_span("Toggle all visible / clear all"),
        ]),
        Line::from(vec![
            key_span("  o         "),
            label_span("Select targets older than 7 days"),
        ]),
        Line::from(vec![
            key_span("  /         "),
            label_span("Live search filter"),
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
            key_span("  Enter     "),
            label_span("Confirm & clean selected targets"),
        ]),
    ];

    if let Some(item) = state.current_item() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("  {}  ({} files)", item.project_name, item.file_count),
            Style::default().fg(Color::White),
        )));
        lines.push(Line::from(Span::styled(
            format!(
                "  doc {} · other {}",
                format_bytes(item.breakdown.doc_bytes),
                format_bytes(item.breakdown.other_bytes)
            ),
            Style::default().fg(Color::DarkGray),
        )));
    }

    let block = Block::default()
        .title(" Help (press Esc or ? to close) ")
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

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("About to "),
            Span::styled(
                action_label,
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(" {} target(s)", state.selected.len())),
        ]),
        Line::from(vec![
            Span::styled(
                format!(
                    "Reclaimable: {}",
                    format_bytes(state.selected_total_bytes())
                ),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  ·  profile: {}", state.profile),
                Style::default().fg(Color::Gray),
            ),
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
    completed: usize,
    total: usize,
    freed_bytes: u64,
    current: &str,
) {
    let popup = centered_fixed_rect(56, 7, area);
    f.render_widget(Clear, popup);

    let block = Block::default()
        .title(" Cleaning... ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Cyan));

    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(inner);

    let ratio = if total == 0 {
        1.0
    } else {
        (completed as f64 / total as f64).clamp(0.0, 1.0)
    };

    f.render_widget(
        Paragraph::new(format!("Removing: {current}")).alignment(Alignment::Center),
        chunks[0],
    );

    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(Color::Green).bg(HIGHLIGHT_BG))
        .ratio(ratio)
        .label(format!(
            "{completed}/{total} ({} freed)",
            format_bytes(freed_bytes)
        ));
    f.render_widget(gauge, chunks[1]);

    f.render_widget(
        Paragraph::new("Press Esc to cancel remaining items")
            .style(Style::default().fg(Color::DarkGray))
            .alignment(Alignment::Center),
        chunks[2],
    );
}

fn draw_done_modal(f: &mut Frame<'_>, area: Rect, summary: &CleanSummary) {
    let popup = centered_fixed_rect(54, 7, area);
    f.render_widget(Clear, popup);

    let title_color = if summary.failed_count > 0 {
        Color::Yellow
    } else {
        Color::Green
    };

    let verb = match summary.mode {
        CleanMode::Permanent => "Cleaned",
        CleanMode::Trash => "Moved to Trash",
    };

    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("{verb} {} target(s)", summary.cleaned_count),
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(format!(
            "Freed {} in {}",
            format_bytes(summary.freed_bytes),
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

    lines.push(Line::from(vec![key_span("Enter/q"), label_span(" exit")]));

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
    use crate::scanner::ProfileBreakdown;

    fn sample_item(name: &str, bytes: u64, age_secs: u64, locked: bool) -> TargetInfo {
        TargetInfo {
            target_path: PathBuf::from(format!("/work/{name}/target")),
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

    #[test]
    fn tui_state_selection_navigation_and_locked_guard() {
        let now = 10_000_000;
        let items = vec![
            sample_item("alpha", 500, now - 10 * 86_400, false),
            sample_item("beta", 900, now - 100, true),
            sample_item("gamma", 200, now - 20 * 86_400, false),
        ];

        let mut state = TuiState::new(
            items,
            TuiOptions {
                sort: SortField::Size,
                delete_mode: CleanMode::Permanent,
                profile: CleanProfile::All,
                allow_locked: false,
                locked_skipped_count: 1,
                protected_skipped_count: 0,
                kept_recent_count: 0,
            },
        );

        assert_eq!(state.current_item().unwrap().project_name, "beta");
        state.toggle_current(); // locked: must not select
        assert!(state.selected.is_empty());

        state.move_down();
        assert_eq!(state.current_item().unwrap().project_name, "alpha");
        state.toggle_current();
        assert_eq!(state.selected.len(), 1);
        assert_eq!(state.selected_total_bytes(), 500);

        state.toggle_all_visible();
        assert_eq!(state.selected.len(), 2); // selects alpha & gamma, skips locked beta

        state.toggle_all_visible();
        assert!(state.selected.is_empty()); // second press clears all

        state.select_older_than_days(7, now);
        assert_eq!(state.selected.len(), 2); // alpha and gamma
    }

    #[test]
    fn tui_state_filter_sort_mode_and_help_toggle() {
        let items = vec![
            sample_item("zeta", 100, 300, false),
            sample_item("alpha", 500, 100, false),
        ];
        let mut state = TuiState::new(
            items,
            TuiOptions {
                sort: SortField::Size,
                delete_mode: CleanMode::Permanent,
                profile: CleanProfile::All,
                allow_locked: false,
                locked_skipped_count: 0,
                protected_skipped_count: 0,
                kept_recent_count: 0,
            },
        );

        state.search_query = "zet".to_string();
        state.apply_filter();
        assert_eq!(state.filtered_indices.len(), 1);
        assert_eq!(state.current_item().unwrap().project_name, "zeta");

        state.search_query.clear();
        state.apply_filter();
        state.cycle_sort(); // Size -> Age
        assert_eq!(state.sort, SortField::Age);
        assert_eq!(state.current_item().unwrap().project_name, "alpha");

        state.toggle_delete_mode();
        assert_eq!(state.delete_mode, CleanMode::Trash);

        state.toggle_help();
        assert!(matches!(state.modal, TuiModal::Help));
        state.toggle_help();
        assert!(matches!(state.modal, TuiModal::None));
    }
}
