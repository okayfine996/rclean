use std::fmt;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use serde::Serialize;

use crate::apps::{AppCategory, AppCleanerId};
use crate::cleaner::CleanImpact;
use crate::ecosystem::{ArtifactKind, Ecosystem};

/// A fast, safe, interactive multi-language developer build artifact and cache cleaner.
#[derive(Debug, Clone, Parser)]
#[command(name = "xclean", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Root directories (or direct artifact paths) to scan [default: user home `~` and `.`].
    pub paths: Vec<PathBuf>,

    /// Restrict scanning to specific ecosystems (comma-separated or repeatable).
    #[arg(short = 'l', long = "lang", value_enum, value_delimiter = ',')]
    pub langs: Vec<Ecosystem>,

    /// Filter artifacts by kind: `all`, `build` (pure rebuildable outputs), or `deps` (downloaded dependencies).
    #[arg(long, value_enum)]
    pub kind: Option<KindFilter>,

    /// Skip confirmation prompt and delete immediately.
    #[arg(short, long)]
    pub yes: bool,

    /// Preview matching artifact directories without deleting anything.
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// Force full-screen interactive TUI mode.
    #[arg(short = 'i', long, conflicts_with_all = ["no_tui", "yes", "dry_run", "json"])]
    pub interactive: bool,

    /// Force classic CLI mode even when running in a terminal.
    #[arg(long)]
    pub no_tui: bool,

    /// Move artifacts to the OS Trash / Recycle Bin instead of permanent deletion.
    #[arg(long)]
    pub trash: bool,

    /// Clean only a specific artifact profile inside Rust `target` directories.
    #[arg(short = 'p', long, value_enum, default_value_t = CleanProfile::All)]
    pub profile: CleanProfile,

    /// Maximum directory traversal depth.
    #[arg(short = 'd', long)]
    pub max_depth: Option<usize>,

    /// Minimum reclaimable size to include (e.g. 100MB, 1.5GB, 500K).
    #[arg(short = 'm', long, value_parser = parse_size)]
    pub min_size: Option<u64>,

    /// Only include targets unmodified for at least this many days.
    #[arg(short = 'o', long)]
    pub older_than: Option<u64>,

    /// Keep the N most recently modified projects untouched.
    #[arg(short = 'k', long)]
    pub keep_recent: Option<usize>,

    /// Exclude directory names or wildcard patterns (repeatable).
    #[arg(short = 'e', long = "exclude")]
    pub excludes: Vec<String>,

    /// Traverse hidden directories (still skips .git, .hg, .svn).
    #[arg(long)]
    pub include_hidden: bool,

    /// Allow cleaning Rust targets that appear locked by an active Cargo build.
    #[arg(long)]
    pub include_locked: bool,

    /// Sort order for discovered projects.
    #[arg(long, value_enum)]
    pub sort: Option<SortField>,

    /// Number of parallel worker threads (>= 1).
    #[arg(short = 'j', long)]
    pub jobs: Option<usize>,

    /// Suppress table and progress output; only print errors and concise result.
    #[arg(short, long)]
    pub quiet: bool,

    /// Show scan warnings and additional diagnostic details.
    #[arg(short, long)]
    pub verbose: bool,

    /// Print machine-readable JSON output (requires --yes or --dry-run).
    #[arg(long)]
    pub json: bool,

    /// Disable ANSI color output.
    #[arg(long)]
    pub no_color: bool,

    /// Path to a custom TOML config file.
    #[arg(long, env = "XCLEAN_CONFIG", global = true)]
    pub config: Option<PathBuf>,

    /// Ignore user configuration files and run with built-in defaults.
    #[arg(long, global = true)]
    pub no_config: bool,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Inspect and clean global developer caches (Cargo, npm/pnpm/yarn, pip/uv, Gradle/Maven, Go, Xcode).
    Cache(CacheArgs),

    /// Inspect and clean developer software caches (IDEs, AI tools, Xcode, browsers, Docker, Postman).
    Apps(AppsArgs),

    /// Manage persistent `xclean` configuration (`config.toml`).
    Config(ConfigArgs),

    /// Generate shell completion scripts.
    Completions {
        /// Target shell (`bash`, `zsh`, `fish`, `powershell`, `elvish`).
        shell: Shell,
    },
}

#[derive(Debug, Clone, Args)]
pub struct CacheArgs {
    /// Restrict operation to specific ecosystems (comma-separated or repeatable).
    #[arg(short = 'l', long = "lang", value_enum, value_delimiter = ',')]
    pub langs: Vec<Ecosystem>,

