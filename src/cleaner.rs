use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rayon::prelude::*;
use serde::Serialize;
use walkdir::WalkDir;

use crate::cli::CleanProfile;
use crate::ecosystem::{self, ArtifactKind, Ecosystem};
use crate::scanner::{self, TargetInfo};

/// Explains what happens after deleting a target, cache bucket, or software cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CleanImpact {
    /// Pure local cache or build output; auto-regenerated locally with no data loss or downloads.
    Safe,
    /// Safe to delete (no personal data lost), but requires network re-download or re-install.
    Redownload,
    /// May contain artifacts that cannot be auto-regenerated; review explicitly before deleting.
    Review,
}

impl CleanImpact {
    /// Compact label for CLI tables and badges (`safe`, `re-dl`, `review!`).
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Redownload => "re-dl",
            Self::Review => "review!",
        }
    }

    /// Clear human-readable badge with glyph for TUI detail lines and modals.
    pub fn badge(self) -> &'static str {
        match self {
            Self::Safe => "✓ Safe",
            Self::Redownload => "↻ Re-download",
            Self::Review => "⚠ Review",
        }
    }
}

impl fmt::Display for CleanImpact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.short_label())
    }
}

/// Measured disk usage for one exact directory slated for removal.
#[derive(Debug, Clone, Serialize)]
pub struct PathSizeInfo {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub file_count: u64,
}

/// Deletion strategy for cleaning project artifacts and global caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanMode {
    #[default]
    Permanent,
    Trash,
}

impl CleanMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Permanent => "permanent",
            Self::Trash => "trash",
        }
    }
}

