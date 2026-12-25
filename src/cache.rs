use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rayon::prelude::*;
use serde::Serialize;
use walkdir::WalkDir;

use crate::cleaner::{
    CleanImpact, CleanMode, is_real_dir, remove_directory, remove_directory_force_readonly,
};
use crate::cli::CacheBucket;
use crate::ecosystem::Ecosystem;

/// Metadata for a single global developer cache bucket.
#[derive(Debug, Clone, Serialize)]
pub struct CacheBucketInfo {
    pub ecosystem: Ecosystem,
    pub bucket: CacheBucket,
    pub id: &'static str,
    pub label: &'static str,
    pub impact: CleanImpact,
    pub impact_note: &'static str,
    pub preserved_note: &'static str,
    pub path: PathBuf,
    pub exists: bool,
    pub size_bytes: u64,
    pub file_count: u64,
}

/// Outcome of scanning global developer cache directories.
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
    pub ecosystem: Ecosystem,
    pub bucket: CacheBucket,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub removed: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

/// Aggregated outcome of cleaning global developer caches.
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

/// Resolves the platform-standard directory path for a given [`CacheBucket`].
pub fn resolve_bucket_path(
    bucket: CacheBucket,
    cargo_home: &Path,
    home: Option<&Path>,
) -> Option<PathBuf> {
    let cache_dir = dirs::cache_dir();

    match bucket {
        CacheBucket::CargoRegistryCache => Some(cargo_home.join("registry/cache")),
        CacheBucket::CargoRegistrySrc => Some(cargo_home.join("registry/src")),
        CacheBucket::CargoGitCheckouts => Some(cargo_home.join("git/checkouts")),
        CacheBucket::CargoGitDb => Some(cargo_home.join("git/db")),
        CacheBucket::CargoTargetDir => {
            let env_target = std::env::var_os("CARGO_TARGET_DIR")?;
            if env_target.is_empty() {
                return None;
            }
            let path = PathBuf::from(env_target);
            if !is_safe_custom_cache_dir(&path, home) {
                return None;
            }
            Some(path)
        }
        CacheBucket::NpmCache => {
            if cfg!(windows) {
                dirs::data_local_dir().map(|d| d.join("npm-cache"))
            } else {
                home.map(|h| h.join(".npm"))
            }
        }
        CacheBucket::PnpmStore => {
            if let Some(pnpm_home) = std::env::var_os("PNPM_HOME")
                && !pnpm_home.is_empty()
            {
                return Some(PathBuf::from(pnpm_home).join("store"));
            }
            if cfg!(target_os = "macos") {
                let h = home?;
                let library = h.join("Library/pnpm/store");
                let xdg = h.join(".local/share/pnpm/store");
                if library.exists() {
                    Some(library)
                } else if xdg.exists() {
                    Some(xdg)
                } else {
                    Some(library)
                }
            } else {
                dirs::data_local_dir().map(|d| d.join("pnpm/store"))
            }
        }
        CacheBucket::YarnCache => {
            if cfg!(target_os = "macos") {
                home.map(|h| h.join("Library/Caches/Yarn"))
            } else {
                cache_dir.map(|d| d.join("yarn"))
            }
        }
        CacheBucket::BunCache => {
            if let Some(env_bun) = std::env::var_os("BUN_INSTALL_CACHE_DIR")
                && !env_bun.is_empty()
            {
                return Some(PathBuf::from(env_bun));
            }
            home.map(|h| h.join(".bun/install/cache"))
        }
        CacheBucket::PipCache => cache_dir.map(|d| d.join("pip")),
        CacheBucket::UvCache => {
            if let Some(env_uv) = std::env::var_os("UV_CACHE_DIR")
                && !env_uv.is_empty()
            {
                return Some(PathBuf::from(env_uv));
            }
            if cfg!(target_os = "macos") {
                home.map(|h| h.join(".cache/uv"))
            } else {
                cache_dir.map(|d| d.join("uv"))
            }
        }
        CacheBucket::GradleCache => home.map(|h| h.join(".gradle/caches")),
        CacheBucket::MavenRepo => home.map(|h| h.join(".m2/repository")),
        CacheBucket::GoBuildCache => {
            if let Some(env_go) = std::env::var_os("GOCACHE")
                && !env_go.is_empty()
            {
                return Some(PathBuf::from(env_go));
            }
            cache_dir.map(|d| d.join("go-build"))
        }
        CacheBucket::GoModCache => {
            if let Some(env_mod) = std::env::var_os("GOMODCACHE")
                && !env_mod.is_empty()
            {
                return Some(PathBuf::from(env_mod));
            }
            if let Some(gopath) = std::env::var_os("GOPATH")
                && !gopath.is_empty()
            {
                return Some(PathBuf::from(gopath).join("pkg/mod"));
            }
            home.map(|h| h.join("go/pkg/mod"))
        }
        CacheBucket::XcodeDerivedData => {
            if cfg!(target_os = "macos") {
                home.map(|h| h.join("Library/Developer/Xcode/DerivedData"))
            } else {
                None
            }
        }
        CacheBucket::SwiftPmCache => {
            if cfg!(target_os = "macos") {
                home.map(|h| h.join("Library/Caches/org.swift.swiftpm"))
            } else if cfg!(unix) {
                cache_dir.map(|d| d.join("swiftpm"))
            } else {
                None
            }
        }
        CacheBucket::CocoaPodsCache => {
            if cfg!(target_os = "macos") {
                home.map(|h| h.join("Library/Caches/CocoaPods"))
            } else {
                None
            }
        }
        CacheBucket::PubCache => {
            if let Some(env_pub) = std::env::var_os("PUB_CACHE")
                && !env_pub.is_empty()
            {
                return Some(PathBuf::from(env_pub));
            }
            if cfg!(windows) {
                dirs::data_local_dir().map(|d| d.join("Pub/Cache"))
            } else {
                home.map(|h| h.join(".pub-cache"))
            }
        }
        CacheBucket::ZigCache => {
            if let Some(env_zig) = std::env::var_os("ZIG_GLOBAL_CACHE_DIR")
                && !env_zig.is_empty()
            {
                let path = PathBuf::from(env_zig);
                if is_safe_custom_cache_dir(&path, home) {
                    return Some(path);
                }
            }
            if cfg!(windows) {
                cache_dir.map(|d| d.join("zig"))
            } else {
                home.map(|h| h.join(".cache/zig"))
            }
        }
        CacheBucket::HomebrewCache => {
            if let Some(env_brew) = std::env::var_os("HOMEBREW_CACHE")
                && !env_brew.is_empty()
            {
                return Some(PathBuf::from(env_brew));
            }
            if cfg!(target_os = "macos") {
                home.map(|h| h.join("Library/Caches/Homebrew"))
            } else if cfg!(unix) {
                cache_dir.map(|d| d.join("Homebrew"))
            } else {
                None
            }
        }
    }
}