    /// Skip confirmation prompt and delete immediately.
    #[arg(short, long)]
    pub yes: bool,

    /// Preview cache buckets without deleting anything.
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// Move cache directories to OS Trash instead of permanent deletion.
    #[arg(long)]
    pub trash: bool,

    /// Restrict operation to specific cache buckets (comma-separated or repeatable).
    #[arg(long, value_enum, value_delimiter = ',')]
    pub only: Vec<CacheBucket>,

    /// Override `CARGO_HOME` directory path.
    #[arg(long)]
    pub cargo_home: Option<PathBuf>,

    /// Number of parallel worker threads (>= 1).
    #[arg(short = 'j', long)]
    pub jobs: Option<usize>,

    /// Suppress table output; only print errors and concise summary.
    #[arg(short, long)]
    pub quiet: bool,

    /// Show exact cache paths, deletion impact, and preserved-data notes.
    #[arg(short, long)]
    pub verbose: bool,

    /// Print machine-readable JSON output (requires --yes or --dry-run).
    #[arg(long)]
    pub json: bool,

    /// Disable ANSI color output.
    #[arg(long)]
    pub no_color: bool,
}

#[derive(Debug, Clone, Args)]
pub struct AppsArgs {
    /// Restrict operation to specific software categories (comma-separated or repeatable).
    #[arg(short = 'c', long = "category", value_enum, value_delimiter = ',')]
    pub categories: Vec<AppCategory>,

    /// Restrict operation to specific software cleaners (comma-separated or repeatable).
    #[arg(long, value_enum, value_delimiter = ',')]
    pub only: Vec<AppCleanerId>,

    /// Include `re-dl` items (browser binaries, runtimes, DeviceSupport, hooks, HF models).
    #[arg(long)]
    pub include_redownload: bool,

    /// Include `review!` items (e.g. Xcode Archives that cannot be auto-regenerated).
    #[arg(long, alias = "include-caution")]
    pub include_review: bool,

    /// Include empty or not-installed software cleaners in table/JSON output.
    #[arg(long)]
    pub all: bool,

    /// Skip confirmation prompt and delete immediately.
    #[arg(short, long)]
    pub yes: bool,

    /// Preview software cache directories without deleting anything.
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// Move software cache directories to OS Trash instead of permanent deletion.
    #[arg(long)]
    pub trash: bool,

    /// Number of parallel worker threads (>= 1).
    #[arg(short = 'j', long)]
    pub jobs: Option<usize>,

    /// Suppress table output; only print errors and concise summary.
    #[arg(short, long)]
    pub quiet: bool,

    /// Show exact directory paths, sizes, deletion impact, and preserved-data notes.
    #[arg(short, long)]
    pub verbose: bool,

    /// Print machine-readable JSON output (requires --yes or --dry-run).
    #[arg(long)]
    pub json: bool,

    /// Disable ANSI color output.
    #[arg(long)]
    pub no_color: bool,
}

#[derive(Debug, Clone, Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub action: ConfigAction,
}

#[derive(Debug, Clone, Subcommand)]
pub enum ConfigAction {
    /// Write a starter `config.toml` file.
    Init {
        /// Overwrite an existing configuration file.
        #[arg(long)]
        force: bool,
    },
    /// Show the effective configuration path and contents.
    Show,
    /// Print the default configuration file path.
    Path,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanProfile {
    #[default]
    All,
    Debug,
    Release,
    Doc,
    Incremental,
}

impl fmt::Display for CleanProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => f.write_str("all"),
            Self::Debug => f.write_str("debug"),
            Self::Release => f.write_str("release"),
            Self::Doc => f.write_str("doc"),
            Self::Incremental => f.write_str("incremental"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SortField {
    #[default]
    Size,
    Age,
    Name,
    Files,
}

impl SortField {
    pub fn next(self) -> Self {
        match self {
            Self::Size => Self::Age,
            Self::Age => Self::Name,
            Self::Name => Self::Files,
            Self::Files => Self::Size,
        }
    }

    pub fn parse_str(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "size" => Ok(Self::Size),
            "age" => Ok(Self::Age),
            "name" => Ok(Self::Name),
            "files" => Ok(Self::Files),
            other => Err(format!(
                "invalid sort field '{other}' (expected size, age, name, or files)"
            )),
        }
    }
}

impl fmt::Display for SortField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Size => f.write_str("size"),
            Self::Age => f.write_str("age"),
            Self::Name => f.write_str("name"),
            Self::Files => f.write_str("files"),
        }
    }
}

