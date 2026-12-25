use std::path::Path;

use serde::Serialize;

use crate::apps::{AppCategory, AppCleanItemResult, AppCleanerInfo};
use crate::cache::{CacheBucketInfo, CacheCleanItemResult};
use crate::cleaner::{CleanImpact, CleanItemResult, CleanMode, PathSizeInfo};
use crate::cli::CleanProfile;
use crate::ecosystem::{ArtifactKind, Ecosystem};
use crate::scanner::{ScanWarning, TargetInfo};

const ONE_MIB_200: u64 = 200 * 1024 * 1024;
const ONE_GIB: u64 = 1024 * 1024 * 1024;

/// Lightweight ANSI styling helper that respects color-disable settings.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub enabled: bool,
}

impl Style {
    fn wrap(&self, code: &str, text: &str) -> String {
        if self.enabled {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn bold(&self, text: &str) -> String {
        self.wrap("1", text)
    }

    pub fn dim(&self, text: &str) -> String {
        self.wrap("2", text)
    }

    pub fn green(&self, text: &str) -> String {
        self.wrap("32", text)
    }

    pub fn yellow(&self, text: &str) -> String {
        self.wrap("33", text)
    }

    pub fn red(&self, text: &str) -> String {
        self.wrap("31", text)
    }

    pub fn cyan(&self, text: &str) -> String {
        self.wrap("36", text)
    }

    pub fn size_color(&self, bytes: u64, text: &str) -> String {
        if bytes >= ONE_GIB {
            self.red(text)
        } else if bytes >= ONE_MIB_200 {
            self.yellow(text)
        } else {
            self.cyan(text)
        }
    }

    pub fn ecosystem_color(&self, eco: Ecosystem, text: &str) -> String {
        let code = match eco {
            Ecosystem::Rust => "31",
            Ecosystem::Node => "32",
            Ecosystem::Python => "33",
            Ecosystem::Java => "35",
            Ecosystem::Swift => "36",
            Ecosystem::Go => "36",
            Ecosystem::Cpp => "34",
            Ecosystem::Zig => "33",
            Ecosystem::Flutter => "34",
            Ecosystem::Dotnet => "35",
            Ecosystem::System => "36",
        };
        self.wrap(code, text)
    }

    pub fn category_color(&self, cat: AppCategory, text: &str) -> String {
        let code = match cat {
            AppCategory::Ide => "36",
            AppCategory::Apple => "34",
            AppCategory::Ai => "35",
            AppCategory::Browser => "32",
            AppCategory::Container => "33",
            AppCategory::Tools => "37",
        };
        self.wrap(code, text)
    }

    pub fn impact_color(&self, impact: CleanImpact, text: &str) -> String {
        match impact {
            CleanImpact::Safe => self.green(text),
            CleanImpact::Redownload => self.cyan(text),
            CleanImpact::Review => self.yellow(text),
        }
    }
}

/// Machine-readable report emitted by `xclean --json`.
#[derive(Debug, Serialize)]
pub struct JsonReport {
    pub mode: &'static str,
    pub delete_mode: CleanMode,
    pub profile: CleanProfile,
    pub matched_count: usize,
    pub filtered_out_count: usize,
    pub locked_skipped_count: usize,
    pub protected_skipped_count: usize,
    pub kept_recent_count: usize,
    pub total_size_bytes: u64,
    pub total_reclaimable_bytes: u64,
    pub cleaned_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub freed_bytes: u64,
    pub cancelled: bool,
    pub scan_elapsed_ms: u128,
    pub clean_elapsed_ms: u128,
    pub targets: Vec<TargetInfo>,
    pub results: Vec<CleanItemResult>,
    pub warnings: Vec<ScanWarning>,
}

/// Machine-readable report emitted by `xclean cache --json`.
#[derive(Debug, Serialize)]
pub struct CacheJsonReport {
    pub mode: &'static str,
    pub delete_mode: CleanMode,
    pub cargo_home: String,
    pub total_size_bytes: u64,
    pub cleaned_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub freed_bytes: u64,
    pub scan_elapsed_ms: u128,
    pub clean_elapsed_ms: u128,
    pub buckets: Vec<CacheBucketInfo>,
    pub results: Vec<CacheCleanItemResult>,
}

/// Machine-readable report emitted by `xclean apps --json`.
#[derive(Debug, Serialize)]
pub struct AppsJsonReport {
    pub mode: &'static str,
    pub delete_mode: CleanMode,
    pub total_size_bytes: u64,
    pub safe_size_bytes: u64,
    pub redownload_size_bytes: u64,
    pub review_size_bytes: u64,
    pub redownload_skipped_count: usize,
    pub review_skipped_count: usize,
    pub cleaned_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub freed_bytes: u64,
    pub scan_elapsed_ms: u128,
    pub clean_elapsed_ms: u128,
    pub apps: Vec<AppCleanerInfo>,
    pub results: Vec<AppCleanItemResult>,
}

/// Formats a byte count using 1024-based units (`B`, `KB`, `MB`, `GB`, `TB`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }

    let mut value = bytes as f64;
    let mut unit_idx = 0usize;
    while value >= 1024.0 && unit_idx < UNITS.len() - 1 {
        value /= 1024.0;
        unit_idx += 1;
    }

    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit_idx])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit_idx])
    } else {
        format!("{value:.2} {}", UNITS[unit_idx])
    }
}