fn is_safe_custom_cache_dir(path: &Path, home: Option<&Path>) -> bool {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if canon.parent().is_none() {
        return false;
    }
    if let Some(h) = home {
        let canon_home = fs::canonicalize(h).unwrap_or_else(|_| h.to_path_buf());
        if canon == canon_home {
            return false;
        }
    }
    true
}

/// Scans global developer cache buckets across supported ecosystems in parallel.
pub fn scan_caches(
    cargo_home_override: Option<&Path>,
    selected_buckets: &[CacheBucket],
    langs: &[Ecosystem],
) -> Result<CacheScanResult, String> {
    let start = Instant::now();
    let cargo_home = resolve_cargo_home(cargo_home_override)?;
    let home = dirs::home_dir();

    let bucket_list: Vec<CacheBucket> = if !selected_buckets.is_empty() {
        let mut seen = HashSet::new();
        selected_buckets
            .iter()
            .copied()
            .filter(|b| seen.insert(*b))
            .filter(|b| langs.is_empty() || langs.contains(&b.ecosystem()))
            .collect()
    } else {
        CacheBucket::ALL
            .into_iter()
            .filter(|b| langs.is_empty() || langs.contains(&b.ecosystem()))
            .collect()
    };

    let mut buckets: Vec<CacheBucketInfo> = bucket_list
        .into_par_iter()
        .filter_map(|bucket| {
            let path = resolve_bucket_path(bucket, &cargo_home, home.as_deref())?;
            Some(inspect_bucket(bucket, path))
        })
        .collect();

    buckets.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.ecosystem.cmp(&b.ecosystem))
            .then_with(|| a.id.cmp(b.id))
    });

    let total_size_bytes = buckets.iter().map(|b| b.size_bytes).sum();

    Ok(CacheScanResult {
        cargo_home,
        buckets,
        total_size_bytes,
        elapsed_ms: start.elapsed().as_millis(),
    })
}

fn inspect_bucket(bucket: CacheBucket, path: PathBuf) -> CacheBucketInfo {
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return CacheBucketInfo {
            ecosystem: bucket.ecosystem(),
            bucket,
            id: bucket.id(),
            label: bucket.label(),
            impact: bucket.impact(),
            impact_note: bucket.impact_note(),
            preserved_note: bucket.preserved_note(),
            path,
            exists: false,
            size_bytes: 0,
            file_count: 0,
        };
    };

    if !meta.file_type().is_dir() {
        return CacheBucketInfo {
            ecosystem: bucket.ecosystem(),
            bucket,
            id: bucket.id(),
            label: bucket.label(),
            impact: bucket.impact(),
            impact_note: bucket.impact_note(),
            preserved_note: bucket.preserved_note(),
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
        ecosystem: bucket.ecosystem(),
        bucket,
        id: bucket.id(),
        label: bucket.label(),
        impact: bucket.impact(),
        impact_note: bucket.impact_note(),
        preserved_note: bucket.preserved_note(),
        path,
        exists: true,
        size_bytes,
        file_count,
    }
}