/// Filter separating pure rebuildable build outputs from downloaded dependencies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KindFilter {
    #[default]
    All,
    Build,
    Deps,
}

impl KindFilter {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Build,
            Self::Build => Self::Deps,
            Self::Deps => Self::All,
        }
    }

    pub fn matches(self, kind: ArtifactKind) -> bool {
        match self {
            Self::All => true,
            Self::Build => kind == ArtifactKind::Build,
            Self::Deps => kind == ArtifactKind::Deps,
        }
    }

    pub fn parse_str(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "all" => Ok(Self::All),
            "build" => Ok(Self::Build),
            "deps" | "dep" | "dependencies" => Ok(Self::Deps),
            other => Err(format!(
                "invalid kind filter '{other}' (expected all, build, or deps)"
            )),
        }
    }
}

impl fmt::Display for KindFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => f.write_str("all"),
            Self::Build => f.write_str("build"),
            Self::Deps => f.write_str("deps"),
        }
    }
}

/// Supported global developer cache buckets across ecosystems.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CacheBucket {
    #[value(alias = "registry-cache")]
    CargoRegistryCache,
    #[value(alias = "registry-src")]
    CargoRegistrySrc,
    #[value(alias = "git-checkouts")]
    CargoGitCheckouts,
    #[value(alias = "git-db")]
    CargoGitDb,
    CargoTargetDir,
    NpmCache,
    PnpmStore,
    YarnCache,
    BunCache,
    PipCache,
    UvCache,
    GradleCache,
    MavenRepo,
    GoBuildCache,
    GoModCache,
    XcodeDerivedData,
    SwiftPmCache,
    CocoaPodsCache,
    PubCache,
    ZigCache,
    HomebrewCache,
}

impl CacheBucket {
    pub const ALL: [Self; 21] = [
        Self::CargoRegistryCache,
        Self::CargoRegistrySrc,
        Self::CargoGitCheckouts,
        Self::CargoGitDb,
        Self::CargoTargetDir,
        Self::NpmCache,
        Self::PnpmStore,
        Self::YarnCache,
        Self::BunCache,
        Self::PipCache,
        Self::UvCache,
        Self::GradleCache,
        Self::MavenRepo,
        Self::GoBuildCache,
        Self::GoModCache,
        Self::XcodeDerivedData,
        Self::SwiftPmCache,
        Self::CocoaPodsCache,
        Self::PubCache,
        Self::ZigCache,
        Self::HomebrewCache,
    ];

    pub fn ecosystem(self) -> Ecosystem {
        match self {
            Self::CargoRegistryCache
            | Self::CargoRegistrySrc
            | Self::CargoGitCheckouts
            | Self::CargoGitDb
            | Self::CargoTargetDir => Ecosystem::Rust,
            Self::NpmCache | Self::PnpmStore | Self::YarnCache | Self::BunCache => Ecosystem::Node,
            Self::PipCache | Self::UvCache => Ecosystem::Python,
            Self::GradleCache | Self::MavenRepo => Ecosystem::Java,
            Self::GoBuildCache | Self::GoModCache => Ecosystem::Go,
            Self::XcodeDerivedData | Self::SwiftPmCache | Self::CocoaPodsCache => Ecosystem::Swift,
            Self::PubCache => Ecosystem::Flutter,
            Self::ZigCache => Ecosystem::Zig,
            Self::HomebrewCache => Ecosystem::System,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::CargoRegistryCache => "cargo/registry-cache",
            Self::CargoRegistrySrc => "cargo/registry-src",
            Self::CargoGitCheckouts => "cargo/git-checkouts",
            Self::CargoGitDb => "cargo/git-db",
            Self::CargoTargetDir => "cargo/target-dir",
            Self::NpmCache => "npm-cache",
            Self::PnpmStore => "pnpm-store",
            Self::YarnCache => "yarn-cache",
            Self::BunCache => "bun-cache",
            Self::PipCache => "pip-cache",
            Self::UvCache => "uv-cache",
            Self::GradleCache => "gradle-cache",
            Self::MavenRepo => "maven-repo",
            Self::GoBuildCache => "go-build-cache",
            Self::GoModCache => "go-mod-cache",
            Self::XcodeDerivedData => "xcode-derived-data",
            Self::SwiftPmCache => "swiftpm-cache",
            Self::CocoaPodsCache => "cocoapods-cache",
            Self::PubCache => "pub-cache",
            Self::ZigCache => "zig-cache",
            Self::HomebrewCache => "homebrew-cache",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CargoRegistryCache => "Cargo registry archives (.crate)",
            Self::CargoRegistrySrc => "Cargo unpacked crate sources",
            Self::CargoGitCheckouts => "Cargo git dependency checkouts",
            Self::CargoGitDb => "Cargo bare git repositories",
            Self::CargoTargetDir => "Cargo shared CARGO_TARGET_DIR",
            Self::NpmCache => "npm package cache",
            Self::PnpmStore => "pnpm content-addressable store",
            Self::YarnCache => "Yarn package cache",
            Self::BunCache => "Bun package install cache",
            Self::PipCache => "pip HTTP & wheel cache",
            Self::UvCache => "uv package cache",
            Self::GradleCache => "Gradle dependency & build cache",
            Self::MavenRepo => "Maven local repository (.m2)",
            Self::GoBuildCache => "Go build cache",
            Self::GoModCache => "Go downloaded module cache",
            Self::XcodeDerivedData => "Xcode DerivedData builds",
            Self::SwiftPmCache => "SwiftPM global repository cache",
            Self::CocoaPodsCache => "CocoaPods spec & pod cache",
            Self::PubCache => "Dart / Flutter pub cache",
            Self::ZigCache => "Zig global build cache",
            Self::HomebrewCache => "Homebrew downloaded bottles & archives",
        }
    }