/// Formats a UNIX timestamp as a relative age string.
pub fn format_age(last_modified_secs: Option<u64>, now_secs: u64) -> String {
    let Some(ts) = last_modified_secs else {
        return "unknown".to_string();
    };

    let age = now_secs.saturating_sub(ts);
    if age < 60 {
        "just now".to_string()
    } else if age < 3600 {
        format!("{}m ago", age / 60)
    } else if age < 86_400 {
        format!("{}h ago", age / 3600)
    } else {
        format!("{}d ago", age / 86_400)
    }
}

/// Formats elapsed milliseconds concisely for human display.
pub fn format_duration_ms(ms: u128) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.2}s", (ms as f64) / 1000.0)
    }
}

/// Builds a proportional Unicode usage bar of the given width.
pub fn size_bar(value: u64, max_value: u64, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if max_value == 0 || value == 0 {
        return "░".repeat(width);
    }

    let ratio = (value as f64 / max_value as f64).clamp(0.0, 1.0);
    let filled = ((ratio * width as f64).round() as usize).max(1).min(width);
    format!("{}{}", "█".repeat(filled), "░".repeat(width - filled))
}

/// Formats `path` relative to `cwd` if inside it, otherwise relative to `home`
/// with a leading `~`, falling back to the full display path.
pub fn display_compact_path(path: &Path, cwd: Option<&Path>, home: Option<&Path>) -> String {
    if let Some(base) = cwd
        && let Ok(rel) = path.strip_prefix(base)
        && !rel.as_os_str().is_empty()
    {
        return rel.display().to_string();
    }

    if let Some(base) = home
        && let Ok(rel) = path.strip_prefix(base)
        && !rel.as_os_str().is_empty()
    {
        return Path::new("~").join(rel).display().to_string();
    }

    path.display().to_string()
}