/// Result of attempting to clean one project's artifacts.
#[derive(Debug, Clone, Serialize)]
pub struct CleanItemResult {
    pub ecosystem: Ecosystem,
    pub target_path: PathBuf,
    pub artifact_paths: Vec<PathBuf>,
    pub size_bytes: u64,
    pub removed: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

/// Aggregated outcome of a parallel clean operation.
#[derive(Debug, Clone)]
pub struct CleanSummary {
    pub results: Vec<CleanItemResult>,
    pub cleaned_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub freed_bytes: u64,
    pub mode: CleanMode,
    pub elapsed_ms: u128,
}

/// Removes verified project artifact directories in parallel, re-checking every
/// path (and Rust `.cargo-lock` locks) immediately before deletion.
pub fn clean_targets<F>(
    targets: &[TargetInfo],
    mode: CleanMode,
    profile: CleanProfile,
    allow_locked: bool,
    cancel: &AtomicBool,
    on_done: F,
) -> CleanSummary
where
    F: Fn(&CleanItemResult) + Sync,
{
    let start = Instant::now();

    let results: Vec<CleanItemResult> = targets
        .par_iter()
        .map(|target| {
            let item = clean_single_target(target, mode, profile, allow_locked, cancel);
            on_done(&item);
            item
        })
        .collect();

    let mut cleaned_count = 0usize;
    let mut failed_count = 0usize;
    let mut cancelled_count = 0usize;
    let mut freed_bytes = 0u64;

    for r in &results {
        if r.cancelled {
            cancelled_count += 1;
        } else if r.removed {
            cleaned_count += 1;
            freed_bytes = freed_bytes.saturating_add(r.size_bytes);
        } else {
            failed_count += 1;
        }
    }

    CleanSummary {
        results,
        cleaned_count,
        failed_count,
        cancelled_count,
        freed_bytes,
        mode,
        elapsed_ms: start.elapsed().as_millis(),
    }
}

fn clean_single_target(
    target: &TargetInfo,
    mode: CleanMode,
    profile: CleanProfile,
    allow_locked: bool,
    cancel: &AtomicBool,
) -> CleanItemResult {
    if cancel.load(Ordering::Relaxed) {
        return CleanItemResult {
            ecosystem: target.ecosystem,
            target_path: target.target_path.clone(),
            artifact_paths: target.artifact_paths.clone(),
            size_bytes: target.reclaimable_bytes,
            removed: false,
            cancelled: true,
            error: None,
        };
    }

    // Re-validate every artifact path immediately before deletion.
    for artifact in &target.artifact_paths {
        if !ecosystem::is_valid_artifact_path(
            target.ecosystem,
            &target.project_path,
            artifact,
            target.is_custom_target_dir,
        ) {
            return CleanItemResult {
                ecosystem: target.ecosystem,
                target_path: target.target_path.clone(),
                artifact_paths: target.artifact_paths.clone(),
                size_bytes: target.reclaimable_bytes,
                removed: false,
                cancelled: false,
                error: Some(format!(
                    "Refused to remove: '{}' is no longer a valid {} artifact directory",
                    artifact.display(),
                    target.ecosystem
                )),
            };
        }
    }

    if target.ecosystem == Ecosystem::Rust
        && !allow_locked
        && target
            .artifact_paths
            .iter()
            .any(|p| scanner::is_target_locked(p))
    {
        return CleanItemResult {
            ecosystem: target.ecosystem,
            target_path: target.target_path.clone(),
            artifact_paths: target.artifact_paths.clone(),
            size_bytes: target.reclaimable_bytes,
            removed: false,
            cancelled: false,
            error: Some("Skipped: target is locked by an active Cargo build".to_string()),
        };
    }

    if target.ecosystem == Ecosystem::Python
        && target.kind == ArtifactKind::Deps
        && !allow_locked
        && target
            .artifact_paths
            .iter()
            .any(|p| scanner::is_active_python_venv(p))
    {
        return CleanItemResult {
            ecosystem: target.ecosystem,
            target_path: target.target_path.clone(),
            artifact_paths: target.artifact_paths.clone(),
            size_bytes: target.reclaimable_bytes,
            removed: false,
            cancelled: false,
            error: Some("Skipped: virtual environment is active ($VIRTUAL_ENV)".to_string()),
        };
    }

    let paths_to_remove: Vec<PathBuf> = if target.ecosystem == Ecosystem::Rust {
        target
            .artifact_paths
            .iter()
            .flat_map(|p| collect_rust_profile_paths(p, profile))
            .collect()
    } else if profile == CleanProfile::All {
        target.artifact_paths.clone()
    } else {
        return CleanItemResult {
            ecosystem: target.ecosystem,
            target_path: target.target_path.clone(),
            artifact_paths: target.artifact_paths.clone(),
            size_bytes: 0,
            removed: false,
            cancelled: false,
            error: Some(format!(
                "Skipped: --profile {profile} only applies to Rust projects"
            )),
        };
    };

    let mut errors = Vec::new();
    let mut removed_any = false;

    for path in paths_to_remove {
        if cancel.load(Ordering::Relaxed) {
            return CleanItemResult {
                ecosystem: target.ecosystem,
                target_path: target.target_path.clone(),
                artifact_paths: target.artifact_paths.clone(),
                size_bytes: target.reclaimable_bytes,
                removed: false,
                cancelled: true,
                error: None,
            };
        }

        if !ecosystem::is_real_dir(&path) {
            continue;
        }

        match remove_directory(&path, mode) {
            Ok(()) => removed_any = true,
            Err(err) => errors.push(format!("{}: {err}", path.display())),
        }
    }

    if !errors.is_empty() {
        return CleanItemResult {
            ecosystem: target.ecosystem,
            target_path: target.target_path.clone(),
            artifact_paths: target.artifact_paths.clone(),
            size_bytes: target.reclaimable_bytes,
            removed: false,
            cancelled: false,
            error: Some(errors.join("; ")),
        };
    }

    CleanItemResult {
        ecosystem: target.ecosystem,
        target_path: target.target_path.clone(),
        artifact_paths: target.artifact_paths.clone(),
        size_bytes: if removed_any {
            target.reclaimable_bytes
        } else {
            0
        },
        removed: true,
        cancelled: false,
        error: None,
    }
}

fn collect_rust_profile_paths(target_path: &Path, profile: CleanProfile) -> Vec<PathBuf> {
    match profile {
        CleanProfile::All => vec![target_path.to_path_buf()],
        CleanProfile::Debug => vec![target_path.join("debug")],
        CleanProfile::Release => vec![target_path.join("release")],
        CleanProfile::Doc => vec![target_path.join("doc")],
        CleanProfile::Incremental => {
            let mut dirs = Vec::new();
            let direct = target_path.join("incremental");
            if ecosystem::is_real_dir(&direct) {
                dirs.push(direct);
            }
            if let Ok(entries) = fs::read_dir(target_path) {
                for entry in entries.flatten() {
                    let sub_inc = entry.path().join("incremental");
                    if ecosystem::is_real_dir(&sub_inc) {
                        dirs.push(sub_inc);
                    }
                }
            }
            dirs
        }
    }
}

/// Returns `true` if `path` exists and is a real directory (not a symlink).
pub fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_dir())
        .unwrap_or(false)
}