    pub fn impact(self) -> CleanImpact {
        match self {
            Self::CargoTargetDir | Self::GoBuildCache | Self::XcodeDerivedData | Self::ZigCache => {
                CleanImpact::Safe
            }
            _ => CleanImpact::Redownload,
        }
    }

    pub fn impact_note(self) -> &'static str {
        match self {
            Self::CargoTargetDir => "Auto-rebuilt locally on next cargo build; no downloads needed",
            Self::GoBuildCache => "Auto-rebuilt locally on next go build; no downloads needed",
            Self::XcodeDerivedData => {
                "Auto-rebuilt locally by Xcode on next build (first build slower)"
            }
            Self::ZigCache => "Auto-rebuilt locally on next zig build; no downloads needed",
            Self::PnpmStore => {
                "Existing node_modules stay intact (hardlinked); future installs re-download"
            }
            Self::CargoRegistryCache
            | Self::CargoRegistrySrc
            | Self::CargoGitCheckouts
            | Self::CargoGitDb => "Future cargo builds re-download needed crates; projects intact",
            Self::NpmCache | Self::YarnCache | Self::BunCache => {
                "Existing node_modules stay intact; future installs re-download"
            }
            Self::PipCache | Self::UvCache => {
                "Existing virtualenvs stay intact; future installs re-download"
            }
            Self::GradleCache | Self::MavenRepo => {
                "Next Gradle/Maven build re-downloads dependencies (slower offline)"
            }
            Self::GoModCache => "Next go build re-downloads Go modules; go.sum unchanged",
            Self::SwiftPmCache | Self::CocoaPodsCache => {
                "Future SwiftPM/pod installs re-download packages; projects intact"
            }
            Self::PubCache => "Future 'dart/flutter pub get' re-downloads packages",
            Self::HomebrewCache => {
                "Installed brew formulas stay intact; future reinstalls re-download"
            }
        }
    }

    pub fn preserved_note(self) -> &'static str {
        match self {
            Self::CargoRegistryCache
            | Self::CargoRegistrySrc
            | Self::CargoGitCheckouts
            | Self::CargoGitDb
            | Self::CargoTargetDir => {
                "Preserves ~/.cargo/config.toml, credentials & installed bin/ tools"
            }
            Self::NpmCache | Self::PnpmStore | Self::YarnCache | Self::BunCache => {
                "Preserves project source, lockfiles & installed node_modules"
            }
            Self::PipCache | Self::UvCache => "Preserves project source & existing virtualenvs",
            Self::GradleCache | Self::MavenRepo => {
                "Preserves project source, build files & gradle.properties"
            }
            Self::GoBuildCache | Self::GoModCache => {
                "Preserves project source, go.mod, go.sum & compiled go/bin binaries"
            }
            Self::XcodeDerivedData | Self::SwiftPmCache | Self::CocoaPodsCache => {
                "Preserves Xcode projects, Archives & committed .swiftpm schemes"
            }
            Self::PubCache => "Preserves Flutter/Dart project source & pubspec.lock",
            Self::ZigCache => "Preserves Zig project source & build.zig",
            Self::HomebrewCache => "Preserves all installed Homebrew apps & formulas",
        }
    }
}

