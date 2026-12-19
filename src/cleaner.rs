use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rayon::prelude::*;
use serde::Serialize;

use crate::cli::CleanProfile;
use crate::scanner::{self, TargetInfo};

/// Deletion strategy for cleaning build artifacts and Cargo caches.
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

/// Result of attempting to clean a single target directory.
#[derive(Debug, Clone, Serialize)]
pub struct CleanItemResult {
    pub target_path: PathBuf,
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

/// Removes verified Rust build targets (or selected profile subdirectories) in
/// parallel, re-checking safety and active build locks immediately before deletion.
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
            target_path: target.target_path.clone(),
            size_bytes: target.reclaimable_bytes,
            removed: false,
            cancelled: true,
            error: None,
        };
    }

    if !scanner::is_valid_target_dir(
        &target.target_path,
        &target.project_path,
        target.is_custom_target_dir,
    ) {
        return CleanItemResult {
            target_path: target.target_path.clone(),
            size_bytes: target.reclaimable_bytes,
            removed: false,
            cancelled: false,
            error: Some(
                "Refused to remove: path is no longer a valid Rust target directory".to_string(),
            ),
        };
    }

    if !allow_locked && scanner::is_target_locked(&target.target_path) {
        return CleanItemResult {
            target_path: target.target_path.clone(),
            size_bytes: target.reclaimable_bytes,
            removed: false,
            cancelled: false,
            error: Some("Skipped: target is locked by an active Cargo build".to_string()),
        };
    }

    let paths_to_remove = collect_profile_paths(&target.target_path, profile);
    let mut errors = Vec::new();
    let mut removed_any = false;

    for path in paths_to_remove {
        if cancel.load(Ordering::Relaxed) {
            return CleanItemResult {
                target_path: target.target_path.clone(),
                size_bytes: target.reclaimable_bytes,
                removed: false,
                cancelled: true,
                error: None,
            };
        }

        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_dir() {
            continue;
        }

        match remove_directory(&path, mode) {
            Ok(()) => removed_any = true,
            Err(err) => errors.push(format!("{}: {err}", path.display())),
        }
    }

    if !errors.is_empty() {
        return CleanItemResult {
            target_path: target.target_path.clone(),
            size_bytes: target.reclaimable_bytes,
            removed: false,
            cancelled: false,
            error: Some(errors.join("; ")),
        };
    }

    CleanItemResult {
        target_path: target.target_path.clone(),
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

fn collect_profile_paths(target_path: &Path, profile: CleanProfile) -> Vec<PathBuf> {
    match profile {
        CleanProfile::All => vec![target_path.to_path_buf()],
        CleanProfile::Debug => vec![target_path.join("debug")],
        CleanProfile::Release => vec![target_path.join("release")],
        CleanProfile::Doc => vec![target_path.join("doc")],
        CleanProfile::Incremental => {
            let mut dirs = Vec::new();
            let direct = target_path.join("incremental");
            if is_real_dir(&direct) {
                dirs.push(direct);
            }
            if let Ok(entries) = fs::read_dir(target_path) {
                for entry in entries.flatten() {
                    let sub_inc = entry.path().join("incremental");
                    if is_real_dir(&sub_inc) {
                        dirs.push(sub_inc);
                    }
                }
            }
            dirs
        }
    }
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_dir())
        .unwrap_or(false)
}

/// Removes a directory permanently or sends it to the OS Trash.
pub fn remove_directory(path: &Path, mode: CleanMode) -> Result<(), String> {
    match mode {
        CleanMode::Permanent => fs::remove_dir_all(path).map_err(|e| e.to_string()),
        CleanMode::Trash => trash::delete(path).map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::ProfileBreakdown;
    use std::fs::OpenOptions;
    use std::sync::atomic::AtomicUsize;
    use tempfile::TempDir;

    fn make_target_info(proj: &Path, target: &Path, name: &str, bytes: u64) -> TargetInfo {
        TargetInfo {
            target_path: target.to_path_buf(),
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
    fn cleans_valid_target_and_refuses_non_rust_dir() {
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
            make_target_info(&rust_proj, &rust_target, "r", 512),
            make_target_info(&other_proj, &other_target, "other_app", 4),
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
        assert_eq!(summary.cancelled_count, 0);
        assert_eq!(summary.freed_bytes, 512);
        assert!(!rust_target.exists());
        assert!(rust_proj.join("Cargo.toml").exists());
        assert!(other_target.join("keep.txt").exists());
    }

    #[test]
    fn cleans_only_selected_profile() {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("app");
        let target = proj.join("target");
        fs::create_dir_all(target.join("debug")).unwrap();
        fs::create_dir_all(target.join("release")).unwrap();
        fs::write(proj.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
        fs::write(target.join("debug/bin"), vec![0u8; 100]).unwrap();
        fs::write(target.join("release/bin"), vec![0u8; 200]).unwrap();

        let mut info = make_target_info(&proj, &target, "app", 300);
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

        let info = make_target_info(&proj, &target, "locked", 100);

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
}
