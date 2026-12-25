use std::path::Path;
use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

use crate::anim::{indeterminate_bar, radar_frame, spinner_frame};
use crate::apps::AppCategory;
use crate::cleaner::{CleanImpact, CleanMode};
use crate::cli::{KindFilter, SortField};
use crate::ecosystem::{ArtifactKind, Ecosystem};
use crate::format::{display_compact_path, format_age, format_bytes, format_duration_ms};
use crate::scanner::TargetInfo;

use super::modals::{
    draw_cleaning_modal, draw_confirm_modal, draw_done_modal, draw_help_modal, draw_inspect_modal,
};
use super::state::{ActiveTab, TuiModal, TuiState};

const ONE_MIB_200: u64 = 200 * 1024 * 1024;
const ONE_GIB: u64 = 1024 * 1024 * 1024;
const HIGHLIGHT_BG: Color = Color::Indexed(238);

pub(super) fn draw_ui(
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
    let show_search = matches!(state.active_tab, ActiveTab::Targets | ActiveTab::Apps)
        && (state.search_active || !state.active_search_query().is_empty());

    let mut constraints = vec![Constraint::Length(2)];
    if show_scan {
        constraints.push(Constraint::Length(1));
    }
    if show_search {
        constraints.push(Constraint::Length(1));
    }
    constraints.push(Constraint::Min(4));
    constraints.push(Constraint::Length(1));
    constraints.push(Constraint::Length(2));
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
        ActiveTab::Cache => draw_cache_table(f, chunks[ci], state, table_state, now),
        ActiveTab::Apps => draw_apps_table(f, chunks[ci], state, table_state, now),
    }
    ci += 1;

    draw_rule(f, chunks[ci]);
    ci += 1;

    draw_detail_line(f, chunks[ci], state, home);
    ci += 1;

    draw_footer(f, chunks[ci], state);

    match &state.modal {
        TuiModal::None => {}
        TuiModal::Help => draw_help_modal(f, area, state),
        TuiModal::Inspect => draw_inspect_modal(f, area, state, home),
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

    let busy = state.scanning
        || state.cache_scanning
        || state.apps_scanning
        || matches!(state.modal, TuiModal::Cleaning { .. });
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
    let apps_label = if state.apps_scanning {
        format!("Apps {}", spinner_frame(state.anim_tick))
    } else {
        format!("Apps {}", format_bytes(state.apps_total_bytes()))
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
    let apps_style = if state.active_tab == ActiveTab::Apps {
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
        Span::styled(" │ ", Style::default().fg(Color::DarkGray)),
        Span::styled(apps_label, apps_style),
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

    if state.active_tab == ActiveTab::Apps
        && let Some(cat) = state.apps_category_filter
    {
        spans.push(Span::styled(
            format!(" · cat: {cat}"),
            Style::default()
                .fg(category_color(cat))
                .add_modifier(Modifier::BOLD),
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
    let matches = match state.active_tab {
        ActiveTab::Apps => state.apps_filtered_indices.len(),
        _ => state.filtered_indices.len(),
    };
    let line = Line::from(vec![
        Span::styled(
            "/ ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            state.active_search_query(),
            Style::default().fg(Color::White),
        ),
        Span::styled(cursor, Style::default().fg(Color::Cyan)),
        Span::styled(
            format!("  ({matches} matches)"),
            Style::default().fg(Color::DarkGray),
        ),
    ]);
    f.render_widget(Paragraph::new(line), area);
}

pub(super) fn impact_color(impact: CleanImpact) -> Color {
    match impact {
        CleanImpact::Safe => Color::Green,
        CleanImpact::Redownload => Color::Cyan,
        CleanImpact::Review => Color::Red,
    }
}

pub(super) fn impact_glyph(impact: CleanImpact) -> &'static str {
    match impact {
        CleanImpact::Safe => "✓",
        CleanImpact::Redownload => "↻",
        CleanImpact::Review => "⚠",
    }
}

pub(super) fn category_color(cat: AppCategory) -> Color {
    match cat {
        AppCategory::Ide => Color::Cyan,
        AppCategory::Apple => Color::Blue,
        AppCategory::Ai => Color::Magenta,
        AppCategory::Browser => Color::Green,
        AppCategory::Container => Color::Yellow,
        AppCategory::Tools => Color::Gray,
    }
}

pub(super) fn ecosystem_color(eco: Ecosystem) -> Color {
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

pub(super) fn key_span(label: &'static str) -> Span<'static> {
    Span::styled(
        label,
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )
}

pub(super) fn label_span(text: &'static str) -> Span<'static> {
    Span::styled(text, Style::default().fg(Color::Gray))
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
            "No project build artifacts found. Press Tab for Caches/Apps or r to rescan."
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
                        format!("[{:^7}] ", bucket.ecosystem.short_label()),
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
                        format!(" [{}]", bucket.impact.short_label()),
                        Style::default().fg(impact_color(bucket.impact)),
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

fn draw_apps_table(
    f: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    table_state: &mut TableState,
    now: Instant,
) {
    if state.apps_scanning {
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
                "  Inspecting developer software caches...",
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
        Cell::from("APP").style(Style::default().fg(Color::DarkGray)),
    ])
    .height(1);

    let rows: Vec<Row<'_>> = state
        .apps_filtered_indices
        .iter()
        .enumerate()
        .map(|(view_idx, &idx)| {
            let item = &state.apps_items[idx];
            let is_active = view_idx == state.apps_cursor;
            let is_selected = state.apps_selected.contains(&item.id);
            let flash_key = item.paths.first().map(|p| p.as_path());
            let is_flashing = flash_key
                .map(|p| state.flash.is_active(p, now))
                .unwrap_or(false);

            let pointer = if is_active { "› " } else { "  " };
            let (check, check_color) = if is_flashing {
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

            let size_color = if is_flashing {
                Color::White
            } else if item.size_bytes >= ONE_GIB {
                Color::Red
            } else if item.size_bytes >= ONE_MIB_200 {
                Color::Yellow
            } else {
                Color::Cyan
            };

            let mut spans = vec![
                Span::styled(
                    format!("[{:^9}] ", item.category.short_label()),
                    Style::default()
                        .fg(category_color(item.category))
                        .add_modifier(if is_active || is_selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ),
                Span::styled(
                    item.name,
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(if is_active || is_selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ),
            ];
            match item.impact {
                CleanImpact::Safe => {}
                CleanImpact::Redownload => {
                    spans.push(Span::styled(" [re-dl]", Style::default().fg(Color::Cyan)));
                }
                CleanImpact::Review => {
                    spans.push(Span::styled(
                        " [review!]",
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ));
                }
            }
            if item.is_running {
                spans.push(Span::styled(
                    " [running]",
                    Style::default().fg(Color::Magenta),
                ));
            }
            let summary = if item.detail.is_empty() {
                item.description
            } else {
                item.detail.as_str()
            };
            spans.push(Span::styled(
                format!("  {summary}"),
                Style::default().fg(if is_active {
                    Color::Gray
                } else {
                    Color::DarkGray
                }),
            ));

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
                    Span::styled(
                        check,
                        Style::default().fg(check_color).add_modifier(
                            if is_selected || is_flashing {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            },
                        ),
                    ),
                ])),
                Cell::from(format!("{:>9}", format_bytes(item.size_bytes)))
                    .style(Style::default().fg(size_color)),
                Cell::from(format!("{:>8}", item.file_count)).style(Style::default().fg(
                    if is_active {
                        Color::Gray
                    } else {
                        Color::DarkGray
                    },
                )),
                Cell::from(Line::from(spans)),
            ])
            .style(row_style)
        })
        .collect();

    if rows.is_empty() {
        let msg = if state.apps_search_query.is_empty() && state.apps_category_filter.is_none() {
            "No non-empty developer software caches found. Press r to rescan."
        } else if !state.apps_search_query.is_empty() {
            "No matching software caches. Press Esc to clear filter."
        } else {
            "No software caches in this category. Press c to cycle category filter."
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

fn draw_detail_line(f: &mut Frame<'_>, area: Rect, state: &TuiState, home: Option<&Path>) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let line1 = if let Some(msg) = &state.status_message {
        Line::from(Span::styled(
            msg.as_str(),
            Style::default().fg(Color::Yellow),
        ))
    } else if state.active_tab == ActiveTab::Apps {
        if let Some(item) = state.current_app_item() {
            let first = item
                .paths
                .first()
                .map(|p| display_compact_path(p, None, home))
                .unwrap_or_default();
            let extra = if item.paths.len() > 1 {
                format!(" (+{} more)", item.paths.len() - 1)
            } else {
                String::new()
            };
            let mut spans = vec![Span::styled(
                format!(
                    "{} · {} files · {first}{extra}",
                    item.category.short_label(),
                    item.file_count
                ),
                Style::default().fg(Color::DarkGray),
            )];
            if item.is_running {
                spans.push(Span::styled(
                    " · RUNNING",
                    Style::default()
                        .fg(Color::Magenta)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            Line::from(spans)
        } else {
            Line::from(Span::styled(
                "Developer software caches across IDEs, Apple, AI, browsers, containers & tools",
                Style::default().fg(Color::DarkGray),
            ))
        }
    } else if state.active_tab == ActiveTab::Cache {
        let text = if let Some(bucket) = state.current_cache_bucket() {
            format!(
                "{} · {} files · {}",
                bucket.ecosystem.short_label(),
                bucket.file_count,
                display_compact_path(&bucket.path, None, home)
            )
        } else {
            "Global caches across Cargo, Node, Python, Java, Go, Zig, and Xcode".to_string()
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
        let mut skipped = Vec::new();
        if state.locked_skipped_count > 0 {
            skipped.push(format!("{} locked", state.locked_skipped_count));
        }
        if state.protected_skipped_count > 0 {
            skipped.push(format!("{} protected", state.protected_skipped_count));
        }
        if state.kept_recent_count > 0 {
            skipped.push(format!("{} recent", state.kept_recent_count));
        }
        if !skipped.is_empty() {
            spans.push(Span::styled(
                format!(" · {} skipped", skipped.join(", ")),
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
            "Press r to rescan or Tab to inspect Caches/Apps.",
            Style::default().fg(Color::DarkGray),
        ))
    };

    let line2 = match state.active_tab {
        ActiveTab::Targets => state.current_item().map(|item| {
            Line::from(vec![
                Span::styled(
                    item.impact.badge(),
                    Style::default()
                        .fg(impact_color(item.impact))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  {}  ", item.impact_note),
                    Style::default().fg(Color::Gray),
                ),
                Span::styled("· i inspect", Style::default().fg(Color::DarkGray)),
            ])
        }),
        ActiveTab::Cache => state.current_cache_bucket().map(|b| {
            Line::from(vec![
                Span::styled(
                    b.impact.badge(),
                    Style::default()
                        .fg(impact_color(b.impact))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  {}  ", b.impact_note),
                    Style::default().fg(Color::Gray),
                ),
                Span::styled("· i inspect", Style::default().fg(Color::DarkGray)),
            ])
        }),
        ActiveTab::Apps => state.current_app_item().map(|item| {
            Line::from(vec![
                Span::styled(
                    item.impact.badge(),
                    Style::default()
                        .fg(impact_color(item.impact))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  {}  ", item.impact_note),
                    Style::default().fg(Color::Gray),
                ),
                Span::styled("· i inspect", Style::default().fg(Color::DarkGray)),
            ])
        }),
    }
    .unwrap_or_else(|| Line::from(""));

    f.render_widget(Paragraph::new(line1), rows[0]);
    f.render_widget(Paragraph::new(line2), rows[1]);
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
        match state.active_tab {
            ActiveTab::Targets => Line::from(vec![
                key_span("Tab"),
                label_span(" switch  "),
                key_span("l"),
                label_span(" lang  "),
                key_span("c"),
                label_span(" kind  "),
                key_span("i"),
                label_span(" inspect  "),
                key_span("Space"),
                label_span(" sel  "),
                key_span("a"),
                label_span(" all  "),
                key_span("t"),
                label_span(" mode  "),
                key_span("Enter"),
                label_span(" clean  "),
                key_span("?"),
                label_span(" help"),
            ]),
            ActiveTab::Cache => Line::from(vec![
                key_span("Tab"),
                label_span(" switch  "),
                key_span("i"),
                label_span(" inspect  "),
                key_span("Space"),
                label_span(" select  "),
                key_span("a"),
                label_span(" all  "),
                key_span("t"),
                label_span(" mode  "),
                key_span("r"),
                label_span(" rescan  "),
                key_span("Enter"),
                label_span(" clean  "),
                key_span("?"),
                label_span(" help"),
            ]),
            ActiveTab::Apps => Line::from(vec![
                key_span("Tab"),
                label_span(" switch  "),
                key_span("c"),
                label_span(" cat  "),
                key_span("/"),
                label_span(" search  "),
                key_span("i"),
                label_span(" inspect  "),
                key_span("Space"),
                label_span(" sel  "),
                key_span("a"),
                label_span(" safe  "),
                key_span("t"),
                label_span(" mode  "),
                key_span("Enter"),
                label_span(" clean  "),
                key_span("?"),
                label_span(" help"),
            ]),
        }
    };

    f.render_widget(Paragraph::new(line), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::apps::{AppCleanerId, AppCleanerInfo, AppScanResult};
    use crate::cache::{CacheBucketInfo, CacheScanResult};
    use crate::cli::CacheBucket;
    use crate::tui::state::tests::{default_opts, sample_item};
    use crate::tui::state::{CleanFeedEntry, CleanFeedStatus, DoneSummary};

    fn render_buffer_text(state: &TuiState) -> String {
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut table_state = TableState::default();
        let now = Instant::now();
        terminal
            .draw(|f| draw_ui(f, state, &mut table_state, None, None, 1_000_000, now))
            .unwrap();
        let buf = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                text.push_str(buf[(x, y)].symbol());
            }
            text.push('\n');
        }
        text
    }

    #[test]
    fn test_backend_renders_all_tabs_and_modals_at_80x24() {
        let now = Instant::now();
        let mut state = TuiState::new(
            vec![sample_item("demo-rs", 1024 * 1024, 999_000, false)],
            default_opts(),
        );
        state.protected_skipped_count = 2;
        state.finish_cache_scan(
            CacheScanResult {
                cargo_home: PathBuf::from("/fake/.cargo"),
                buckets: vec![CacheBucketInfo {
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
                    file_count: 3,
                }],
                total_size_bytes: 4096,
                elapsed_ms: 1,
            },
            now,
        );
        state.finish_apps_scan(
            AppScanResult {
                items: vec![
                    AppCleanerInfo {
                        id: AppCleanerId::XcodeArchives,
                        slug: "xcode-archives",
                        name: "Xcode Archives",
                        category: AppCategory::Apple,
                        impact: CleanImpact::Review,
                        impact_note: "Deletes past .xcarchive builds & dSYMs — CANNOT be auto-regenerated",
                        preserved_note: "Preserves DerivedData (in Caches tab), Archives, DeviceSupport & Simulator devices",
                        description: "archives",
                        detail: "Archives".to_string(),
                        paths: vec![PathBuf::from("/fake/Archives")],
                        path_sizes: Vec::new(),
                        exists: true,
                        is_running: false,
                        size_bytes: 2048,
                        file_count: 4,
                    },
                    AppCleanerInfo {
                        id: AppCleanerId::Playwright,
                        slug: "playwright",
                        name: "Playwright Browsers",
                        category: AppCategory::Browser,
                        impact: CleanImpact::Redownload,
                        impact_note: "Re-run 'npx playwright install'",
                        preserved_note: "Preserves tests",
                        description: "browsers",
                        detail: "ms-playwright".to_string(),
                        paths: vec![PathBuf::from("/fake/pw")],
                        path_sizes: Vec::new(),
                        exists: true,
                        is_running: false,
                        size_bytes: 1024,
                        file_count: 2,
                    },
                ],
                total_size_bytes: 3072,
                safe_size_bytes: 0,
                redownload_size_bytes: 1024,
                review_size_bytes: 2048,
                elapsed_ms: 1,
            },
            now,
        );

        // Targets tab shows skipped counts.
        let targets_out = render_buffer_text(&state);
        assert!(targets_out.contains("demo-rs"));
        assert!(targets_out.contains("2 protected skipped"));

        // Cache tab shows inline impact badge [re-dl].
        state.switch_tab(ActiveTab::Cache, now);
        let cache_out = render_buffer_text(&state);
        assert!(cache_out.contains("cargo/registry-cache"));
        assert!(cache_out.contains("[re-dl]"));

        // Apps tab + Confirm with BOTH Review and Redownload selected shows both warnings.
        state.switch_tab(ActiveTab::Apps, now);
        state.apps_selected.insert(AppCleanerId::XcodeArchives);
        state.apps_selected.insert(AppCleanerId::Playwright);
        let apps_out = render_buffer_text(&state);
        assert!(apps_out.contains("[review!]"));
        assert!(apps_out.contains("[re-dl]"));

        state.modal = TuiModal::Confirm;
        let confirm_out = render_buffer_text(&state);
        assert!(confirm_out.contains("review item(s)"));
        assert!(confirm_out.contains("re-download/re-install item(s)"));

        // Inspect modal wraps long preserved notes without clipping.
        state.modal = TuiModal::Inspect;
        let inspect_out = render_buffer_text(&state);
        assert!(inspect_out.contains("Inspect"));
        assert!(inspect_out.contains("Simulator"));

        // Help, Cleaning, and Done modals render cleanly at 80x24.
        state.modal = TuiModal::Help;
        assert!(render_buffer_text(&state).contains("Help"));

        state.modal = TuiModal::Cleaning {
            completed: 1,
            total: 2,
            freed_bytes: 1024,
            feed: vec![CleanFeedEntry {
                label: "[apple] Xcode Archives".to_string(),
                bytes: 2048,
                status: CleanFeedStatus::Cleaning,
                error: None,
            }],
        };
        assert!(render_buffer_text(&state).contains("Cleaning"));

        state.modal = TuiModal::Done(DoneSummary {
            mode: CleanMode::Permanent,
            label: "app(s)",
            cleaned_count: 2,
            failed_count: 0,
            cancelled_count: 0,
            freed_bytes: 3072,
            elapsed_ms: 12,
        });
        assert!(render_buffer_text(&state).contains("Done"));
    }
}
