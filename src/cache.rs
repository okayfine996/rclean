use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rayon::prelude::*;
use serde::Serialize;
use walkdir::WalkDir;

use crate::cleaner::{CleanMode, remove_directory};
use crate::cli::CacheBucket;

/// Metadata for a single global Cargo cache bucket.
#[derive(Debug, Clone, Serialize)]
pub struct CacheBucketInfo {
    pub bucket: CacheBucket,
    pub label: &'static str,
    pub path: PathBuf,
    pub exists: bool,
    pub size_bytes: u64,
    pub file_count: u64,
}

/// Outcome of scanning global Cargo cache directories.
#[derive(Debug, Clone)]
pub struct CacheScanResult {
    pub cargo_home: PathBuf,
    pub buckets: Vec<CacheBucketInfo>,
    pub total_size_bytes: u64,
    pub elapsed_ms: u128,
}

/// Outcome of attempting to clean a single cache bucket.
#[derive(Debug, Clone, Serialize)]
pub struct CacheCleanItemResult {
    pub bucket: CacheBucket,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub removed: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

/// Aggregated outcome of cleaning global Cargo caches.
#[derive(Debug, Clone)]
pub struct CacheCleanSummary {
    pub results: Vec<CacheCleanItemResult>,
    pub cleaned_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub freed_bytes: u64,
    pub mode: CleanMode,
    pub elapsed_ms: u128,
}

/// Resolves `CARGO_HOME` from explicit override, environment variable, or `~/.cargo`.
pub fn resolve_cargo_home(override_path: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = override_path {
        return Ok(path.to_path_buf());
    }

    if let Some(env_home) = std::env::var_os("CARGO_HOME")
        && !env_home.is_empty()
    {
        return Ok(PathBuf::from(env_home));
    }

    dirs::home_dir()
        .map(|home| home.join(".cargo"))
        .ok_or_else(|| "unable to determine CARGO_HOME or user home directory".to_string())
}

/// Scans selected (or all) global Cargo cache buckets in parallel.
pub fn scan_cargo_cache(cargo_home: &Path, selected: &[CacheBucket]) -> CacheScanResult {
    let start = Instant::now();
    let bucket_list: Vec<CacheBucket> = if selected.is_empty() {
        CacheBucket::ALL.to_vec()
    } else {
        let mut seen = HashSet::new();
        selected
            .iter()
            .copied()
            .filter(|b| seen.insert(*b))
            .collect()
    };

    let buckets: Vec<CacheBucketInfo> = bucket_list
        .into_par_iter()
        .map(|bucket| inspect_bucket(cargo_home, bucket))
        .collect();

    let total_size_bytes = buckets.iter().map(|b| b.size_bytes).sum();

    CacheScanResult {
        cargo_home: cargo_home.to_path_buf(),
        buckets,
        total_size_bytes,
        elapsed_ms: start.elapsed().as_millis(),
    }
}

fn inspect_bucket(cargo_home: &Path, bucket: CacheBucket) -> CacheBucketInfo {
    let path = cargo_home.join(bucket.rel_path());
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return CacheBucketInfo {
            bucket,
            label: bucket.label(),
            path,
            exists: false,
            size_bytes: 0,
            file_count: 0,
        };
    };

    if !meta.file_type().is_dir() {
        return CacheBucketInfo {
            bucket,
            label: bucket.label(),
            path,
            exists: false,
            size_bytes: 0,
            file_count: 0,
        };
    }

    let mut size_bytes = 0u64;
    let mut file_count = 0u64;
    #[cfg(unix)]
    let mut seen_hardlinks: HashSet<(u64, u64)> = HashSet::new();

    for entry in WalkDir::new(&path)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(file_meta) = entry.metadata() else {
            continue;
        };
        file_count = file_count.saturating_add(1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if file_meta.nlink() > 1 && !seen_hardlinks.insert((file_meta.dev(), file_meta.ino())) {
                continue;
            }
        }

        size_bytes = size_bytes.saturating_add(file_meta.len());
    }

    CacheBucketInfo {
        bucket,
        label: bucket.label(),
        path,
        exists: true,
        size_bytes,
        file_count,
    }
}

/// Cleans the selected global Cargo cache buckets, verifying each path matches
/// `<cargo_home>/<bucket_rel_path>` and is a real non-symlink directory.
pub fn clean_cargo_cache(
    cargo_home: &Path,
    buckets: &[CacheBucketInfo],
    mode: CleanMode,
    cancel: &AtomicBool,
) -> CacheCleanSummary {
    let start = Instant::now();
    let results: Vec<CacheCleanItemResult> = buckets
        .iter()
        .filter(|b| b.exists)
        .map(|info| {
            if cancel.load(Ordering::Relaxed) {
                return CacheCleanItemResult {
                    bucket: info.bucket,
                    path: info.path.clone(),
                    size_bytes: info.size_bytes,
                    removed: false,
                    cancelled: true,
                    error: None,
                };
            }

            let expected = cargo_home.join(info.bucket.rel_path());
            let is_valid = info.path == expected
                && fs::symlink_metadata(&info.path)
                    .map(|m| m.file_type().is_dir())
                    .unwrap_or(false);

            if !is_valid {
                return CacheCleanItemResult {
                    bucket: info.bucket,
                    path: info.path.clone(),
                    size_bytes: info.size_bytes,
                    removed: false,
                    cancelled: false,
                    error: Some(
                        "Refused to remove: path is not a valid Cargo cache directory".to_string(),
                    ),
                };
            }

            match remove_directory(&info.path, mode) {
                Ok(()) => CacheCleanItemResult {
                    bucket: info.bucket,
                    path: info.path.clone(),
                    size_bytes: info.size_bytes,
                    removed: true,
                    cancelled: false,
                    error: None,
                },
                Err(err) => CacheCleanItemResult {
                    bucket: info.bucket,
                    path: info.path.clone(),
                    size_bytes: info.size_bytes,
                    removed: false,
                    cancelled: false,
                    error: Some(err),
                },
            }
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

    CacheCleanSummary {
        results,
        cleaned_count,
        failed_count,
        cancelled_count,
        freed_bytes,
        mode,
        elapsed_ms: start.elapsed().as_millis(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn scans_and_cleans_selected_cache_buckets() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join("registry/cache/index")).unwrap();
        fs::create_dir_all(home.join("registry/src/index")).unwrap();
        fs::write(home.join("registry/cache/index/a.crate"), vec![0u8; 400]).unwrap();
        fs::write(home.join("registry/src/index/lib.rs"), vec![0u8; 600]).unwrap();

        let scan = scan_cargo_cache(home, &[]);
        assert_eq!(scan.buckets.len(), 4);
        assert_eq!(scan.total_size_bytes, 1000);

        let only_cache = scan_cargo_cache(home, &[CacheBucket::RegistryCache]);
        assert_eq!(only_cache.buckets.len(), 1);
        assert_eq!(only_cache.total_size_bytes, 400);

        let cancel = AtomicBool::new(false);
        let summary = clean_cargo_cache(home, &only_cache.buckets, CleanMode::Permanent, &cancel);
        assert_eq!(summary.cleaned_count, 1);
        assert_eq!(summary.failed_count, 0);
        assert_eq!(summary.freed_bytes, 400);
        assert!(!home.join("registry/cache").exists());
        assert!(home.join("registry/src/index/lib.rs").exists());
    }
}