/// Renders an upgraded summary table with usage bars, ecosystem badges, and artifact paths.
pub fn render_target_table(
    targets: &[TargetInfo],
    cwd: Option<&Path>,
    home: Option<&Path>,
    now_secs: u64,
    style: &Style,
) -> String {
    const BAR_W: usize = 8;
    let max_bytes = targets
        .iter()
        .map(|t| t.reclaimable_bytes)
        .max()
        .unwrap_or(0);

    let rows: Vec<_> = targets
        .iter()
        .map(|t| {
            let size = format_bytes(t.reclaimable_bytes);
            let bar = size_bar(t.reclaimable_bytes, max_bytes, BAR_W);
            let lang = t.ecosystem.short_label().to_string();
            let files = t.file_count.to_string();
            let modified = format_age(t.last_modified_secs, now_secs);

            let mut tags = Vec::new();
            if t.kind == ArtifactKind::Deps {
                tags.push("deps");
            }
            if t.is_workspace {
                tags.push("ws");
            }
            if t.is_custom_target_dir {
                tags.push("custom");
            }
            if t.is_locked {
                tags.push("locked");
            }
            let project = if tags.is_empty() {
                t.project_name.clone()
            } else {
                format!("{} [{}]", t.project_name, tags.join(","))
            };

            let display_path = if t.artifact_paths.len() == 1 {
                display_compact_path(&t.target_path, cwd, home)
            } else {
                format!(
                    "{} ({})",
                    display_compact_path(&t.project_path, cwd, home),
                    t.artifact_summary
                )
            };

            (
                t.reclaimable_bytes,
                t.ecosystem,
                size,
                bar,
                lang,
                files,
                modified,
                project,
                display_path,
            )
        })
        .collect();

    let size_w = rows
        .iter()
        .map(|r| r.2.len())
        .max()
        .unwrap_or(0)
        .max("SIZE".len());
    let lang_w = rows
        .iter()
        .map(|r| r.4.len())
        .max()
        .unwrap_or(0)
        .max("LANG".len());
    let files_w = rows
        .iter()
        .map(|r| r.5.len())
        .max()
        .unwrap_or(0)
        .max("FILES".len());
    let mod_w = rows
        .iter()
        .map(|r| r.6.len())
        .max()
        .unwrap_or(0)
        .max("MODIFIED".len());
    let proj_w = rows
        .iter()
        .map(|r| r.7.len())
        .max()
        .unwrap_or(0)
        .max("PROJECT".len())
        .min(28);

    let mut out = String::new();
    let header = format!(
        "{:>size_w$}  {:<BAR_W$}  {:<lang_w$}  {:>files_w$}  {:>mod_w$}  {:<proj_w$}  {}",
        "SIZE", "USAGE", "LANG", "FILES", "MODIFIED", "PROJECT", "TARGET"
    );
    out.push_str(&style.bold(&header));
    out.push('\n');

    let sep_len = size_w + BAR_W + lang_w + files_w + mod_w + proj_w + 12 + "TARGET".len();
    out.push_str(&style.dim(&"─".repeat(sep_len)));
    out.push('\n');

    for (bytes, eco, size, bar, lang, files, modified, project, target) in rows {
        let size_col = style.size_color(bytes, &format!("{size:>size_w$}"));
        let bar_col = style.size_color(bytes, &bar);
        let lang_col = style.ecosystem_color(eco, &format!("{lang:<lang_w$}"));
        let files_col = format!("{files:>files_w$}");
        let mod_col = style.dim(&format!("{modified:>mod_w$}"));
        let proj_text = truncate_display(&project, proj_w);
        let proj_col = format!("{proj_text:<proj_w$}");
        out.push_str(&format!(
            "{size_col}  {bar_col}  {lang_col}  {files_col}  {mod_col}  {proj_col}  {target}\n"
        ));
    }

    out
}

