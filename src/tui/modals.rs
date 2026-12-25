use std::path::Path;
use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

use crate::anim::{smooth_progress_bar, sparkle_frame, spinner_frame};
use crate::cleaner::{CleanImpact, CleanMode, PathSizeInfo};
use crate::ecosystem::Ecosystem;
use crate::format::{display_compact_path, format_bytes, format_duration_ms};

use super::render::{impact_color, impact_glyph, key_span, label_span};
use super::state::{ActiveTab, CleanFeedEntry, CleanFeedStatus, DoneSummary, TuiState};

pub(super) fn draw_help_modal(f: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let mut lines = vec![
        Line::from(vec![
            key_span("  Tab / 1 2 3 "),
            label_span("Switch Projects / Caches / Apps (Shift+Tab prev)"),
        ]),
        Line::from(vec![
            key_span("  ↑/↓ j/k     "),
            label_span("Move cursor (PgUp/PgDn jump 10)"),
        ]),
        Line::from(vec![
            key_span("  Space       "),
            label_span("Toggle selected item"),
        ]),
        Line::from(vec![
            key_span("  a / n       "),
            label_span("Toggle all visible (safe on Apps) / clear all"),
        ]),
        Line::from(vec![
            key_span("  o           "),
            label_span("Select projects older than 7 days"),
        ]),
        Line::from(vec![
            key_span("  l           "),
            label_span("Cycle language filter (Projects)"),
        ]),
        Line::from(vec![
            key_span("  c           "),
            label_span("Cycle kind (Projects) or category (Apps)"),
        ]),
        Line::from(vec![
            key_span("  /           "),
            label_span("Live search filter (Projects / Apps)"),
        ]),
        Line::from(vec![
            key_span("  s           "),
            label_span("Cycle sort (size / age / name / files)"),
        ]),
        Line::from(vec![
            key_span("  i           "),
            label_span("Inspect exact paths, impact & preserved data"),
        ]),
        Line::from(vec![
            key_span("  t           "),
            label_span("Switch Trash / Permanent delete"),
        ]),
        Line::from(vec![
            key_span("  r           "),
            label_span("Rescan projects, caches, and software"),
        ]),
        Line::from(vec![
            key_span("  Enter       "),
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
    } else if state.active_tab == ActiveTab::Apps
        && let Some(item) = state.current_app_item()
    {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!(
                "  [{}] {} · {}  ({} files)",
                item.category.short_label(),
                item.name,
                item.impact.badge(),
                item.file_count
            ),
            Style::default().fg(Color::White),
        )));
        lines.push(Line::from(Span::styled(
            format!("  {}", item.impact_note),
            Style::default().fg(Color::DarkGray),
        )));
    }

    let height = (lines.len() as u16 + 2)
        .min(area.height.saturating_sub(2))
        .max(6);
    let popup = centered_fixed_rect(64, height, area);
    f.render_widget(Clear, popup);

    let block = Block::default()
        .title(" Help (Esc / ? to close) ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Cyan));

    f.render_widget(Paragraph::new(lines).block(block), popup);
}

