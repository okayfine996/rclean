use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::{self, OpenOptions, TryLockError};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::Serialize;
use walkdir::WalkDir;

use crate::cli::{CleanProfile, SortField};

const ALWAYS_SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "__pycache__",
    "Pods",
    "DerivedData",
];
const HOME_SKIP_DIRS: &[&str] = &[
    "Library",
    "Applications",
    "Movies",
    "Music",
    "Pictures",
    "Photos",
    "Public",
    "Downloads",
    "AppData",
    "Application Data",
    "Contacts",
    "Favorites",
    "Links",
    "Saved Games",
    "Searches",
    "Videos",
    "VirtualBox VMs",
    "Parallels",
    "OrbStack",
];
const SECONDS_PER_DAY: u64 = 86_400;

/// Configuration for scanning directories for Rust Cargo build targets.
#[derive(Debug, Clone)]
pub struct ScanConfig {
    pub roots: Vec<PathBuf>,
    pub max_depth: Option<usize>,
    pub min_size: Option<u64>,
    pub older_than_days: Option<u64>,
    pub keep_recent: Option<usize>,
    pub excludes: Vec<String>,
    pub protected_paths: Vec<PathBuf>,
    pub include_hidden: bool,
    pub include_locked: bool,
    pub profile: CleanProfile,
    pub sort: SortField,
}

/// Breakdown of disk usage by subdirectory inside a `target` folder.
///
/// Note: `incremental_bytes` tracks files inside any `incremental/` subdirectory
/// (which also belong to `debug_bytes`/`release_bytes`/`other_bytes`), so callers
/// should use `TargetInfo::size_bytes` for the true total.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ProfileBreakdown {
    pub debug_bytes: u64,
    pub release_bytes: u64,
    pub doc_bytes: u64,
    pub incremental_bytes: u64,
    pub other_bytes: u64,
}

impl ProfileBreakdown {
    pub fn bytes_for(&self, profile: CleanProfile, total_bytes: u64) -> u64 {
        match profile {
            CleanProfile::All => total_bytes,
            CleanProfile::Debug => self.debug_bytes,
            CleanProfile::Release => self.release_bytes,
            CleanProfile::Doc => self.doc_bytes,
            CleanProfile::Incremental => self.incremental_bytes,
        }
    }
}

/// Metadata collected for a single verified Rust build target directory.
#[derive(Debug, Clone, Serialize)]
pub struct TargetInfo {
    pub target_path: PathBuf,
    pub project_path: PathBuf,
    pub project_name: String,
    pub is_workspace: bool,
    pub is_custom_target_dir: bool,
    pub is_locked: bool,
    pub size_bytes: u64,
    pub reclaimable_bytes: u64,
    pub file_count: u64,
    pub last_modified_secs: Option<u64>,
    pub breakdown: ProfileBreakdown,
}

/// Non-fatal issue encountered while traversing or inspecting paths.
#[derive(Debug, Clone, Serialize)]
pub struct ScanWarning {
    pub path: PathBuf,
    pub message: String,
}

/// Full outcome of a scan pass.
#[derive(Debug, Clone)]
pub struct ScanResult {
    pub targets: Vec<TargetInfo>,
    pub warnings: Vec<ScanWarning>,
    pub filtered_out_count: usize,
    pub locked_skipped_count: usize,
    pub protected_skipped_count: usize,
    pub kept_recent_count: usize,
    pub total_size_bytes: u64,
    pub total_reclaimable_bytes: u64,
    pub cancelled: bool,
    pub elapsed_ms: u128,
}

#[derive(Debug, Clone)]
struct DiscoveredTarget {
    target_path: PathBuf,
    project_path: PathBuf,
    is_custom_target_dir: bool,
}

/// Returns `true` only if `path` is a real directory (not a symlink) named
/// `target` whose parent directory contains a `Cargo.toml` file.
pub fn is_rust_target_dir(path: &Path) -> bool {
    let project_path = resolve_project_path(path);
    is_valid_target_dir(path, &project_path, false)
}