/// Renders a summary table for global developer cache buckets.
pub fn render_cache_table(buckets: &[CacheBucketInfo], style: &Style) -> String {
    const BAR_W: usize = 8;
    let max_bytes = buckets.iter().map(|b| b.size_bytes).max().unwrap_or(0);

    let rows: Vec<_> = buckets
        .iter()
        .map(|b| {
            let size = if b.exists {
                format_bytes(b.size_bytes)
            } else {
                "-".to_string()
            };
            let bar = size_bar(b.size_bytes, max_bytes, BAR_W);
            let lang = b.ecosystem.short_label().to_string();
            let impact = b.impact.short_label().to_string();
            let files = if b.exists {
                b.file_count.to_string()
            } else {
                "0".to_string()
            };
            (
                b.size_bytes,
                b.ecosystem,
                b.impact,
                size,
                bar,
                lang,
                impact,
                files,
                b.id.to_string(),
                b.impact_note.to_string(),
            )
        })
        .collect();

    let size_w = rows
        .iter()
        .map(|r| r.3.len())
        .max()
        .unwrap_or(0)
        .max("SIZE".len());
    let lang_w = rows
        .iter()
        .map(|r| r.5.len())
        .max()
        .unwrap_or(0)
        .max("LANG".len());
    let imp_w = rows
        .iter()
        .map(|r| r.6.len())
        .max()
        .unwrap_or(0)
        .max("IMPACT".len());
    let files_w = rows
        .iter()
        .map(|r| r.7.len())
        .max()
        .unwrap_or(0)
        .max("FILES".len());
    let name_w = rows
        .iter()
        .map(|r| r.8.len())
        .max()
        .unwrap_or(0)
        .max("BUCKET".len());

    let mut out = String::new();
    let header = format!(
        "{:>size_w$}  {:<BAR_W$}  {:<lang_w$}  {:<imp_w$}  {:>files_w$}  {:<name_w$}  {}",
        "SIZE", "USAGE", "LANG", "IMPACT", "FILES", "BUCKET", "WHAT HAPPENS"
    );
    out.push_str(&style.bold(&header));
    out.push('\n');

    let sep_len = size_w + BAR_W + lang_w + imp_w + files_w + name_w + 12 + "WHAT HAPPENS".len();
    out.push_str(&style.dim(&"─".repeat(sep_len)));
    out.push('\n');

    for (bytes, eco, impact, size, bar, lang, imp_s, files, bucket, note) in rows {
        let size_col = if bytes == 0 {
            style.dim(&format!("{size:>size_w$}"))
        } else {
            style.size_color(bytes, &format!("{size:>size_w$}"))
        };
        let bar_col = if bytes == 0 {
            style.dim(&bar)
        } else {
            style.size_color(bytes, &bar)
        };
        let lang_col = style.ecosystem_color(eco, &format!("{lang:<lang_w$}"));
        let imp_col = style.impact_color(impact, &format!("{imp_s:<imp_w$}"));
        out.push_str(&format!(
            "{size_col}  {bar_col}  {lang_col}  {imp_col}  {files:>files_w$}  {bucket:<name_w$}  {}\n",
            style.dim(&note)
        ));
    }

    out
}

/// Renders a summary table for developer software cache cleaners.
pub fn render_apps_table(items: &[AppCleanerInfo], style: &Style) -> String {
    const BAR_W: usize = 8;
    let max_bytes = items.iter().map(|i| i.size_bytes).max().unwrap_or(0);

    let rows: Vec<_> = items
        .iter()
        .map(|i| {
            let size = if i.exists {
                format_bytes(i.size_bytes)
            } else {
                "-".to_string()
            };
            let bar = size_bar(i.size_bytes, max_bytes, BAR_W);
            let cat = i.category.short_label().to_string();
            let impact = i.impact.short_label().to_string();
            let files = if i.exists {
                i.file_count.to_string()
            } else {
                "0".to_string()
            };
            let app = if i.is_running {
                format!("{} [running]", i.slug)
            } else {
                i.slug.to_string()
            };
            (
                i.size_bytes,
                i.category,
                i.impact,
                i.is_running,
                size,
                bar,
                cat,
                impact,
                files,
                app,
                i.impact_note.to_string(),
            )
        })
        .collect();

    let size_w = rows
        .iter()
        .map(|r| r.4.len())
        .max()
        .unwrap_or(0)
        .max("SIZE".len());
    let cat_w = rows
        .iter()
        .map(|r| r.6.len())
        .max()
        .unwrap_or(0)
        .max("CATEGORY".len());
    let imp_w = rows
        .iter()
        .map(|r| r.7.len())
        .max()
        .unwrap_or(0)
        .max("IMPACT".len());
    let files_w = rows
        .iter()
        .map(|r| r.8.len())
        .max()
        .unwrap_or(0)
        .max("FILES".len());
    let app_w = rows
        .iter()
        .map(|r| r.9.len())
        .max()
        .unwrap_or(0)
        .max("APP".len());

    let mut out = String::new();
    let header = format!(
        "{:>size_w$}  {:<BAR_W$}  {:<cat_w$}  {:<imp_w$}  {:>files_w$}  {:<app_w$}  {}",
        "SIZE", "USAGE", "CATEGORY", "IMPACT", "FILES", "APP", "WHAT HAPPENS"
    );
    out.push_str(&style.bold(&header));
    out.push('\n');

    let sep_len = size_w + BAR_W + cat_w + imp_w + files_w + app_w + 12 + "WHAT HAPPENS".len();
    out.push_str(&style.dim(&"─".repeat(sep_len)));
    out.push('\n');

    for (bytes, cat, impact, is_running, size, bar, cat_s, imp_s, files, app, note) in rows {
        let size_col = if bytes == 0 {
            style.dim(&format!("{size:>size_w$}"))
        } else {
            style.size_color(bytes, &format!("{size:>size_w$}"))
        };
        let bar_col = if bytes == 0 {
            style.dim(&bar)
        } else {
            style.size_color(bytes, &bar)
        };
        let cat_col = style.category_color(cat, &format!("{cat_s:<cat_w$}"));
        let imp_col = style.impact_color(impact, &format!("{imp_s:<imp_w$}"));
        let app_padded = format!("{app:<app_w$}");
        let app_col = if is_running {
            style.yellow(&app_padded)
        } else {
            app_padded
        };
        out.push_str(&format!(
            "{size_col}  {bar_col}  {cat_col}  {imp_col}  {files:>files_w$}  {app_col}  {}\n",
            style.dim(&note)
        ));
    }

    out
}