impl fmt::Display for CacheBucket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// Parses a human-readable byte size string using 1024-based units.
///
/// Supported suffixes (case-insensitive): `""`, `b`, `k`, `kb`, `kib`,
/// `m`, `mb`, `mib`, `g`, `gb`, `gib`, `t`, `tb`, `tib`.
pub fn parse_size(input: &str) -> Result<u64, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("size cannot be empty".to_string());
    }

    if trimmed.starts_with('-') {
        return Err(format!("size cannot be negative: '{trimmed}'"));
    }

    let split_idx = trimmed
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(trimmed.len());

    let (num_part, unit_part) = trimmed.split_at(split_idx);
    if num_part.is_empty() {
        return Err(format!("invalid size '{trimmed}': missing numeric value"));
    }

    if num_part == "." || num_part.chars().filter(|&c| c == '.').count() > 1 {
        return Err(format!("invalid number in size '{trimmed}'"));
    }

    let unit = unit_part.trim().to_ascii_lowercase();
    let multiplier: u64 = match unit.as_str() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1024,
        "m" | "mb" | "mib" => 1024_u64.pow(2),
        "g" | "gb" | "gib" => 1024_u64.pow(3),
        "t" | "tb" | "tib" => 1024_u64.pow(4),
        _ => {
            return Err(format!(
                "unknown size unit '{unit_part}' in '{trimmed}' (expected B, K/KB/KiB, M/MB/MiB, G/GB/GiB, or T/TB/TiB)"
            ));
        }
    };

    if !num_part.contains('.') {
        let integer: u64 = num_part
            .parse()
            .map_err(|_| format!("invalid or overflowing integer in size '{trimmed}'"))?;
        return integer
            .checked_mul(multiplier)
            .ok_or_else(|| format!("size overflows u64: '{trimmed}'"));
    }

    let value: f64 = num_part
        .parse()
        .map_err(|_| format!("invalid number in size '{trimmed}'"))?;
    if !value.is_finite() || value < 0.0 {
        return Err(format!("invalid number in size '{trimmed}'"));
    }

    let scaled = value * (multiplier as f64);
    if !scaled.is_finite() || scaled > (u64::MAX as f64) {
        return Err(format!("size overflows u64: '{trimmed}'"));
    }

    let bytes = scaled.round();
    if !bytes.is_finite() || bytes >= 18_446_744_073_709_551_616.0 {
        return Err(format!("size overflows u64: '{trimmed}'"));
    }

    Ok(bytes as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_integer_sizes() {
        assert_eq!(parse_size("0").unwrap(), 0);
        assert_eq!(parse_size("42").unwrap(), 42);
        assert_eq!(parse_size("512B").unwrap(), 512);
        assert_eq!(parse_size("10k").unwrap(), 10 * 1024);
        assert_eq!(parse_size("10 KB").unwrap(), 10 * 1024);
        assert_eq!(parse_size("2KiB").unwrap(), 2 * 1024);
        assert_eq!(parse_size("100MB").unwrap(), 100 * 1024 * 1024);
        assert_eq!(parse_size("1g").unwrap(), 1024 * 1024 * 1024);
        assert_eq!(parse_size("1TB").unwrap(), 1024_u64.pow(4));
    }

    #[test]
    fn parses_decimal_sizes() {
        assert_eq!(parse_size("1.5KB").unwrap(), 1536);
        assert_eq!(parse_size("0.5MB").unwrap(), 512 * 1024);
        assert_eq!(parse_size("1.5gb").unwrap(), 1_610_612_736);
    }

    #[test]
    fn rejects_invalid_sizes() {
        assert!(parse_size("").is_err());
        assert!(parse_size("   ").is_err());
        assert!(parse_size("-10MB").is_err());
        assert!(parse_size("MB").is_err());
        assert!(parse_size(".").is_err());
        assert!(parse_size("1.2.3MB").is_err());
        assert!(parse_size("10PB").is_err());
        assert!(parse_size("999999999TB").is_err());
        assert!(parse_size("18446744073709551616").is_err());
    }

    #[test]
    fn cycles_and_parses_sort_fields() {
        assert_eq!(SortField::Size.next(), SortField::Age);
        assert_eq!(SortField::Age.next(), SortField::Name);
        assert_eq!(SortField::Name.next(), SortField::Files);
        assert_eq!(SortField::Files.next(), SortField::Size);
        assert_eq!(SortField::parse_str("AGE").unwrap(), SortField::Age);
        assert!(SortField::parse_str("bogus").is_err());
    }
}