/// Verifies that `target_path` is safe to clean as a Rust build directory.
pub fn is_valid_target_dir(target_path: &Path, project_path: &Path, is_custom: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(target_path) else {
        return false;
    };

    if !meta.file_type().is_dir() {
        return false;
    }

    if !project_path.join("Cargo.toml").is_file() {
        return false;
    }

    if !is_custom {
        if target_path.file_name() != Some(OsStr::new("target")) {
            return false;
        }
        let parent = target_path.parent().unwrap_or_else(|| Path::new(""));
        let normalized_parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        let normalized_project = if project_path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            project_path
        };

        if normalized_parent == normalized_project {
            return true;
        }

        // Fall back to canonical comparison when one path is relative and the other is absolute.
        if let (Ok(cp), Ok(cproj)) = (
            fs::canonicalize(normalized_parent),
            fs::canonicalize(normalized_project),
        ) {
            return cp == cproj;
        }
        return false;
    }

    // Custom target-dir safety checks: never allow filesystem root or an ancestor of the project.
    let Ok(canon_target) = fs::canonicalize(target_path) else {
        return false;
    };
    if canon_target.parent().is_none() {
        return false;
    }

    if let Ok(canon_project) = fs::canonicalize(project_path)
        && canon_project.starts_with(&canon_target)
    {
        return false;
    }

    true
}

/// Checks whether Cargo currently holds an active exclusive lock on `.cargo-lock`.
pub fn is_target_locked(target_path: &Path) -> bool {
    let lock_path = target_path.join(".cargo-lock");
    let Ok(meta) = fs::symlink_metadata(&lock_path) else {
        return false;
    };
    if !meta.file_type().is_file() {
        return false;
    }

    let Ok(file) = OpenOptions::new().read(true).write(true).open(&lock_path) else {
        return false;
    };

    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(_)) => false,
    }
}

/// Matches `pattern` against `text`.
///
/// If `pattern` contains `*`, performs wildcard glob matching where `*`
/// matches zero or more characters. Otherwise checks exact or substring match.
pub fn matches_pattern(pattern: &str, text: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }

    if !pattern.contains('*') {
        return text == pattern || text.contains(pattern);
    }

    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_idx = Some(pi);
            match_ti = ti;
            pi += 1;
        } else if let Some(s) = star_idx {
            pi = s + 1;
            match_ti += 1;
            ti = match_ti;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }

    pi == p.len()
}

/// Incremental event emitted during [`scan_targets_streaming`].
#[derive(Debug, Clone)]
pub enum ScanProgress {
    /// Directory currently being traversed (throttled).
    Visiting(PathBuf),
    /// A target directory finished sizing and passed initial checks.
    Found(TargetInfo),
}

/// Scans configured roots using default CLI filtering (locked targets excluded unless `--include-locked`).
pub fn scan_targets(config: &ScanConfig, cancel: &AtomicBool) -> ScanResult {
    scan_targets_with_options(config, cancel, false)
}

/// Scans configured roots, inspects discovered targets in parallel, and applies
/// filtering, protection rules, and sorting.
///
/// When `keep_locked_in_list` is `true` (used by the interactive TUI), locked
/// targets are retained in `targets` with `is_locked = true` so the UI can
/// show them as unavailable rather than silently hiding them.
pub fn scan_targets_with_options(
    config: &ScanConfig,
    cancel: &AtomicBool,
    keep_locked_in_list: bool,
) -> ScanResult {
    scan_targets_streaming(config, cancel, keep_locked_in_list, |_| {})
}