/// Formats exact directory paths and sizes for verbose inspection output.
pub fn render_verbose_paths(paths: &[PathSizeInfo], home: Option<&Path>, style: &Style) -> String {
    let mut out = String::new();
    for entry in paths {
        let compact = display_compact_path(&entry.path, None, home);
        let size = format_bytes(entry.size_bytes);
        out.push_str(&format!(
            "    {}  {}\n",
            style.cyan(&format!("{size:>9}")),
            style.dim(&compact)
        ));
    }
    out
}

fn truncate_display(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::CacheBucket;
    use crate::scanner::ProfileBreakdown;
    use std::path::PathBuf;

    #[test]
    fn formats_bytes_human_readably() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(15 * 1024 * 1024), "15.0 MB");
        assert_eq!(format_bytes(256 * 1024 * 1024), "256 MB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GB");
    }

    #[test]
    fn formats_age_duration_and_bars() {
        let now = 1_000_000;
        assert_eq!(format_age(None, now), "unknown");
        assert_eq!(format_age(Some(now - 10), now), "just now");
        assert_eq!(format_age(Some(now - 180), now), "3m ago");
        assert_eq!(format_age(Some(now - 7200), now), "2h ago");
        assert_eq!(format_age(Some(now - 3 * 86_400), now), "3d ago");
        assert_eq!(format_duration_ms(42), "42ms");
        assert_eq!(format_duration_ms(1250), "1.25s");

        assert_eq!(size_bar(0, 100, 8), "░░░░░░░░");
        assert_eq!(size_bar(100, 100, 8), "████████");
        assert_eq!(size_bar(50, 100, 8), "████░░░░");
        assert_eq!(size_bar(1, 100, 8), "█░░░░░░░");
    }

    #[test]
    fn renders_target_and_cache_tables() {
        let now = 1_000_000;
        let work = PathBuf::from("work");
        let app_target = work.join("app").join("target");
        let targets = vec![TargetInfo {
            ecosystem: Ecosystem::Rust,
            kind: ArtifactKind::Build,
            impact: CleanImpact::Safe,
            impact_note: "Auto-rebuilt locally",
            preserved_note: "Preserves Cargo.toml",
            target_path: app_target.clone(),
            artifact_paths: vec![app_target],
            artifact_sizes: Vec::new(),
            artifact_summary: "target".to_string(),
            project_path: work.join("app"),
            project_name: "app".to_string(),
            is_workspace: true,
            is_custom_target_dir: false,
            is_locked: false,
            size_bytes: 2048,
            reclaimable_bytes: 2048,
            file_count: 12,
            last_modified_secs: Some(now - 86_400),
            breakdown: ProfileBreakdown::default(),
        }];
        let table = render_target_table(
            &targets,
            Some(&work),
            Some(Path::new("home")),
            now,
            &Style { enabled: false },
        );
        let normalized_table = table.replace('\\', "/");
        assert!(normalized_table.contains("USAGE"));
        assert!(normalized_table.contains("LANG"));
        assert!(normalized_table.contains("rust"));
        assert!(normalized_table.contains("app [ws]"));
        assert!(normalized_table.contains("app/target"));

        let cache_table = render_cache_table(
            &[CacheBucketInfo {
                ecosystem: Ecosystem::Rust,
                bucket: CacheBucket::CargoRegistryCache,
                id: CacheBucket::CargoRegistryCache.id(),
                label: CacheBucket::CargoRegistryCache.label(),
                impact: CleanImpact::Redownload,
                impact_note: CacheBucket::CargoRegistryCache.impact_note(),
                preserved_note: CacheBucket::CargoRegistryCache.preserved_note(),
                path: PathBuf::from("cargo").join("registry").join("cache"),
                exists: true,
                size_bytes: 4096,
                file_count: 3,
            }],
            &Style { enabled: false },
        );
        assert!(cache_table.contains("cargo/registry-cache"));
        assert!(cache_table.contains("IMPACT"));
        assert!(cache_table.contains("re-dl"));
        assert!(cache_table.contains("4.00 KB"));
    }

    #[test]
    fn renders_apps_table_with_impact_and_running_badge() {
        let table = render_apps_table(
            &[
                AppCleanerInfo {
                    id: crate::apps::AppCleanerId::Vscode,
                    slug: "vscode",
                    name: "VS Code",
                    category: AppCategory::Ide,
                    impact: CleanImpact::Safe,
                    impact_note: "Auto-rebuilt on next launch",
                    preserved_note: "Preserves settings",
                    description: "Caches & logs",
                    detail: "Cache, logs".to_string(),
                    paths: vec![PathBuf::from("/tmp/vscode")],
                    path_sizes: Vec::new(),
                    exists: true,
                    is_running: true,
                    size_bytes: 2048,
                    file_count: 5,
                },
                AppCleanerInfo {
                    id: crate::apps::AppCleanerId::XcodeArchives,
                    slug: "xcode-archives",
                    name: "Xcode Archives",
                    category: AppCategory::Apple,
                    impact: CleanImpact::Review,
                    impact_note: "CANNOT be auto-regenerated",
                    preserved_note: "Keep for dSYMs",
                    description: "Archived app builds",
                    detail: "Archives".to_string(),
                    paths: vec![PathBuf::from("/tmp/archives")],
                    path_sizes: Vec::new(),
                    exists: true,
                    is_running: false,
                    size_bytes: 1024 * 1024,
                    file_count: 12,
                },
            ],
            &Style { enabled: false },
        );
        assert!(table.contains("CATEGORY"));
        assert!(table.contains("IMPACT"));
        assert!(table.contains("vscode [running]"));
        assert!(table.contains("xcode-archives"));
        assert!(table.contains("review!"));
        assert!(table.contains("safe"));
        assert!(table.contains("CANNOT be auto-regenerated"));
    }

    #[test]
    fn formats_compact_paths_with_cwd_and_home() {
        let home = PathBuf::from("home_root");
        let cwd = home.join("current");
        let other = PathBuf::from("other_root").join("app").join("target");

        assert_eq!(
            display_compact_path(&cwd.join("target"), Some(&cwd), Some(&home)),
            "target"
        );
        assert_eq!(
            display_compact_path(
                &home.join("workspace").join("app").join("target"),
                Some(&cwd),
                Some(&home)
            )
            .replace('\\', "/"),
            "~/workspace/app/target"
        );
        assert_eq!(
            display_compact_path(&other, Some(&cwd), Some(&home)),
            other.display().to_string()
        );
    }
}