/// Cleans the selected global cache buckets, verifying each path matches its
/// expected resolved directory and is a real non-symlink directory.
pub fn clean_caches(
    cargo_home: &Path,
    buckets: &[CacheBucketInfo],
    mode: CleanMode,
    cancel: &AtomicBool,
) -> CacheCleanSummary {
    clean_caches_with_progress(cargo_home, buckets, mode, cancel, |_| {})
}

/// Cleans the selected global cache buckets in parallel, invoking `on_done` after each bucket finishes.
pub fn clean_caches_with_progress<F>(
    cargo_home: &Path,
    buckets: &[CacheBucketInfo],
    mode: CleanMode,
    cancel: &AtomicBool,
    on_done: F,
) -> CacheCleanSummary
where
    F: Fn(&CacheCleanItemResult) + Sync,
{
    let start = Instant::now();
    let home = dirs::home_dir();
    let existing: Vec<&CacheBucketInfo> = buckets.iter().filter(|b| b.exists).collect();

    let results: Vec<CacheCleanItemResult> = existing
        .par_iter()
        .map(|info| {
            let item = if cancel.load(Ordering::Relaxed) {
                CacheCleanItemResult {
                    ecosystem: info.ecosystem,
                    bucket: info.bucket,
                    path: info.path.clone(),
                    size_bytes: info.size_bytes,
                    removed: false,
                    cancelled: true,
                    error: None,
                }
            } else {
                let expected = resolve_bucket_path(info.bucket, cargo_home, home.as_deref());
                let mut is_valid =
                    expected.as_deref() == Some(info.path.as_path()) && is_real_dir(&info.path);
                if is_valid
                    && matches!(
                        info.bucket,
                        CacheBucket::CargoTargetDir | CacheBucket::ZigCache
                    )
                {
                    is_valid = is_safe_custom_cache_dir(&info.path, home.as_deref());
                }

                if !is_valid {
                    CacheCleanItemResult {
                        ecosystem: info.ecosystem,
                        bucket: info.bucket,
                        path: info.path.clone(),
                        size_bytes: info.size_bytes,
                        removed: false,
                        cancelled: false,
                        error: Some(
                            "Refused to remove: path is not a valid developer cache directory"
                                .to_string(),
                        ),
                    }
                } else {
                    let res = if info.bucket == CacheBucket::GoModCache {
                        remove_directory_force_readonly(&info.path, mode)
                    } else {
                        remove_directory(&info.path, mode)
                    };

                    match res {
                        Ok(()) => CacheCleanItemResult {
                            ecosystem: info.ecosystem,
                            bucket: info.bucket,
                            path: info.path.clone(),
                            size_bytes: info.size_bytes,
                            removed: true,
                            cancelled: false,
                            error: None,
                        },
                        Err(err) => CacheCleanItemResult {
                            ecosystem: info.ecosystem,
                            bucket: info.bucket,
                            path: info.path.clone(),
                            size_bytes: info.size_bytes,
                            removed: false,
                            cancelled: false,
                            error: Some(err),
                        },
                    }
                }
            };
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
    fn scans_and_cleans_selected_cargo_buckets_by_lang() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join("registry/cache/index")).unwrap();
        fs::create_dir_all(home.join("registry/src/index")).unwrap();
        fs::write(home.join("registry/cache/index/a.crate"), vec![0u8; 400]).unwrap();
        fs::write(home.join("registry/src/index/lib.rs"), vec![0u8; 600]).unwrap();

        let scan = scan_caches(Some(home), &[], &[Ecosystem::Rust]).unwrap();
        assert!(scan.buckets.len() >= 4);
        assert_eq!(scan.total_size_bytes, 1000);

        let only_cache = scan_caches(
            Some(home),
            &[CacheBucket::CargoRegistryCache],
            &[Ecosystem::Rust],
        )
        .unwrap();
        assert_eq!(only_cache.buckets.len(), 1);
        assert_eq!(only_cache.total_size_bytes, 400);

        let cancel = AtomicBool::new(false);
        let summary = clean_caches(home, &only_cache.buckets, CleanMode::Permanent, &cancel);
        assert_eq!(summary.cleaned_count, 1);
        assert_eq!(summary.failed_count, 0);
        assert_eq!(summary.freed_bytes, 400);
        assert!(!home.join("registry/cache").exists());
        assert!(home.join("registry/src/index/lib.rs").exists());
    }
}