/// Scans configured roots like [`scan_targets_with_options`] while streaming
/// [`ScanProgress`] events so interactive UIs can render live progress.
pub fn scan_targets_streaming<F>(
    config: &ScanConfig,
    cancel: &AtomicBool,
    keep_locked_in_list: bool,
    on_progress: F,
) -> ScanResult
where
    F: Fn(ScanProgress) + Send + Sync,
{
    let start = Instant::now();
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let (discovered, mut warnings, mut cancelled) = discover_targets(config, cancel, &on_progress);
    if cancelled {
        return ScanResult {
            targets: Vec::new(),
            warnings,
            filtered_out_count: 0,
            locked_skipped_count: 0,
            protected_skipped_count: 0,
            kept_recent_count: 0,
            total_size_bytes: 0,
            total_reclaimable_bytes: 0,
            cancelled: true,
            elapsed_ms: start.elapsed().as_millis(),
        };
    }

    let inspected: Vec<Option<(TargetInfo, Vec<ScanWarning>)>> = discovered
        .into_par_iter()
        .map(|item| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let (info, item_warnings) = inspect_target(item, config.profile);
            let skip_protected = is_protected(&info, &config.protected_paths);
            let skip_locked = info.is_locked && !config.include_locked && !keep_locked_in_list;
            let skip_empty_profile =
                config.profile != CleanProfile::All && info.reclaimable_bytes == 0;
            if !skip_protected && !skip_locked && !skip_empty_profile {
                on_progress(ScanProgress::Found(info.clone()));
            }
            Some((info, item_warnings))
        })
        .collect();

    let mut candidates = Vec::new();
    let mut protected_skipped_count = 0usize;
    let mut locked_skipped_count = 0usize;
    let mut filtered_out_count = 0usize;

    for opt in inspected {
        let Some((info, item_warnings)) = opt else {
            cancelled = true;
            continue;
        };
        warnings.extend(item_warnings);

        if is_protected(&info, &config.protected_paths) {
            protected_skipped_count += 1;
            continue;
        }

        if info.is_locked && !config.include_locked {
            locked_skipped_count += 1;
            if !keep_locked_in_list {
                continue;
            }
        }

        if config.profile != CleanProfile::All && info.reclaimable_bytes == 0 {
            filtered_out_count += 1;
            continue;
        }

        candidates.push(info);
    }

    if cancel.load(Ordering::Relaxed) {
        cancelled = true;
    }

    // Apply --keep-recent across unlocked candidates before size/age filters.
    let mut kept_recent_count = 0usize;
    if let Some(keep_n) = config.keep_recent
        && keep_n > 0
        && !candidates.is_empty()
    {
        let mut by_recency: Vec<usize> = (0..candidates.len()).collect();
        by_recency.sort_by(|&a, &b| {
            candidates[b]
                .last_modified_secs
                .cmp(&candidates[a].last_modified_secs)
                .then_with(|| candidates[a].target_path.cmp(&candidates[b].target_path))
        });

        let protected_indices: HashSet<usize> = by_recency.into_iter().take(keep_n).collect();
        let mut remaining = Vec::with_capacity(candidates.len());
        for (idx, item) in candidates.into_iter().enumerate() {
            if protected_indices.contains(&idx) {
                kept_recent_count += 1;
            } else {
                remaining.push(item);
            }
        }
        candidates = remaining;
    }

    let mut targets = Vec::new();
    for info in candidates {
        if let Some(min_size) = config.min_size
            && info.reclaimable_bytes < min_size
        {
            filtered_out_count += 1;
            continue;
        }

        if let Some(older_than_days) = config.older_than_days {
            let cutoff = now_secs.saturating_sub(older_than_days.saturating_mul(SECONDS_PER_DAY));
            match info.last_modified_secs {
                Some(ts) if ts <= cutoff => {}
                _ => {
                    filtered_out_count += 1;
                    continue;
                }
            }
        }

        targets.push(info);
    }

    sort_targets(&mut targets, config.sort);

    let total_size_bytes = targets.iter().map(|t| t.size_bytes).sum();
    let total_reclaimable_bytes = targets.iter().map(|t| t.reclaimable_bytes).sum();

    ScanResult {
        targets,
        warnings,
        filtered_out_count,
        locked_skipped_count,
        protected_skipped_count,
        kept_recent_count,
        total_size_bytes,
        total_reclaimable_bytes,
        cancelled,
        elapsed_ms: start.elapsed().as_millis(),
    }
}

/// Sorts targets in-place according to the requested [`SortField`].
pub fn sort_targets(targets: &mut [TargetInfo], sort: SortField) {
    targets.sort_by(|a, b| match sort {
        SortField::Size => b
            .reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| a.target_path.cmp(&b.target_path)),
        SortField::Age => a
            .last_modified_secs
            .cmp(&b.last_modified_secs)
            .then_with(|| b.reclaimable_bytes.cmp(&a.reclaimable_bytes)),
        SortField::Name => a
            .project_name
            .to_ascii_lowercase()
            .cmp(&b.project_name.to_ascii_lowercase())
            .then_with(|| a.target_path.cmp(&b.target_path)),
        SortField::Files => b
            .file_count
            .cmp(&a.file_count)
            .then_with(|| b.reclaimable_bytes.cmp(&a.reclaimable_bytes)),
    });
}