pub(super) fn draw_inspect_modal(
    f: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    home: Option<&Path>,
) {
    let (title, meta, impact, impact_note, preserved_note, warning, paths): (
        String,
        String,
        CleanImpact,
        &str,
        &str,
        Option<String>,
        Vec<PathSizeInfo>,
    ) = match state.active_tab {
        ActiveTab::Targets => {
            let Some(item) = state.current_item() else {
                return;
            };
            let warn = if item.is_locked {
                Some("LOCKED: active Cargo build or $VIRTUAL_ENV detected".to_string())
            } else {
                None
            };
            (
                item.project_name.clone(),
                format!(
                    "{} · {} · {} · {} files",
                    item.ecosystem.short_label(),
                    item.kind.short_label(),
                    format_bytes(item.reclaimable_bytes),
                    item.file_count
                ),
                item.impact,
                item.impact_note,
                item.preserved_note,
                warn,
                if item.artifact_sizes.is_empty() {
                    item.artifact_paths
                        .iter()
                        .map(|p| PathSizeInfo {
                            path: p.clone(),
                            size_bytes: item.reclaimable_bytes,
                            file_count: item.file_count,
                        })
                        .collect()
                } else {
                    item.artifact_sizes.clone()
                },
            )
        }
        ActiveTab::Cache => {
            let Some(b) = state.current_cache_bucket() else {
                return;
            };
            (
                b.id.to_string(),
                format!(
                    "{} · {} · {} files",
                    b.ecosystem.short_label(),
                    format_bytes(b.size_bytes),
                    b.file_count
                ),
                b.impact,
                b.impact_note,
                b.preserved_note,
                None,
                vec![PathSizeInfo {
                    path: b.path.clone(),
                    size_bytes: b.size_bytes,
                    file_count: b.file_count,
                }],
            )
        }
        ActiveTab::Apps => {
            let Some(item) = state.current_app_item() else {
                return;
            };
            let warn = if item.is_running {
                Some("RUNNING: quit this app before deleting for cleanest results".to_string())
            } else {
                None
            };
            (
                item.name.to_string(),
                format!(
                    "{} · {} · {} files",
                    item.category.short_label(),
                    format_bytes(item.size_bytes),
                    item.file_count
                ),
                item.impact,
                item.impact_note,
                item.preserved_note,
                warn,
                item.path_sizes.clone(),
            )
        }
    };

    let imp_col = impact_color(impact);
    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                format!("  {title}  "),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(meta, Style::default().fg(Color::DarkGray)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("  Impact:    ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                impact.badge(),
                Style::default().fg(imp_col).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  {impact_note}"),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(vec![
            Span::styled("  Preserved: ", Style::default().fg(Color::DarkGray)),
            Span::styled(preserved_note, Style::default().fg(Color::Green)),
        ]),
    ];

    if let Some(w) = warning {
        lines.push(Line::from(vec![
            Span::styled("  Warning:   ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                w,
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Directories to delete:",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));

    const MAX_PATHS: usize = 8;
    for entry in paths.iter().take(MAX_PATHS) {
        lines.push(Line::from(vec![
            Span::styled(
                format!("    {:>9}  ", format_bytes(entry.size_bytes)),
                Style::default().fg(Color::Cyan),
            ),
            Span::styled(
                display_compact_path(&entry.path, None, home),
                Style::default().fg(Color::Gray),
            ),
        ]));
    }
    if paths.len() > MAX_PATHS {
        lines.push(Line::from(Span::styled(
            format!("    ...and {} more directory(ies)", paths.len() - MAX_PATHS),
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Press i / Esc / Enter to close",
        Style::default().fg(Color::DarkGray),
    )));

    let width = 84.min(area.width.saturating_sub(2)).max(40);
    let inner_w = width.saturating_sub(2).max(1) as usize;
    let wrapped_rows: usize = lines
        .iter()
        .map(|l| {
            let w = l.width();
            if w == 0 { 1 } else { w.div_ceil(inner_w) }
        })
        .sum();
    let height = (wrapped_rows as u16 + 2)
        .min(area.height.saturating_sub(2))
        .max(10);
    let popup = centered_fixed_rect(width, height, area);
    f.render_widget(Clear, popup);

    let block = Block::default()
        .title(" Inspect ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(imp_col));

    f.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        popup,
    );
}

pub(super) fn draw_confirm_modal(f: &mut Frame<'_>, area: Rect, state: &TuiState) {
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
        ActiveTab::Apps => (
            state.apps_selected.len(),
            state.apps_selected_total_bytes(),
            "app(s)",
        ),
    };

    let mut preview: Vec<(CleanImpact, String, u64)> = match state.active_tab {
        ActiveTab::Targets => state
            .selected_targets()
            .into_iter()
            .map(|i| (i.impact, i.project_name, i.reclaimable_bytes))
            .collect(),
        ActiveTab::Cache => state
            .selected_cache_buckets()
            .into_iter()
            .map(|b| (b.impact, b.id.to_string(), b.size_bytes))
            .collect(),
        ActiveTab::Apps => state
            .selected_apps()
            .into_iter()
            .map(|i| (i.impact, i.name.to_string(), i.size_bytes))
            .collect(),
    };
    preview.sort_by_key(|b| std::cmp::Reverse(b.2));

    let redl_n = preview
        .iter()
        .filter(|(imp, _, _)| *imp == CleanImpact::Redownload)
        .count();
    let review_n = preview
        .iter()
        .filter(|(imp, _, _)| *imp == CleanImpact::Review)
        .count();
    let running_n = if state.active_tab == ActiveTab::Apps {
        state
            .selected_apps()
            .iter()
            .filter(|i| i.is_running)
            .count()
    } else {
        0
    };

    let mut lines = vec![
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
    ];

    const MAX_PREVIEW: usize = 5;
    if !preview.is_empty() {
        lines.push(Line::from(""));
        for (imp, label, sz) in preview.iter().take(MAX_PREVIEW) {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{} ", impact_glyph(*imp)),
                    Style::default().fg(impact_color(*imp)),
                ),
                Span::styled(
                    format!("{:>9}  ", format_bytes(*sz)),
                    Style::default().fg(Color::Cyan),
                ),
                Span::styled(label.clone(), Style::default().fg(Color::White)),
            ]));
        }
        if preview.len() > MAX_PREVIEW {
            lines.push(Line::from(Span::styled(
                format!("...and {} more item(s)", preview.len() - MAX_PREVIEW),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }

    lines.push(Line::from(""));
    if review_n > 0 {
        lines.push(Line::from(Span::styled(
            format!("⚠ Includes {review_n} review item(s) — CANNOT be auto-regenerated!"),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )));
    }
    if redl_n > 0 {
        lines.push(Line::from(Span::styled(
            format!("↻ Includes {redl_n} re-download/re-install item(s) (no personal data lost)"),
            Style::default().fg(Color::Cyan),
        )));
    }
    if review_n == 0 && redl_n == 0 {
        lines.push(Line::from(Span::styled(
            "✓ Safe: all selected items auto-rebuild locally (no data loss)",
            Style::default().fg(Color::Green),
        )));
    }

    if running_n > 0 {
        lines.push(Line::from(Span::styled(
            format!("⚠ {running_n} selected app(s) are currently running"),
            Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        key_span("Enter/y"),
        label_span(" confirm   "),
        key_span("Esc/n"),
        label_span(" cancel"),
    ]));

    let height = (lines.len() as u16 + 2)
        .min(area.height.saturating_sub(2))
        .max(8);
    let width = 68.min(area.width.saturating_sub(2)).max(44);
    let popup = centered_fixed_rect(width, height, area);
    f.render_widget(Clear, popup);

    let block = Block::default()
        .title(" Confirm ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if review_n > 0 { Color::Red } else { color }));

    f.render_widget(
        Paragraph::new(lines)
            .block(block)
            .alignment(Alignment::Center),
        popup,
    );
}

pub(super) fn draw_cleaning_modal(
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

pub(super) fn draw_done_modal(f: &mut Frame<'_>, area: Rect, summary: &DoneSummary, tick: u64) {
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