/// Returns `true` if `path` is neither a filesystem root nor equal to any canonicalized
/// directory in `forbidden_roots` (for example, `~`, `~/.cache`, or `~/Library/Caches`).
///
/// Only calls `fs::canonicalize` on `path` when it actually exists to avoid unnecessary
/// failing syscalls on absent candidate directories.
pub fn is_safe_target_dir(path: &Path, forbidden_roots: &[PathBuf]) -> bool {
    let canon = if path.exists() {
        fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };
    if canon.parent().is_none() {
        return false;
    }
    !forbidden_roots.contains(&canon)
}

/// Removes a directory permanently or sends it to the OS Trash.
pub fn remove_directory(path: &Path, mode: CleanMode) -> Result<(), String> {
    match mode {
        CleanMode::Permanent => fs::remove_dir_all(path).map_err(|e| e.to_string()),
        CleanMode::Trash => trash::delete(path).map_err(|e| e.to_string()),
    }
}

/// Removes a directory that may contain read-only entries (such as Go's module cache).
pub fn remove_directory_force_readonly(path: &Path, mode: CleanMode) -> Result<(), String> {
    match mode {
        CleanMode::Trash => trash::delete(path).map_err(|e| e.to_string()),
        CleanMode::Permanent => {
            if let Ok(()) = fs::remove_dir_all(path) {
                return Ok(());
            }
            // Clear read-only flags on files and directories before retrying.
            for entry in WalkDir::new(path).follow_links(false).into_iter().flatten() {
                if let Ok(meta) = entry.metadata() {
                    let mut perms = meta.permissions();
                    if perms.readonly() {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            perms.set_mode(perms.mode() | 0o200);
                        }
                        #[cfg(not(unix))]
                        {
                            #[allow(clippy::permissions_set_readonly_false)]
                            perms.set_readonly(false);
                        }
                        let _ = fs::set_permissions(entry.path(), perms);
                    }
                }
            }
            fs::remove_dir_all(path).map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::ProfileBreakdown;
    use std::fs::OpenOptions;
    use std::sync::atomic::AtomicUsize;
    use tempfile::TempDir;

    fn make_target_info(
        ecosystem: Ecosystem,
        proj: &Path,
        artifact_paths: Vec<PathBuf>,
        name: &str,
        bytes: u64,
    ) -> TargetInfo {
        let target_path = artifact_paths[0].clone();
        let artifact_summary = ecosystem::format_artifact_summary(&artifact_paths);
        TargetInfo {
            ecosystem,
            kind: ArtifactKind::Build,
            impact: CleanImpact::Safe,
            impact_note: "test impact",
            preserved_note: "test preserved",
            target_path,
            artifact_paths,
            artifact_sizes: Vec::new(),
            artifact_summary,
            project_path: proj.to_path_buf(),
            project_name: name.to_string(),
            is_workspace: false,
            is_custom_target_dir: false,
            is_locked: false,
            size_bytes: bytes,
            reclaimable_bytes: bytes,
            file_count: 1,
            last_modified_secs: None,
            breakdown: ProfileBreakdown::default(),
        }
    }

    #[test]
    fn cleans_valid_target_and_refuses_non_project_dir() {
        let tmp = TempDir::new().unwrap();

        let rust_proj = tmp.path().join("rust_app");
        let rust_target = rust_proj.join("target");
        fs::create_dir_all(rust_target.join("debug")).unwrap();
        fs::write(rust_proj.join("Cargo.toml"), "[package]\nname = \"r\"\n").unwrap();
        fs::write(rust_target.join("debug/artifact"), vec![1u8; 512]).unwrap();

        let other_proj = tmp.path().join("other_app");
        let other_target = other_proj.join("target");
        fs::create_dir_all(&other_target).unwrap();
        fs::write(other_target.join("keep.txt"), b"keep").unwrap();

        let targets = vec![
            make_target_info(
                Ecosystem::Rust,
                &rust_proj,
                vec![rust_target.clone()],
                "r",
                512,
            ),
            make_target_info(
                Ecosystem::Rust,
                &other_proj,
                vec![other_target.clone()],
                "other_app",
                4,
            ),
        ];

        let cancel = AtomicBool::new(false);
        let callback_count = AtomicUsize::new(0);
        let summary = clean_targets(
            &targets,
            CleanMode::Permanent,
            CleanProfile::All,
            false,
            &cancel,
            |_| {
                callback_count.fetch_add(1, Ordering::Relaxed);
            },
        );

        assert_eq!(callback_count.load(Ordering::Relaxed), 2);
        assert_eq!(summary.cleaned_count, 1);
        assert_eq!(summary.failed_count, 1);
        assert_eq!(summary.freed_bytes, 512);
        assert!(!rust_target.exists());
        assert!(rust_proj.join("Cargo.toml").exists());
        assert!(other_target.join("keep.txt").exists());
    }

    #[test]
    fn cleans_multi_artifact_node_project_safely() {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("web_app");
        let nm = proj.join("node_modules");
        let next = proj.join(".next");
        fs::create_dir_all(nm.join("pkg")).unwrap();
        fs::create_dir_all(next.join("cache")).unwrap();
        fs::write(proj.join("package.json"), r#"{"name":"web_app"}"#).unwrap();
        fs::write(nm.join("pkg/index.js"), vec![0u8; 128]).unwrap();
        fs::write(next.join("cache/a"), vec![0u8; 256]).unwrap();

        let info = make_target_info(
            Ecosystem::Node,
            &proj,
            vec![nm.clone(), next.clone()],
            "web_app",
            384,
        );
        let cancel = AtomicBool::new(false);
        let summary = clean_targets(
            &[info],
            CleanMode::Permanent,
            CleanProfile::All,
            false,
            &cancel,
            |_| {},
        );
        assert_eq!(summary.cleaned_count, 1);
        assert_eq!(summary.freed_bytes, 384);
        assert!(!nm.exists());
        assert!(!next.exists());
        assert!(proj.join("package.json").exists());
    }

    #[test]
    fn cleans_only_selected_rust_profile() {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("app");
        let target = proj.join("target");
        fs::create_dir_all(target.join("debug")).unwrap();
        fs::create_dir_all(target.join("release")).unwrap();
        fs::write(proj.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
        fs::write(target.join("debug/bin"), vec![0u8; 100]).unwrap();
        fs::write(target.join("release/bin"), vec![0u8; 200]).unwrap();

        let mut info = make_target_info(Ecosystem::Rust, &proj, vec![target.clone()], "app", 300);
        info.reclaimable_bytes = 100;

        let cancel = AtomicBool::new(false);
        let summary = clean_targets(
            &[info],
            CleanMode::Permanent,
            CleanProfile::Debug,
            false,
            &cancel,
            |_| {},
        );
        assert_eq!(summary.cleaned_count, 1);
        assert_eq!(summary.freed_bytes, 100);
        assert!(!target.join("debug").exists());
        assert!(target.join("release/bin").exists());
    }

    #[test]
    fn respects_cancel_flag_and_active_lock() {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("locked");
        let target = proj.join("target");
        fs::create_dir_all(target.join("debug")).unwrap();
        fs::write(proj.join("Cargo.toml"), "[package]\nname = \"locked\"\n").unwrap();
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(target.join(".cargo-lock"))
            .unwrap();
        lock.try_lock().unwrap();

        let info = make_target_info(Ecosystem::Rust, &proj, vec![target.clone()], "locked", 100);

        let cancelled = AtomicBool::new(true);
        let sum_cancel = clean_targets(
            std::slice::from_ref(&info),
            CleanMode::Permanent,
            CleanProfile::All,
            false,
            &cancelled,
            |_| {},
        );
        assert_eq!(sum_cancel.cancelled_count, 1);
        assert!(target.exists());

        let active = AtomicBool::new(false);
        let sum_locked = clean_targets(
            &[info],
            CleanMode::Permanent,
            CleanProfile::All,
            false,
            &active,
            |_| {},
        );
        assert_eq!(sum_locked.failed_count, 1);
        assert!(target.exists());
        lock.unlock().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn force_removes_readonly_directory_tree() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let mod_dir = tmp.path().join("go_mod/pkg@v1");
        fs::create_dir_all(&mod_dir).unwrap();
        let file = mod_dir.join("mod.go");
        fs::write(&file, b"package mod").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
        fs::set_permissions(&mod_dir, fs::Permissions::from_mode(0o555)).unwrap();

        remove_directory_force_readonly(&tmp.path().join("go_mod"), CleanMode::Permanent).unwrap();
        assert!(!tmp.path().join("go_mod").exists());
    }
}