fn is_protected(info: &TargetInfo, protected_paths: &[PathBuf]) -> bool {
    if protected_paths.is_empty() {
        return false;
    }

    let canon_target =
        fs::canonicalize(&info.target_path).unwrap_or_else(|_| info.target_path.clone());
    let canon_project =
        fs::canonicalize(&info.project_path).unwrap_or_else(|_| info.project_path.clone());

    protected_paths.iter().any(|protected| {
        canon_target == *protected
            || canon_project == *protected
            || canon_project.starts_with(protected)
    })
}

fn discover_targets<F>(
    config: &ScanConfig,
    cancel: &AtomicBool,
    on_progress: &F,
) -> (Vec<DiscoveredTarget>, Vec<ScanWarning>, bool)
where
    F: Fn(ScanProgress) + Sync,
{
    let mut warnings = Vec::new();
    let mut seen_canonical = HashSet::new();
    let mut targets = Vec::new();
    let mut cancelled = false;
    let mut visited = 0usize;
    let home_dir = dirs::home_dir().map(|h| fs::canonicalize(&h).unwrap_or(h));

    for root in &config.roots {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }

        if is_rust_target_dir(root) {
            let key = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
            if seen_canonical.insert(key) {
                targets.push(DiscoveredTarget {
                    target_path: root.clone(),
                    project_path: resolve_project_path(root),
                    is_custom_target_dir: false,
                });
            }
            continue;
        }

        let mut walker = WalkDir::new(root).follow_links(false);
        if let Some(max_depth) = config.max_depth {
            walker = walker.max_depth(max_depth);
        }

        let mut it = walker.into_iter();
        while let Some(res) = it.next() {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }

            let entry = match res {
                Ok(entry) => entry,
                Err(err) => {
                    let path = err.path().unwrap_or(root).to_path_buf();
                    warnings.push(ScanWarning {
                        path,
                        message: err.to_string(),
                    });
                    continue;
                }
            };

            if !entry.file_type().is_dir() {
                continue;
            }

            visited = visited.wrapping_add(1);
            if visited % 32 == 1 {
                on_progress(ScanProgress::Visiting(entry.path().to_path_buf()));
            }

            if entry.depth() > 0 {
                let dir_name = entry.file_name().to_string_lossy();
                let rel_path = entry
                    .path()
                    .strip_prefix(root)
                    .unwrap_or(entry.path())
                    .to_string_lossy();

                if is_home_system_dir(entry.path(), home_dir.as_deref())
                    || should_skip_dir(&dir_name, &rel_path, config)
                {
                    it.skip_current_dir();
                    continue;
                }
            }

            // Detect custom build.target-dir configured in .cargo/config.toml.
            if entry.path().join("Cargo.toml").is_file()
                && let Some(custom_target) = read_custom_target_dir(entry.path())
                && is_valid_target_dir(&custom_target, entry.path(), true)
            {
                let key =
                    fs::canonicalize(&custom_target).unwrap_or_else(|_| custom_target.clone());
                if seen_canonical.insert(key) {
                    targets.push(DiscoveredTarget {
                        target_path: custom_target,
                        project_path: entry.path().to_path_buf(),
                        is_custom_target_dir: true,
                    });
                }
            }

            if is_rust_target_dir(entry.path()) {
                let path = entry.into_path();
                let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if seen_canonical.insert(key) {
                    let project_path = resolve_project_path(&path);
                    targets.push(DiscoveredTarget {
                        target_path: path,
                        project_path,
                        is_custom_target_dir: false,
                    });
                }
                it.skip_current_dir();
            }
        }
    }

    (targets, warnings, cancelled)
}

fn read_custom_target_dir(project_path: &Path) -> Option<PathBuf> {
    let candidates = [
        project_path.join(".cargo/config.toml"),
        project_path.join(".cargo/config"),
    ];

    let content = candidates.iter().find_map(|p| fs::read_to_string(p).ok())?;
    let parsed: toml::Value = toml::from_str(&content).ok()?;
    let raw_target = parsed
        .get("build")
        .and_then(|b| b.get("target-dir"))
        .and_then(|v| v.as_str())?
        .trim();

    if raw_target.is_empty() {
        return None;
    }

    let target_path = PathBuf::from(raw_target);
    if target_path.is_absolute() {
        Some(target_path)
    } else {
        Some(project_path.join(target_path))
    }
}

/// Returns `true` if `entry_path` is a direct child of `home_dir` matching an
/// OS system, application, or media folder that should be skipped by default.
pub fn is_home_system_dir(entry_path: &Path, home_dir: Option<&Path>) -> bool {
    let Some(home) = home_dir else {
        return false;
    };

    let Some(name) = entry_path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };

    if !HOME_SKIP_DIRS.contains(&name) {
        return false;
    }

    let Some(parent) = entry_path.parent() else {
        return false;
    };

    if parent == home {
        return true;
    }

    match (fs::canonicalize(parent), fs::canonicalize(home)) {
        (Ok(cp), Ok(ch)) => cp == ch,
        _ => false,
    }
}

fn should_skip_dir(dir_name: &str, rel_path: &str, config: &ScanConfig) -> bool {
    if ALWAYS_SKIP_DIRS.contains(&dir_name) {
        return true;
    }

    if !config.include_hidden && dir_name.starts_with('.') {
        return true;
    }

    config
        .excludes
        .iter()
        .any(|pattern| matches_pattern(pattern, dir_name) || matches_pattern(pattern, rel_path))
}

fn inspect_target(
    discovered: DiscoveredTarget,
    profile: CleanProfile,
) -> (TargetInfo, Vec<ScanWarning>) {
    let target_path = discovered.target_path;
    let project_path = discovered.project_path;
    let mut warnings = Vec::new();
    let mut size_bytes = 0u64;
    let mut file_count = 0u64;
    let mut breakdown = ProfileBreakdown::default();
    let mut latest_file_mtime: Option<SystemTime> = None;

    #[cfg(unix)]
    let mut seen_hardlinks: HashSet<(u64, u64)> = HashSet::new();

    for res in WalkDir::new(&target_path).follow_links(false) {
        let entry = match res {
            Ok(entry) => entry,
            Err(err) => {
                let path = err.path().unwrap_or(&target_path).to_path_buf();
                warnings.push(ScanWarning {
                    path,
                    message: err.to_string(),
                });
                continue;
            }
        };

        if !entry.file_type().is_file() {
            continue;
        }

        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(err) => {
                warnings.push(ScanWarning {
                    path: entry.path().to_path_buf(),
                    message: err.to_string(),
                });
                continue;
            }
        };

        file_count = file_count.saturating_add(1);

        if let Ok(modified) = meta.modified() {
            latest_file_mtime = Some(match latest_file_mtime {
                Some(prev) => prev.max(modified),
                None => modified,
            });
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() > 1 && !seen_hardlinks.insert((meta.dev(), meta.ino())) {
                continue;
            }
        }

        let len = meta.len();
        size_bytes = size_bytes.saturating_add(len);

        if let Ok(rel) = entry.path().strip_prefix(&target_path) {
            let mut comps = rel.components();
            if let Some(Component::Normal(first)) = comps.next() {
                match first.to_str() {
                    Some("debug") => {
                        breakdown.debug_bytes = breakdown.debug_bytes.saturating_add(len)
                    }
                    Some("release") => {
                        breakdown.release_bytes = breakdown.release_bytes.saturating_add(len);
                    }
                    Some("doc") => breakdown.doc_bytes = breakdown.doc_bytes.saturating_add(len),
                    _ => breakdown.other_bytes = breakdown.other_bytes.saturating_add(len),
                }
            } else {
                breakdown.other_bytes = breakdown.other_bytes.saturating_add(len);
            }

            if rel
                .components()
                .any(|c| matches!(c, Component::Normal(name) if name == OsStr::new("incremental")))
            {
                breakdown.incremental_bytes = breakdown.incremental_bytes.saturating_add(len);
            }
        } else {
            breakdown.other_bytes = breakdown.other_bytes.saturating_add(len);
        }
    }

    let final_mtime =
        latest_file_mtime.or_else(|| fs::metadata(&target_path).and_then(|m| m.modified()).ok());
    let last_modified_secs =
        final_mtime.and_then(|t| t.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs()));

    let (project_name, is_workspace) = read_project_metadata(&project_path);
    let is_locked = is_target_locked(&target_path);
    let reclaimable_bytes = breakdown.bytes_for(profile, size_bytes);

    let info = TargetInfo {
        target_path,
        project_path,
        project_name,
        is_workspace,
        is_custom_target_dir: discovered.is_custom_target_dir,
        is_locked,
        size_bytes,
        reclaimable_bytes,
        file_count,
        last_modified_secs,
        breakdown,
    };

    (info, warnings)
}

fn resolve_project_path(target_path: &Path) -> PathBuf {
    match target_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => fs::canonicalize(target_path)
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from(".")),
    }
}

/// Best-effort extraction of `[package].name` and workspace flag from `Cargo.toml`.
pub fn read_project_metadata(project_path: &Path) -> (String, bool) {
    let cargo_toml = project_path.join("Cargo.toml");
    let mut name = None;
    let mut is_workspace = false;

    if let Ok(content) = fs::read_to_string(&cargo_toml) {
        let (parsed_name, ws) = parse_cargo_toml_meta(&content);
        name = parsed_name;
        is_workspace = ws;
    }

    let fallback_name = project_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| project_path.display().to_string());

    (name.unwrap_or(fallback_name), is_workspace)
}

fn parse_cargo_toml_meta(content: &str) -> (Option<String>, bool) {
    let mut in_package = false;
    let mut is_workspace = false;
    let mut package_name = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            let section = line[1..line.len() - 1].trim();
            in_package = section == "package";
            if section == "workspace" {
                is_workspace = true;
            }
            continue;
        }

        if !in_package || package_name.is_some() {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };

        if key.trim() != "name" {
            continue;
        }

        let val = value.trim();
        if let Some(rest) = val.strip_prefix('"')
            && let Some(end) = rest.find('"')
        {
            let candidate = rest[..end].trim();
            if !candidate.is_empty() {
                package_name = Some(candidate.to_string());
            }
        } else if let Some(rest) = val.strip_prefix('\'')
            && let Some(end) = rest.find('\'')
        {
            let candidate = rest[..end].trim();
            if !candidate.is_empty() {
                package_name = Some(candidate.to_string());
            }
        }
    }

    (package_name, is_workspace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::time::Duration;
    use tempfile::TempDir;

    fn make_rust_project(root: &Path, rel: &str, name: &str, artifact_bytes: usize) -> PathBuf {
        let project = root.join(rel);
        let target = project.join("target");
        fs::create_dir_all(target.join("debug")).unwrap();
        fs::write(
            project.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"),
        )
        .unwrap();
        fs::write(target.join("debug/bin"), vec![0u8; artifact_bytes]).unwrap();
        target
    }

    fn default_config(roots: Vec<PathBuf>) -> ScanConfig {
        ScanConfig {
            roots,
            max_depth: None,
            min_size: None,
            older_than_days: None,
            keep_recent: None,
            excludes: vec![],
            protected_paths: vec![],
            include_hidden: false,
            include_locked: false,
            profile: CleanProfile::All,
            sort: SortField::Size,
        }
    }

    #[test]
    fn verifies_only_real_rust_target_dirs() {
        let tmp = TempDir::new().unwrap();
        let valid_target = make_rust_project(tmp.path(), "rust_app", "rust_app", 16);
        assert!(is_rust_target_dir(&valid_target));

        let maven_dir = tmp.path().join("java_app");
        let maven_target = maven_dir.join("target");
        fs::create_dir_all(&maven_target).unwrap();
        fs::write(maven_dir.join("pom.xml"), "<project/>").unwrap();
        assert!(!is_rust_target_dir(&maven_target));

        let not_target = tmp.path().join("rust_app/build");
        fs::create_dir_all(&not_target).unwrap();
        assert!(!is_rust_target_dir(&not_target));

        #[cfg(unix)]
        {
            let link_proj = tmp.path().join("link_app");
            fs::create_dir_all(&link_proj).unwrap();
            fs::write(
                link_proj.join("Cargo.toml"),
                "[package]\nname = \"link_app\"\n",
            )
            .unwrap();
            let link_target = link_proj.join("target");
            std::os::unix::fs::symlink(&valid_target, &link_target).unwrap();
            assert!(!is_rust_target_dir(&link_target));
        }
    }

    #[test]
    fn detects_profile_breakdown_and_workspace_flag() {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("ws_app");
        let target = proj.join("target");
        fs::create_dir_all(target.join("debug/incremental/foo")).unwrap();
        fs::create_dir_all(target.join("release")).unwrap();
        fs::create_dir_all(target.join("doc")).unwrap();
        fs::write(
            proj.join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\"]\n[package]\nname = \"ws_app\"\n",
        )
        .unwrap();
        fs::write(target.join("debug/app"), vec![0u8; 100]).unwrap();
        fs::write(target.join("debug/incremental/foo/cache"), vec![0u8; 250]).unwrap();
        fs::write(target.join("release/app"), vec![0u8; 500]).unwrap();
        fs::write(target.join("doc/index.html"), vec![0u8; 50]).unwrap();

        let (info, warnings) = inspect_target(
            DiscoveredTarget {
                target_path: target,
                project_path: proj,
                is_custom_target_dir: false,
            },
            CleanProfile::Incremental,
        );
        assert!(warnings.is_empty());
        assert!(info.is_workspace);
        assert_eq!(info.project_name, "ws_app");
        assert_eq!(info.size_bytes, 900);
        assert_eq!(info.breakdown.debug_bytes, 350);
        assert_eq!(info.breakdown.incremental_bytes, 250);
        assert_eq!(info.breakdown.release_bytes, 500);
        assert_eq!(info.breakdown.doc_bytes, 50);
        assert_eq!(info.reclaimable_bytes, 250);
    }

    #[test]
    fn detects_custom_target_dir_from_cargo_config() {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("custom_proj");
        fs::create_dir_all(proj.join(".cargo")).unwrap();
        fs::create_dir_all(proj.join("custom_out/debug")).unwrap();
        fs::write(
            proj.join("Cargo.toml"),
            "[package]\nname = \"custom_proj\"\n",
        )
        .unwrap();
        fs::write(
            proj.join(".cargo/config.toml"),
            "[build]\ntarget-dir = \"custom_out\"\n",
        )
        .unwrap();
        fs::write(proj.join("custom_out/debug/bin"), vec![1u8; 300]).unwrap();

        let cancel = AtomicBool::new(false);
        let result = scan_targets(&default_config(vec![tmp.path().to_path_buf()]), &cancel);
        assert_eq!(result.targets.len(), 1);
        assert!(result.targets[0].is_custom_target_dir);
        assert_eq!(result.targets[0].size_bytes, 300);
    }

    #[test]
    fn detects_active_cargo_lock() {
        let tmp = TempDir::new().unwrap();
        let target = make_rust_project(tmp.path(), "locked_app", "locked_app", 128);
        let lock_file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(target.join(".cargo-lock"))
            .unwrap();
        lock_file.try_lock().unwrap();

        assert!(is_target_locked(&target));

        let cancel = AtomicBool::new(false);
        let cli_res = scan_targets(&default_config(vec![tmp.path().to_path_buf()]), &cancel);
        assert_eq!(cli_res.targets.len(), 0);
        assert_eq!(cli_res.locked_skipped_count, 1);

        let tui_res = scan_targets_with_options(
            &default_config(vec![tmp.path().to_path_buf()]),
            &cancel,
            true,
        );
        assert_eq!(tui_res.targets.len(), 1);
        assert!(tui_res.targets[0].is_locked);

        lock_file.unlock().unwrap();
        assert!(!is_target_locked(&target));
    }

    #[test]
    fn respects_keep_recent_and_protected_paths() {
        let tmp = TempDir::new().unwrap();
        let old = make_rust_project(tmp.path(), "old", "old", 100);
        let mid = make_rust_project(tmp.path(), "mid", "mid", 100);
        let newest = make_rust_project(tmp.path(), "newest", "newest", 100);
        let protected = make_rust_project(tmp.path(), "keep", "keep", 100);

        let now = SystemTime::now();
        File::options()
            .write(true)
            .open(old.join("debug/bin"))
            .unwrap()
            .set_modified(now - Duration::from_secs(20 * SECONDS_PER_DAY))
            .unwrap();
        File::options()
            .write(true)
            .open(mid.join("debug/bin"))
            .unwrap()
            .set_modified(now - Duration::from_secs(5 * SECONDS_PER_DAY))
            .unwrap();
        File::options()
            .write(true)
            .open(newest.join("debug/bin"))
            .unwrap()
            .set_modified(now)
            .unwrap();

        let mut cfg = default_config(vec![tmp.path().to_path_buf()]);
        cfg.protected_paths = vec![fs::canonicalize(protected.parent().unwrap()).unwrap()];
        cfg.keep_recent = Some(1);

        let cancel = AtomicBool::new(false);
        let result = scan_targets(&cfg, &cancel);
        assert_eq!(result.protected_skipped_count, 1);
        assert_eq!(result.kept_recent_count, 1);
        let names: Vec<&str> = result
            .targets
            .iter()
            .map(|t| t.project_name.as_str())
            .collect();
        assert!(names.contains(&"old"));
        assert!(names.contains(&"mid"));
        assert!(!names.contains(&"newest"));
        assert!(!names.contains(&"keep"));
    }

    #[test]
    fn pattern_matching_and_toml_parsing() {
        assert!(matches_pattern("vendor", "vendor"));
        assert!(matches_pattern("vendor", "my_vendor_dir"));
        assert!(matches_pattern("foo*", "foobar"));
        assert!(matches_pattern("*bar", "foobar"));
        assert!(matches_pattern("a*b*c", "axxxbyyyc"));
        assert!(!matches_pattern("foo*", "barfoo"));
        assert!(!matches_pattern("", "anything"));

        let (name, ws) = parse_cargo_toml_meta(
            "[workspace]\nmembers = [\"a\"]\n[package]\nname = \"demo\"\n[dependencies]\nname = \"x\"\n",
        );
        assert_eq!(name.as_deref(), Some("demo"));
        assert!(ws);
    }

    #[test]
    fn skips_nested_target_and_deduplicates_overlapping_roots() {
        let tmp = TempDir::new().unwrap();
        let outer = make_rust_project(tmp.path(), "proj", "proj", 100);
        let _inner = make_rust_project(&outer, "sub_build", "sub_build", 200);

        let cancel = AtomicBool::new(false);
        let result = scan_targets(
            &default_config(vec![
                tmp.path().to_path_buf(),
                tmp.path().join("proj"),
                outer,
            ]),
            &cancel,
        );
        assert_eq!(result.targets.len(), 1);
        assert_eq!(result.targets[0].project_name, "proj");
    }

    #[test]
    fn skips_home_system_dirs_only_directly_under_home() {
        let tmp = TempDir::new().unwrap();
        let fake_home = tmp.path().join("home");
        let direct_library = fake_home.join("Library");
        let direct_downloads = fake_home.join("Downloads");
        let nested_pictures = fake_home.join("workspace/my_app/Pictures");
        fs::create_dir_all(&direct_library).unwrap();
        fs::create_dir_all(&direct_downloads).unwrap();
        fs::create_dir_all(&nested_pictures).unwrap();

        assert!(is_home_system_dir(&direct_library, Some(&fake_home)));
        assert!(is_home_system_dir(&direct_downloads, Some(&fake_home)));
        assert!(!is_home_system_dir(&nested_pictures, Some(&fake_home)));
        assert!(!is_home_system_dir(&direct_library, None));
    }

    #[test]
    fn streaming_scan_emits_visiting_and_found_events() {
        use std::sync::Mutex;

        let tmp = TempDir::new().unwrap();
        make_rust_project(tmp.path(), "alpha", "alpha", 128);
        make_rust_project(tmp.path(), "beta", "beta", 256);

        let cancel = AtomicBool::new(false);
        let events = Mutex::new(Vec::new());
        let res = scan_targets_streaming(
            &default_config(vec![tmp.path().to_path_buf()]),
            &cancel,
            true,
            |ev| events.lock().unwrap().push(ev),
        );

        let events = events.into_inner().unwrap();
        let visiting_count = events
            .iter()
            .filter(|e| matches!(e, ScanProgress::Visiting(_)))
            .count();
        let found_count = events
            .iter()
            .filter(|e| matches!(e, ScanProgress::Found(_)))
            .count();

        assert!(visiting_count >= 1);
        assert_eq!(found_count, 2);
        assert_eq!(res.targets.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn deduplicates_hardlinked_files_size() {
        let tmp = TempDir::new().unwrap();
        let target = make_rust_project(tmp.path(), "hard", "hard", 1024);
        fs::hard_link(target.join("debug/bin"), target.join("debug/bin_link")).unwrap();

        let (info, warnings) = inspect_target(
            DiscoveredTarget {
                target_path: target,
                project_path: tmp.path().join("hard"),
                is_custom_target_dir: false,
            },
            CleanProfile::All,
        );
        assert!(warnings.is_empty());
        assert_eq!(info.size_bytes, 1024);
        assert_eq!(info.file_count, 2);
    }
}
