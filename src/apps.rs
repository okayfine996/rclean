use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use clap::ValueEnum;
use rayon::prelude::*;
use serde::Serialize;
use walkdir::WalkDir;

use crate::cleaner::{
    CleanImpact, CleanMode, PathSizeInfo, is_real_dir, is_safe_target_dir, remove_directory,
    remove_directory_force_readonly,
};

/// Logical category grouping developer software cleaners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppCategory {
    Ide,
    Apple,
    Ai,
    Browser,
    Container,
    Tools,
}

impl AppCategory {
    pub const ALL: [Self; 6] = [
        Self::Ide,
        Self::Apple,
        Self::Ai,
        Self::Browser,
        Self::Container,
        Self::Tools,
    ];

    /// Short lowercase identifier matching the CLI `--category` value.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Ide => "ide",
            Self::Apple => "apple",
            Self::Ai => "ai",
            Self::Browser => "browser",
            Self::Container => "container",
            Self::Tools => "tools",
        }
    }
}

impl fmt::Display for AppCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.short_label())
    }
}

/// Declarative metadata record for one developer software cleaner.
struct AppSpec {
    id: &'static str,
    name: &'static str,
    category: AppCategory,
    impact: CleanImpact,
    impact_note: &'static str,
    preserved_note: &'static str,
    description: &'static str,
    process_markers: &'static [&'static str],
}

/// Supported developer software cleaners across IDEs, Apple, AI, browsers, containers, and tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppCleanerId {
    // IDE
    Vscode,
    VscodeInsiders,
    Cursor,
    Windsurf,
    Trae,
    Zed,
    Jetbrains,
    AndroidStudio,
    // Apple
    XcodeCaches,
    XcodeDeviceSupport,
    XcodeArchives,
    // AI
    Claude,
    Codex,
    CodexRuntimes,
    Antigravity,
    OllamaCache,
    Huggingface,
    // Browser & Electron testing
    Playwright,
    Puppeteer,
    Cypress,
    Selenium,
    Electron,
    // Container & build tooling
    DockerCache,
    Orbstack,
    Colima,
    CompilerCache,
    PreCommit,
    DevCliCaches,
    // Tools
    Postman,
    Insomnia,
    Bruno,
    Warp,
    Iterm2,
    Slack,
    Discord,
    Figma,
}

macro_rules! app_spec {
    (
        id: $id:literal,
        name: $name:literal,
        category: $cat:expr,
        impact: $impact:expr,
        impact_note: $imp_note:literal,
        preserved_note: $pres_note:literal,
        description: $desc:literal,
        markers: $markers:expr $(,)?
    ) => {{
        const SPEC: AppSpec = AppSpec {
            id: $id,
            name: $name,
            category: $cat,
            impact: $impact,
            impact_note: $imp_note,
            preserved_note: $pres_note,
            description: $desc,
            process_markers: $markers,
        };
        &SPEC
    }};
}

impl AppCleanerId {
    pub const ALL: [Self; 36] = [
        Self::Vscode,
        Self::VscodeInsiders,
        Self::Cursor,
        Self::Windsurf,
        Self::Trae,
        Self::Zed,
        Self::Jetbrains,
        Self::AndroidStudio,
        Self::XcodeCaches,
        Self::XcodeDeviceSupport,
        Self::XcodeArchives,
        Self::Claude,
        Self::Codex,
        Self::CodexRuntimes,
        Self::Antigravity,
        Self::OllamaCache,
        Self::Huggingface,
        Self::Playwright,
        Self::Puppeteer,
        Self::Cypress,
        Self::Selenium,
        Self::Electron,
        Self::DockerCache,
        Self::Orbstack,
        Self::Colima,
        Self::CompilerCache,
        Self::PreCommit,
        Self::DevCliCaches,
        Self::Postman,
        Self::Insomnia,
        Self::Bruno,
        Self::Warp,
        Self::Iterm2,
        Self::Slack,
        Self::Discord,
        Self::Figma,
    ];

    fn spec(self) -> &'static AppSpec {
        match self {
            Self::Vscode => app_spec! {
                id: "vscode",
                name: "VS Code",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no settings or extensions lost",
                preserved_note: "Preserves settings.json, keybindings, extensions & workspace state",
                description: "Caches, CachedData, logs & updater",
                markers: &["visual studio code.app/", "exe:code"],
            },
            Self::VscodeInsiders => app_spec! {
                id: "vscode-insiders",
                name: "VS Code Insiders",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no settings or extensions lost",
                preserved_note: "Preserves settings.json, keybindings, extensions & workspace state",
                description: "Insiders caches, CachedData, logs & updater",
                markers: &["visual studio code - insiders.app/", "exe:code-insiders"],
            },
            Self::Cursor => app_spec! {
                id: "cursor",
                name: "Cursor",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no chats, settings or extensions lost",
                preserved_note: "Preserves settings, extensions, chats & globalStorage databases",
                description: "Caches, CachedData, logs & updater",
                markers: &["cursor.app/", "exe:cursor"],
            },
            Self::Windsurf => app_spec! {
                id: "windsurf",
                name: "Windsurf",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no settings or extensions lost",
                preserved_note: "Preserves settings, extensions, chats & globalStorage databases",
                description: "Caches, CachedData, logs & updater",
                markers: &["windsurf.app/", "exe:windsurf"],
            },
            Self::Trae => app_spec! {
                id: "trae",
                name: "Trae",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no settings or extensions lost",
                preserved_note: "Preserves settings, extensions, chats & globalStorage databases",
                description: "Caches, CachedData, logs & updater",
                markers: &["trae.app/", "exe:trae"],
            },
            Self::Zed => app_spec! {
                id: "zed",
                name: "Zed",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no settings or extensions lost",
                preserved_note: "Preserves settings, extensions, db & threads",
                description: "Caches, logs & hang traces",
                markers: &["zed.app/", "exe:zed", "exe:zed-editor"],
            },
            Self::Jetbrains => app_spec! {
                id: "jetbrains",
                name: "JetBrains IDEs",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                impact_note: "Re-indexes projects on next launch (1–5 min); no settings or plugins lost",
                preserved_note: "Preserves IDE config, plugins, licenses & project .idea folders",
                description: "IDE index caches & logs across versions",
                markers: &[
                    "intellij idea.app/",
                    "webstorm.app/",
                    "pycharm.app/",
                    "rustrover.app/",
                    "goland.app/",
                    "clion.app/",
                    "rider.app/",
                    "datagrip.app/",
                    "phpstorm.app/",
                    "rubymine.app/",
                    "jetbrains toolbox.app/",
                    "exe:idea",
                    "exe:rustrover",
                    "exe:webstorm",
                    "exe:pycharm",
                    "exe:goland",
                    "exe:clion",
                ],
            },
            Self::AndroidStudio => app_spec! {
                id: "android-studio",
                name: "Android Studio",
                category: AppCategory::Ide,
                impact: CleanImpact::Safe,
                impact_note: "Re-indexes on next launch; SDK temp files re-fetched only if interrupted",
                preserved_note: "Preserves ~/.android/avd emulators, SDK platforms & keystores",
                description: "Studio caches, logs & SDK temp downloads",
                markers: &["android studio.app/", "exe:studio", "exe:studio.sh"],
            },
            Self::XcodeCaches => app_spec! {
                id: "xcode-caches",
                name: "Xcode Caches",
                category: AppCategory::Apple,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt by Xcode & Simulator on next run; no data lost",
                preserved_note: "Preserves DerivedData (in Caches tab), Archives, DeviceSupport & Simulator devices",
                description: "Xcode & CoreSimulator caches, logs & temp",
                markers: &["xcode.app/contents/macos/xcode", "exe:xcodebuild"],
            },
            Self::XcodeDeviceSupport => app_spec! {
                id: "xcode-device-support",
                name: "Xcode DeviceSupport",
                category: AppCategory::Apple,
                impact: CleanImpact::Redownload,
                impact_note: "Debug symbols re-copied/re-downloaded when connecting a physical device",
                preserved_note: "Preserves Xcode projects, Archives & Simulator devices",
                description: "iOS/watchOS/tvOS/visionOS debug symbols",
                markers: &["xcode.app/contents/macos/xcode", "exe:xcodebuild"],
            },
            Self::XcodeArchives => app_spec! {
                id: "xcode-archives",
                name: "Xcode Archives",
                category: AppCategory::Apple,
                impact: CleanImpact::Review,
                impact_note: "Deletes past .xcarchive builds & dSYMs — CANNOT be auto-regenerated",
                preserved_note: "Keep archives needed for App Store crash report symbolication",
                description: "Archived app builds (.xcarchive & dSYMs)",
                markers: &["xcode.app/contents/macos/xcode", "exe:xcodebuild"],
            },
            Self::Claude => app_spec! {
                id: "claude",
                name: "Claude",
                category: AppCategory::Ai,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no history, plans or settings lost",
                preserved_note: "Preserves ~/.claude/projects, transcripts, settings.json, downloads & skills",
                description: "Claude Code/Desktop caches, debug logs & telemetry",
                markers: &["claude.app/", "exe:claude"],
            },
            Self::Codex => app_spec! {
                id: "codex",
                name: "Codex",
                category: AppCategory::Ai,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no sessions, history or auth lost",
                preserved_note: "Preserves ~/.codex/auth.json, config.toml, history & sessions",
                description: "Codex CLI/Desktop caches & logs",
                markers: &["codex.app/", "exe:codex"],
            },
            Self::CodexRuntimes => app_spec! {
                id: "codex-runtimes",
                name: "Codex Runtimes",
                category: AppCategory::Ai,
                impact: CleanImpact::Redownload,
                impact_note: "Re-downloaded automatically by Codex on next run (~1 GB)",
                preserved_note: "Preserves ~/.codex config, auth & session history",
                description: "Cached Codex runtime binaries",
                markers: &["codex.app/", "exe:codex"],
            },
            Self::Antigravity => app_spec! {
                id: "antigravity",
                name: "Antigravity",
                category: AppCategory::Ai,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; no settings or credentials lost",
                preserved_note: "Preserves credentials, settings & conversation data",
                description: "Antigravity & Gemini desktop caches",
                markers: &["antigravity.app/", "gemini.app/"],
            },
            Self::OllamaCache => app_spec! {
                id: "ollama-cache",
                name: "Ollama Cache",
                category: AppCategory::Ai,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next run; downloaded models are NOT deleted",
                preserved_note: "Preserves ~/.ollama/models, config.json & history",
                description: "Ollama temp cache & logs",
                markers: &["ollama.app/", "exe:ollama"],
            },
            Self::Huggingface => app_spec! {
                id: "huggingface",
                name: "Hugging Face Hub",
                category: AppCategory::Ai,
                impact: CleanImpact::Redownload,
                impact_note: "Deleted models/datasets must be re-downloaded from Hugging Face",
                preserved_note: "Preserves HF tokens, config & local project code",
                description: "Downloaded Hugging Face Hub model & dataset cache",
                markers: &[],
            },
            Self::Playwright => app_spec! {
                id: "playwright",
                name: "Playwright Browsers",
                category: AppCategory::Browser,
                impact: CleanImpact::Redownload,
                impact_note: "Re-run 'npx playwright install' before running Playwright tests",
                preserved_note: "Preserves project test suites, configs & node_modules",
                description: "Playwright browser binaries & ffmpeg cache",
                markers: &[],
            },
            Self::Puppeteer => app_spec! {
                id: "puppeteer",
                name: "Puppeteer Browsers",
                category: AppCategory::Browser,
                impact: CleanImpact::Redownload,
                impact_note: "Re-downloaded automatically on next Puppeteer install/run",
                preserved_note: "Preserves project test suites, configs & node_modules",
                description: "Puppeteer downloaded browser binaries",
                markers: &[],
            },
            Self::Cypress => app_spec! {
                id: "cypress",
                name: "Cypress Binaries",
                category: AppCategory::Browser,
                impact: CleanImpact::Redownload,
                impact_note: "Re-run 'npx cypress install' before running Cypress tests",
                preserved_note: "Preserves project test suites, configs & node_modules",
                description: "Cypress cached test runner binaries",
                markers: &[],
            },
            Self::Selenium => app_spec! {
                id: "selenium",
                name: "Selenium Drivers",
                category: AppCategory::Browser,
                impact: CleanImpact::Redownload,
                impact_note: "Re-downloaded automatically by Selenium Manager on next run",
                preserved_note: "Preserves project test suites, configs & node_modules",
                description: "Selenium cached browser drivers",
                markers: &[],
            },
            Self::Electron => app_spec! {
                id: "electron",
                name: "Electron Caches",
                category: AppCategory::Browser,
                impact: CleanImpact::Redownload,
                impact_note: "Re-downloaded when building/packaging Electron apps",
                preserved_note: "Preserves project source code & installed app binaries",
                description: "Electron & electron-builder download caches",
                markers: &[],
            },
            Self::DockerCache => app_spec! {
                id: "docker-cache",
                name: "Docker Desktop Cache",
                category: AppCategory::Container,
                impact: CleanImpact::Safe,
                impact_note: "Logs & app caches recreated; containers/images/volumes untouched",
                preserved_note: "Preserves Docker.raw / ext4.vhdx VM disks, images & volumes",
                description: "Docker Desktop caches & logs",
                markers: &["docker.app/", "docker desktop.app/"],
            },
            Self::Orbstack => app_spec! {
                id: "orbstack",
                name: "OrbStack Cache",
                category: AppCategory::Container,
                impact: CleanImpact::Safe,
                impact_note: "Logs & app caches recreated; VMs and containers untouched",
                preserved_note: "Preserves OrbStack VMs, Docker images & volumes",
                description: "OrbStack caches & logs",
                markers: &["orbstack.app/", "exe:orbstack"],
            },
            Self::Colima => app_spec! {
                id: "colima",
                name: "Colima Cache",
                category: AppCategory::Container,
                impact: CleanImpact::Safe,
                impact_note: "Download caches re-fetched if needed; VM disks untouched",
                preserved_note: "Preserves ~/.colima/_lima VM disks & configs",
                description: "Colima download caches",
                markers: &["exe:colima"],
            },
            Self::CompilerCache => app_spec! {
                id: "compiler-cache",
                name: "ccache / sccache",
                category: AppCategory::Container,
                impact: CleanImpact::Safe,
                impact_note: "Next C/C++/Rust build recompiles without warm object cache (slower once)",
                preserved_note: "Preserves source code, toolchains, installed binaries & ccache configuration (protected directories skipped)",
                description: "C/C++/Rust ccache & sccache object caches",
                markers: &[],
            },
            Self::PreCommit => app_spec! {
                id: "pre-commit",
                name: "pre-commit Hooks",
                category: AppCategory::Container,
                impact: CleanImpact::Redownload,
                impact_note: "Git hooks re-download/re-install on next 'pre-commit run'",
                preserved_note: "Preserves .pre-commit-config.yaml & git repositories",
                description: "Cached pre-commit hook environments",
                markers: &[],
            },
            Self::DevCliCaches => app_spec! {
                id: "dev-cli-caches",
                name: "Dev CLI Caches",
                category: AppCategory::Container,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt by TypeScript, node-gyp, Prisma, SwiftLint & SwiftFormat",
                preserved_note: "Preserves Zig global cache (in Caches tab) & project files",
                description: "typescript, node-gyp, prisma, SwiftLint & SwiftFormat",
                markers: &[],
            },
            Self::Postman => app_spec! {
                id: "postman",
                name: "Postman",
                category: AppCategory::Tools,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; collections & logins preserved",
                preserved_note: "Preserves API collections, environments & auth tokens",
                description: "Caches, logs & updater",
                markers: &["postman.app/", "exe:postman"],
            },
            Self::Insomnia => app_spec! {
                id: "insomnia",
                name: "Insomnia",
                category: AppCategory::Tools,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; workspaces preserved",
                preserved_note: "Preserves API collections, environments & auth tokens",
                description: "Caches, logs & updater",
                markers: &["insomnia.app/", "exe:insomnia"],
            },
            Self::Bruno => app_spec! {
                id: "bruno",
                name: "Bruno",
                category: AppCategory::Tools,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; workspaces preserved",
                preserved_note: "Preserves API collections, environments & auth tokens",
                description: "Caches, logs & updater",
                markers: &["bruno.app/", "exe:bruno"],
            },
            Self::Warp => app_spec! {
                id: "warp",
                name: "Warp",
                category: AppCategory::Tools,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; terminal settings preserved",
                preserved_note: "Preserves Warp configs, workflows & login state",
                description: "Warp terminal caches & logs",
                markers: &["warp.app/", "exe:warp-terminal"],
            },
            Self::Iterm2 => app_spec! {
                id: "iterm2",
                name: "iTerm2",
                category: AppCategory::Tools,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; profiles & preferences preserved",
                preserved_note: "Preserves iTerm2 profiles, preferences & shell history",
                description: "iTerm2 caches",
                markers: &["iterm.app/", "exe:iterm2"],
            },
            Self::Slack => app_spec! {
                id: "slack",
                name: "Slack",
                category: AppCategory::Tools,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; logins & messages kept",
                preserved_note: "Preserves sessions, logins & local user prefs",
                description: "Slack caches, Service Worker & logs",
                markers: &["slack.app/", "exe:slack"],
            },
            Self::Discord => app_spec! {
                id: "discord",
                name: "Discord",
                category: AppCategory::Tools,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; logins & messages kept",
                preserved_note: "Preserves sessions, logins & local user prefs",
                description: "Discord caches, GPU cache & logs",
                markers: &["discord.app/", "exe:discord"],
            },
            Self::Figma => app_spec! {
                id: "figma",
                name: "Figma",
                category: AppCategory::Tools,
                impact: CleanImpact::Safe,
                impact_note: "Auto-rebuilt on next launch; cloud files & logins preserved",
                preserved_note: "Preserves Figma account state, local plugins & preferences",
                description: "Figma caches, logs & updater",
                markers: &["figma.app/", "exe:figma"],
            },
        }
    }

    pub fn id(self) -> &'static str {
        self.spec().id
    }

    pub fn name(self) -> &'static str {
        self.spec().name
    }

    pub fn category(self) -> AppCategory {
        self.spec().category
    }

    pub fn impact(self) -> CleanImpact {
        self.spec().impact
    }

    /// Clear, concrete explanation of what happens when this entry is deleted.
    pub fn impact_note(self) -> &'static str {
        self.spec().impact_note
    }

    /// Explicitly states what user data is guaranteed to remain untouched.
    pub fn preserved_note(self) -> &'static str {
        self.spec().preserved_note
    }

    pub fn description(self) -> &'static str {
        self.spec().description
    }

    /// Lowercase `.app` bundle markers or exact executable basenames for running-app detection.
    pub fn process_markers(self) -> &'static [&'static str] {
        self.spec().process_markers
    }
}

impl fmt::Display for AppCleanerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// Platform base directories injected into [`scan_apps_with_env`] for testability.
#[derive(Debug, Clone)]
pub struct AppEnvDirs {
    pub home: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
    pub data_local_dir: Option<PathBuf>,
    pub check_running: bool,
}

impl AppEnvDirs {
    /// Captures the current OS user's standard directories.
    pub fn system() -> Self {
        Self {
            home: dirs::home_dir(),
            cache_dir: dirs::cache_dir(),
            config_dir: dirs::config_dir(),
            data_local_dir: dirs::data_local_dir(),
            check_running: true,
        }
    }

    /// Canonicalized protected base roots that must never be deleted directly
    /// (for example via misconfigured environment variables like `HF_HOME=~/.cache`).
    fn forbidden_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        for dir in [
            self.home.as_deref(),
            self.cache_dir.as_deref(),
            self.config_dir.as_deref(),
            self.data_local_dir.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            let canon = if dir.exists() {
                fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
            } else {
                dir.to_path_buf()
            };
            if !roots.contains(&canon) {
                roots.push(canon);
            }
        }
        roots
    }
}

/// Metadata collected for one developer software cleaner.
#[derive(Debug, Clone, Serialize)]
pub struct AppCleanerInfo {
    pub id: AppCleanerId,
    pub slug: &'static str,
    pub name: &'static str,
    pub category: AppCategory,
    pub impact: CleanImpact,
    pub impact_note: &'static str,
    pub preserved_note: &'static str,
    pub description: &'static str,
    pub detail: String,
    pub paths: Vec<PathBuf>,
    pub path_sizes: Vec<PathSizeInfo>,
    pub exists: bool,
    pub is_running: bool,
    pub size_bytes: u64,
    pub file_count: u64,
}

/// Aggregated result of scanning developer software caches.
#[derive(Debug, Clone)]
pub struct AppScanResult {
    pub items: Vec<AppCleanerInfo>,
    pub total_size_bytes: u64,
    pub safe_size_bytes: u64,
    pub redownload_size_bytes: u64,
    pub review_size_bytes: u64,
    pub elapsed_ms: u128,
}

/// Outcome of attempting to clean one developer software entry.
#[derive(Debug, Clone, Serialize)]
pub struct AppCleanItemResult {
    pub id: AppCleanerId,
    pub slug: &'static str,
    pub name: &'static str,
    pub category: AppCategory,
    pub impact: CleanImpact,
    pub paths: Vec<PathBuf>,
    pub removed_paths: Vec<PathBuf>,
    pub size_bytes: u64,
    pub removed: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

/// Aggregated outcome of cleaning developer software caches.
#[derive(Debug, Clone)]
pub struct AppCleanSummary {
    pub results: Vec<AppCleanItemResult>,
    pub cleaned_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub freed_bytes: u64,
    pub mode: CleanMode,
    pub elapsed_ms: u128,
}

const ELECTRON_SAFE_SUBDIRS: &[&str] = &[
    "Cache",
    "CachedData",
    "CachedExtensionVSIXs",
    "Code Cache",
    "GPUCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "logs",
    "Crashpad",
    "Service Worker/CacheStorage",
];

fn safe_env_dir(var: &str, forbidden_roots: &[PathBuf]) -> Option<PathBuf> {
    let val = std::env::var_os(var)?;
    if val.is_empty() {
        return None;
    }
    let path = PathBuf::from(val);
    if !is_safe_target_dir(&path, forbidden_roots) {
        return None;
    }
    Some(path)
}

/// Compiler cache roots are removed recursively, so never select a root that
/// may contain ccache configuration. Treat an unreadable entry conservatively
/// and use symlink metadata so even a dangling configuration link is protected.
fn compiler_cache_has_config(path: &Path) -> bool {
    if !matches!(
        fs::symlink_metadata(path.join("ccache.conf")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound
    ) {
        return true;
    }

    let Ok(root) = fs::canonicalize(path) else {
        return false;
    };
    let inside = |config: &Path| {
        // Check the canonical parent as well as the file itself: deleting a
        // config symlink inside this root still destroys the configured path.
        let parent = config.parent().filter(|p| !p.as_os_str().is_empty());
        fs::canonicalize(parent.unwrap_or_else(|| Path::new(".")))
            .is_ok_and(|p| p.starts_with(&root))
            || fs::canonicalize(config).is_ok_and(|p| p.starts_with(&root))
    };

    if let Some(config) = std::env::var_os("CCACHE_CONFIGPATH").filter(|v| !v.is_empty())
        && inside(Path::new(&config))
    {
        return true;
    }

    // Also protect a configured ccache directory nested inside another
    // candidate, e.g. when the configured sccache root overlaps it.
    if let Some(dir) = std::env::var_os("CCACHE_DIR").filter(|v| !v.is_empty()) {
        let config = PathBuf::from(dir).join("ccache.conf");
        if !matches!(
            fs::symlink_metadata(&config),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound
        ) && inside(&config)
        {
            return true;
        }
    }

    false
}

fn push_electron_safe_subdirs(out: &mut Vec<PathBuf>, app_root: &Path) {
    for rel in ELECTRON_SAFE_SUBDIRS {
        out.push(app_root.join(rel));
    }
}

fn electron_app_root(env: &AppEnvDirs, dir_name: &str) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        env.home
            .as_ref()
            .map(|h| h.join("Library/Application Support").join(dir_name))
    } else {
        env.config_dir.as_ref().map(|c| c.join(dir_name))
    }
}

fn push_direct_real_subdirs(out: &mut Vec<PathBuf>, parent: &Path, prefix: Option<&str>) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if let Some(pfx) = prefix
            && !name_str.starts_with(pfx)
        {
            continue;
        }
        let path = entry.path();
        if is_real_dir(&path) {
            out.push(path);
        }
    }
}

fn push_windows_ide_subdirs(out: &mut Vec<PathBuf>, parent: &Path, prefix: Option<&str>) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if let Some(pfx) = prefix
            && !name_str.starts_with(pfx)
        {
            continue;
        }
        let dir = entry.path();
        if !is_real_dir(&dir) {
            continue;
        }
        for sub in ["caches", "index", "log", "tmp"] {
            let sub_path = dir.join(sub);
            if is_real_dir(&sub_path) {
                out.push(sub_path);
            }
        }
    }
}

fn dedup_safe_paths(candidates: Vec<PathBuf>, forbidden_roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut result = Vec::new();
    for path in candidates {
        if !is_safe_target_dir(&path, forbidden_roots) {
            continue;
        }
        let key = if path.exists() {
            fs::canonicalize(&path).unwrap_or_else(|_| path.clone())
        } else {
            path.clone()
        };
        if seen.insert(key) {
            result.push(path);
        }
    }
    result
}

/// Resolves safe candidate directories for a given [`AppCleanerId`].
///
/// The returned paths may not all exist on disk; callers check real non-symlink
/// directory metadata before inspecting or deleting. Every path is guaranteed not to be a
/// filesystem root or one of the user's base directories (`home`, `cache_dir`, `config_dir`,
/// `data_local_dir`).
pub fn resolve_app_paths(id: AppCleanerId, env: &AppEnvDirs) -> Vec<PathBuf> {
    let forbidden_roots = env.forbidden_roots();
    resolve_app_paths_with_roots(id, env, &forbidden_roots)
}

fn resolve_app_paths_with_roots(
    id: AppCleanerId,
    env: &AppEnvDirs,
    forbidden_roots: &[PathBuf],
) -> Vec<PathBuf> {
    let home = env.home.as_deref();
    let cache = env.cache_dir.as_deref();
    let local = env.data_local_dir.as_deref();
    let mut out = Vec::new();

    let push_electron_app =
        |out: &mut Vec<PathBuf>, dir_name: &str, mac_caches: &[&str], linux_cache: Option<&str>| {
            if let Some(root) = electron_app_root(env, dir_name) {
                push_electron_safe_subdirs(out, &root);
            }
            if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    for name in mac_caches {
                        out.push(h.join("Library/Caches").join(name));
                    }
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    out.push(l.join(dir_name).join("Cache"));
                }
            } else if let (Some(c), Some(name)) = (cache, linux_cache) {
                out.push(c.join(name));
            }
        };

    match id {
        AppCleanerId::Vscode => {
            push_electron_app(
                &mut out,
                "Code",
                &["com.microsoft.VSCode", "com.microsoft.VSCode.ShipIt"],
                Some("code"),
            );
            if let Some(h) = home
                && !cfg!(windows)
            {
                out.push(h.join(".cache/vscode-ripgrep"));
            }
        }
        AppCleanerId::VscodeInsiders => {
            push_electron_app(
                &mut out,
                "Code - Insiders",
                &[
                    "com.microsoft.VSCodeInsiders",
                    "com.microsoft.VSCodeInsiders.ShipIt",
                ],
                Some("code-insiders"),
            );
        }
        AppCleanerId::Cursor => {
            push_electron_app(
                &mut out,
                "Cursor",
                &["Cursor", "com.todesktop.230313mzl4w4u92.ShipIt"],
                Some("Cursor"),
            );
        }
        AppCleanerId::Windsurf => {
            push_electron_app(
                &mut out,
                "Windsurf",
                &["Windsurf", "com.exafunction.windsurf.ShipIt"],
                Some("Windsurf"),
            );
        }
        AppCleanerId::Trae => {
            push_electron_app(&mut out, "Trae", &["Trae"], Some("Trae"));
        }
        AppCleanerId::Zed => {
            if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/dev.zed.Zed"));
                    out.push(h.join("Library/Caches/Zed"));
                    out.push(h.join("Library/Logs/Zed"));
                    out.push(h.join("Library/Application Support/Zed/hang_traces"));
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    out.push(l.join("Zed/cache"));
                    out.push(l.join("Zed/logs"));
                }
            } else {
                if let Some(c) = cache {
                    out.push(c.join("zed"));
                }
                if let Some(h) = home {
                    out.push(h.join(".local/share/zed/logs"));
                }
            }
        }
        AppCleanerId::Jetbrains => {
            if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    push_direct_real_subdirs(&mut out, &h.join("Library/Caches/JetBrains"), None);
                    push_direct_real_subdirs(&mut out, &h.join("Library/Logs/JetBrains"), None);
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    push_windows_ide_subdirs(&mut out, &l.join("JetBrains"), None);
                }
            } else if let Some(c) = cache {
                push_direct_real_subdirs(&mut out, &c.join("JetBrains"), None);
            }
        }
        AppCleanerId::AndroidStudio => {
            if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    push_direct_real_subdirs(
                        &mut out,
                        &h.join("Library/Caches/Google"),
                        Some("AndroidStudio"),
                    );
                    push_direct_real_subdirs(
                        &mut out,
                        &h.join("Library/Logs/Google"),
                        Some("AndroidStudio"),
                    );
                    out.push(h.join("Library/Android/sdk/.temp"));
                    out.push(h.join("Library/Android/sdk/.downloadIntermediates"));
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    push_windows_ide_subdirs(&mut out, &l.join("Google"), Some("AndroidStudio"));
                    out.push(l.join("Android/Sdk/.temp"));
                    out.push(l.join("Android/Sdk/.downloadIntermediates"));
                }
            } else {
                if let Some(c) = cache {
                    push_direct_real_subdirs(&mut out, &c.join("Google"), Some("AndroidStudio"));
                }
                if let Some(h) = home {
                    out.push(h.join("Android/Sdk/.temp"));
                    out.push(h.join("Android/Sdk/.downloadIntermediates"));
                }
            }
            if let Some(h) = home {
                out.push(h.join(".android/cache"));
            }
        }
        AppCleanerId::XcodeCaches => {
            if cfg!(target_os = "macos")
                && let Some(h) = home
            {
                out.push(h.join("Library/Caches/com.apple.dt.Xcode"));
                out.push(h.join("Library/Caches/com.apple.dt.xcodebuild"));
                out.push(h.join("Library/Developer/Xcode/DeviceLogs"));
                out.push(h.join("Library/Developer/Xcode/DocumentationCache"));
                out.push(h.join("Library/Developer/CoreSimulator/Caches"));
                out.push(h.join("Library/Developer/CoreSimulator/Temp"));
            }
        }
        AppCleanerId::XcodeDeviceSupport => {
            if cfg!(target_os = "macos")
                && let Some(h) = home
            {
                out.push(h.join("Library/Developer/Xcode/iOS DeviceSupport"));
                out.push(h.join("Library/Developer/Xcode/watchOS DeviceSupport"));
                out.push(h.join("Library/Developer/Xcode/tvOS DeviceSupport"));
                out.push(h.join("Library/Developer/Xcode/visionOS DeviceSupport"));
            }
        }
        AppCleanerId::XcodeArchives => {
            if cfg!(target_os = "macos")
                && let Some(h) = home
            {
                out.push(h.join("Library/Developer/Xcode/Archives"));
            }
        }
        AppCleanerId::Claude => {
            if let Some(h) = home {
                for sub in [".claude/cache", ".claude/debug", ".claude/telemetry"] {
                    out.push(h.join(sub));
                }
            }
            push_electron_app(
                &mut out,
                "Claude",
                &[
                    "claude-cli-nodejs",
                    "com.anthropic.claudefordesktop",
                    "com.anthropic.claudefordesktop.ShipIt",
                ],
                Some("Claude"),
            );
        }
        AppCleanerId::Codex => {
            if let Some(h) = home {
                out.push(h.join(".codex/cache"));
                out.push(h.join(".codex/log"));
                if cfg!(target_os = "macos") {
                    out.push(h.join("Library/Caches/Codex"));
                }
            }
        }
        AppCleanerId::CodexRuntimes => {
            if let Some(h) = home {
                out.push(h.join(".cache/codex-runtimes"));
            }
        }
        AppCleanerId::Antigravity => {
            if let Some(h) = home {
                out.push(h.join(".cache/antigravity"));
                if cfg!(target_os = "macos") {
                    out.push(h.join("Library/Caches/com.google.GeminiMacOS"));
                }
            }
        }
        AppCleanerId::OllamaCache => {
            if let Some(h) = home {
                out.push(h.join(".ollama/cache"));
                out.push(h.join(".ollama/logs"));
                if cfg!(target_os = "macos") {
                    out.push(h.join("Library/Caches/ollama"));
                }
            }
        }
        AppCleanerId::Huggingface => {
            if let Some(hub_env) = safe_env_dir("HUGGINGFACE_HUB_CACHE", forbidden_roots) {
                out.push(hub_env);
            } else if let Some(hf_home) = safe_env_dir("HF_HOME", forbidden_roots) {
                out.push(hf_home.join("hub"));
                out.push(hf_home.join("xet"));
            } else if let Some(h) = home {
                out.push(h.join(".cache/huggingface/hub"));
                out.push(h.join(".cache/huggingface/xet"));
            }
        }
        AppCleanerId::Playwright => {
            if let Some(env_path) = safe_env_dir("PLAYWRIGHT_BROWSERS_PATH", forbidden_roots) {
                out.push(env_path);
            } else if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/ms-playwright"));
                    out.push(h.join("Library/Caches/ms-playwright-go"));
                    out.push(h.join("Library/Caches/org.webkit.Playwright"));
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    out.push(l.join("ms-playwright"));
                }
            } else if let Some(c) = cache {
                out.push(c.join("ms-playwright"));
            }
        }
        AppCleanerId::Puppeteer => {
            if let Some(env_path) = safe_env_dir("PUPPETEER_CACHE_DIR", forbidden_roots) {
                out.push(env_path);
            } else if let Some(h) = home {
                out.push(h.join(".cache/puppeteer"));
            }
        }
        AppCleanerId::Cypress => {
            if let Some(env_path) = safe_env_dir("CYPRESS_CACHE_FOLDER", forbidden_roots) {
                out.push(env_path);
            } else if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/Cypress"));
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    out.push(l.join("Cypress/Cache"));
                }
            } else if let Some(c) = cache {
                out.push(c.join("Cypress"));
            }
        }
        AppCleanerId::Selenium => {
            if let Some(h) = home {
                out.push(h.join(".cache/selenium"));
            }
        }
        AppCleanerId::Electron => {
            if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/electron"));
                    out.push(h.join("Library/Caches/electron-builder"));
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    out.push(l.join("electron/Cache"));
                    out.push(l.join("electron-builder/Cache"));
                }
            } else if let Some(c) = cache {
                out.push(c.join("electron"));
                out.push(c.join("electron-builder"));
            }
        }
        AppCleanerId::DockerCache => {
            if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/com.docker.docker"));
                    out.push(h.join("Library/Caches/Docker Desktop"));
                    out.push(h.join("Library/Containers/com.docker.docker/Data/log"));
                }
            } else if cfg!(windows)
                && let Some(l) = local
            {
                out.push(l.join("Docker/log"));
            }
        }
        AppCleanerId::Orbstack => {
            if cfg!(target_os = "macos")
                && let Some(h) = home
            {
                out.push(h.join("Library/Caches/dev.kuiper.OrbStack"));
                out.push(h.join(".orbstack/log"));
            }
        }
        AppCleanerId::Colima => {
            if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/colima"));
                }
            } else if let Some(c) = cache {
                out.push(c.join("colima"));
            }
        }
        AppCleanerId::CompilerCache => {
            if let Some(ccache) = safe_env_dir("CCACHE_DIR", forbidden_roots) {
                out.push(ccache);
            } else if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/ccache"));
                }
            } else if let Some(c) = cache {
                out.push(c.join("ccache"));
            }

            if let Some(sccache) = safe_env_dir("SCCACHE_DIR", forbidden_roots) {
                out.push(sccache);
            } else if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/Mozilla.sccache"));
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    out.push(l.join("Mozilla/sccache/cache"));
                }
            } else if let Some(c) = cache {
                out.push(c.join("sccache"));
            }
        }
        AppCleanerId::PreCommit => {
            if let Some(pre_commit) = safe_env_dir("PRE_COMMIT_HOME", forbidden_roots) {
                out.push(pre_commit);
            } else if let Some(h) = home {
                out.push(h.join(".cache/pre-commit"));
            }
        }
        AppCleanerId::DevCliCaches => {
            if let Some(h) = home {
                out.push(h.join(".cache/typescript"));
                out.push(h.join(".cache/node-gyp"));
                out.push(h.join(".cache/prisma"));
                if cfg!(target_os = "macos") {
                    out.push(h.join("Library/Caches/typescript"));
                    out.push(h.join("Library/Caches/node-gyp"));
                    out.push(h.join("Library/Caches/SwiftLint"));
                    out.push(h.join("Library/Caches/com.charcoaldesign.swiftformat"));
                }
            }
        }
        AppCleanerId::Postman => {
            push_electron_app(
                &mut out,
                "Postman",
                &["Postman", "com.postmanlabs.mac.ShipIt"],
                Some("Postman"),
            );
        }
        AppCleanerId::Insomnia => {
            push_electron_app(
                &mut out,
                "Insomnia",
                &["Insomnia", "com.insomnia.app.ShipIt"],
                Some("Insomnia"),
            );
        }
        AppCleanerId::Bruno => {
            push_electron_app(
                &mut out,
                "bruno",
                &["com.usebruno.app", "com.usebruno.app.ShipIt"],
                Some("bruno"),
            );
        }
        AppCleanerId::Warp => {
            if cfg!(target_os = "macos") {
                if let Some(h) = home {
                    out.push(h.join("Library/Caches/dev.warp.Warp-Stable"));
                    out.push(h.join("Library/Application Support/dev.warp.Warp-Stable/logs"));
                }
            } else if cfg!(windows) {
                if let Some(l) = local {
                    out.push(l.join("warp-terminal/cache"));
                }
            } else if let Some(c) = cache {
                out.push(c.join("warp-terminal"));
            }
        }
        AppCleanerId::Iterm2 => {
            if cfg!(target_os = "macos")
                && let Some(h) = home
            {
                out.push(h.join("Library/Caches/com.googlecode.iterm2"));
            }
        }
        AppCleanerId::Slack => {
            push_electron_app(
                &mut out,
                "Slack",
                &[
                    "com.tinyspeck.slackmacgap",
                    "com.tinyspeck.slackmacgap.ShipIt",
                ],
                Some("Slack"),
            );
        }
        AppCleanerId::Discord => {
            push_electron_app(
                &mut out,
                "discord",
                &["com.hnc.Discord", "com.hnc.Discord.ShipIt"],
                Some("discord"),
            );
        }
        AppCleanerId::Figma => {
            push_electron_app(
                &mut out,
                "Figma",
                &["com.figma.Desktop", "com.figma.Desktop.ShipIt"],
                Some("Figma"),
            );
        }
    }

    if id == AppCleanerId::CompilerCache {
        out.retain(|path| !compiler_cache_has_config(path));
    }
    dedup_safe_paths(out, forbidden_roots)
}

#[cfg(unix)]
fn running_process_lines() -> Vec<String> {
    let Ok(output) = std::process::Command::new("ps")
        .args(["-A", "-o", "comm="])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(not(unix))]
fn running_process_lines() -> Vec<String> {
    Vec::new()
}

fn is_cleaner_running(id: AppCleanerId, process_lines: &[String]) -> bool {
    let markers = id.process_markers();
    if markers.is_empty() || process_lines.is_empty() {
        return false;
    }

    process_lines.iter().any(|line| {
        let basename = Path::new(line)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(line.as_str());
        markers.iter().any(|marker| {
            if let Some(exe) = marker.strip_prefix("exe:") {
                basename == exe
            } else {
                line.contains(marker)
            }
        })
    })
}

fn build_detail(existing_paths: &[PathBuf]) -> String {
    if existing_paths.is_empty() {
        return String::new();
    }
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for path in existing_paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if !name.is_empty() && seen.insert(name.clone()) {
            names.push(name);
        }
    }
    if names.len() <= 4 {
        names.join(", ")
    } else {
        let head = names[..4].join(", ");
        format!("{head} (+{} more)", names.len() - 4)
    }
}

fn inspect_app(
    id: AppCleanerId,
    env: &AppEnvDirs,
    forbidden_roots: &[PathBuf],
    process_lines: &[String],
) -> AppCleanerInfo {
    let candidates = resolve_app_paths_with_roots(id, env, forbidden_roots);
    let mut existing_paths = Vec::new();
    let mut path_sizes = Vec::new();
    let mut size_bytes = 0u64;
    let mut file_count = 0u64;
    #[cfg(unix)]
    let mut seen_hardlinks: HashSet<(u64, u64)> = HashSet::new();

    for path in candidates {
        if !is_real_dir(&path) {
            continue;
        }
        existing_paths.push(path.clone());
        let mut dir_bytes = 0u64;
        let mut dir_files = 0u64;
        for entry in WalkDir::new(&path)
            .follow_links(false)
            .into_iter()
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            file_count = file_count.saturating_add(1);
            dir_files = dir_files.saturating_add(1);

            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() > 1 && !seen_hardlinks.insert((meta.dev(), meta.ino())) {
                    continue;
                }
            }

            let len = meta.len();
            size_bytes = size_bytes.saturating_add(len);
            dir_bytes = dir_bytes.saturating_add(len);
        }
        path_sizes.push(PathSizeInfo {
            path,
            size_bytes: dir_bytes,
            file_count: dir_files,
        });
    }

    path_sizes.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
    let detail = build_detail(&existing_paths);
    let exists = !existing_paths.is_empty();
    let spec = id.spec();

    AppCleanerInfo {
        id,
        slug: spec.id,
        name: spec.name,
        category: spec.category,
        impact: spec.impact,
        impact_note: spec.impact_note,
        preserved_note: spec.preserved_note,
        description: spec.description,
        detail,
        paths: existing_paths,
        path_sizes,
        exists,
        is_running: is_cleaner_running(id, process_lines),
        size_bytes,
        file_count,
    }
}

/// Scans all supported developer software caches in parallel using system directories.
pub fn scan_apps(categories: &[AppCategory], only: &[AppCleanerId]) -> AppScanResult {
    scan_apps_with_env(&AppEnvDirs::system(), categories, only)
}

/// Scans developer software caches using injected base directories.
pub fn scan_apps_with_env(
    env: &AppEnvDirs,
    categories: &[AppCategory],
    only: &[AppCleanerId],
) -> AppScanResult {
    let start = Instant::now();
    let forbidden_roots = env.forbidden_roots();
    let process_lines = if env.check_running {
        running_process_lines()
    } else {
        Vec::new()
    };

    let selected_ids: Vec<AppCleanerId> = if !only.is_empty() {
        let mut seen = HashSet::new();
        only.iter()
            .copied()
            .filter(|id| seen.insert(*id))
            .filter(|id| categories.is_empty() || categories.contains(&id.category()))
            .collect()
    } else {
        AppCleanerId::ALL
            .into_iter()
            .filter(|id| categories.is_empty() || categories.contains(&id.category()))
            .collect()
    };

    let mut items: Vec<AppCleanerInfo> = selected_ids
        .into_par_iter()
        .map(|id| inspect_app(id, env, &forbidden_roots, &process_lines))
        .collect();

    items.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.category.cmp(&b.category))
            .then_with(|| a.slug.cmp(b.slug))
    });

    let mut total_size_bytes = 0u64;
    let mut safe_size_bytes = 0u64;
    let mut redownload_size_bytes = 0u64;
    let mut review_size_bytes = 0u64;
    for item in &items {
        total_size_bytes = total_size_bytes.saturating_add(item.size_bytes);
        match item.impact {
            CleanImpact::Safe => safe_size_bytes = safe_size_bytes.saturating_add(item.size_bytes),
            CleanImpact::Redownload => {
                redownload_size_bytes = redownload_size_bytes.saturating_add(item.size_bytes);
            }
            CleanImpact::Review => {
                review_size_bytes = review_size_bytes.saturating_add(item.size_bytes);
            }
        }
    }

    AppScanResult {
        items,
        total_size_bytes,
        safe_size_bytes,
        redownload_size_bytes,
        review_size_bytes,
        elapsed_ms: start.elapsed().as_millis(),
    }
}

/// Cleans the specified developer software cache entries in parallel using system directories.
pub fn clean_apps(
    items: &[AppCleanerInfo],
    mode: CleanMode,
    cancel: &AtomicBool,
) -> AppCleanSummary {
    clean_apps_with_progress(items, mode, cancel, |_| {})
}

/// Cleans developer software cache entries in parallel, invoking `on_done` after each item finishes.
pub fn clean_apps_with_progress<F>(
    items: &[AppCleanerInfo],
    mode: CleanMode,
    cancel: &AtomicBool,
    on_done: F,
) -> AppCleanSummary
where
    F: Fn(&AppCleanItemResult) + Sync,
{
    clean_apps_with_env(&AppEnvDirs::system(), items, mode, cancel, on_done)
}

fn clean_apps_with_env<F>(
    env: &AppEnvDirs,
    items: &[AppCleanerInfo],
    mode: CleanMode,
    cancel: &AtomicBool,
    on_done: F,
) -> AppCleanSummary
where
    F: Fn(&AppCleanItemResult) + Sync,
{
    let start = Instant::now();
    let forbidden_roots = env.forbidden_roots();
    let existing: Vec<&AppCleanerInfo> = items.iter().filter(|i| i.exists).collect();

    let results: Vec<AppCleanItemResult> = existing
        .par_iter()
        .map(|info| {
            let result = clean_single_app(env, &forbidden_roots, info, mode, cancel);
            on_done(&result);
            result
        })
        .collect();

    let mut cleaned_count = 0usize;
    let mut failed_count = 0usize;
    let mut cancelled_count = 0usize;
    let mut freed_bytes = 0u64;

    for r in &results {
        if r.removed || !r.removed_paths.is_empty() {
            freed_bytes = freed_bytes.saturating_add(r.size_bytes);
        }
        if r.cancelled {
            cancelled_count += 1;
        } else if r.removed {
            cleaned_count += 1;
        } else {
            failed_count += 1;
        }
    }

    AppCleanSummary {
        results,
        cleaned_count,
        failed_count,
        cancelled_count,
        freed_bytes,
        mode,
        elapsed_ms: start.elapsed().as_millis(),
    }
}

fn remove_app_dir(id: AppCleanerId, path: &Path, mode: CleanMode) -> Result<(), String> {
    if id == AppCleanerId::PreCommit {
        return remove_directory_force_readonly(path, mode);
    }
    match remove_directory(path, mode) {
        Ok(()) => Ok(()),
        Err(_) if mode == CleanMode::Permanent => remove_directory_force_readonly(path, mode),
        Err(err) => Err(err),
    }
}

fn clean_single_app(
    env: &AppEnvDirs,
    forbidden_roots: &[PathBuf],
    info: &AppCleanerInfo,
    mode: CleanMode,
    cancel: &AtomicBool,
) -> AppCleanItemResult {
    if cancel.load(Ordering::Relaxed) {
        return AppCleanItemResult {
            id: info.id,
            slug: info.slug,
            name: info.name,
            category: info.category,
            impact: info.impact,
            paths: info.paths.clone(),
            removed_paths: Vec::new(),
            size_bytes: 0,
            removed: false,
            cancelled: true,
            error: None,
        };
    }

    // Re-resolve allowed paths immediately before deletion.
    // Only include real non-symlink directories so a symlinked candidate can
    // never authorize its target directory for removal.
    let allowed: HashSet<PathBuf> = resolve_app_paths_with_roots(info.id, env, forbidden_roots)
        .into_iter()
        .filter(|p| is_real_dir(p))
        .filter_map(|p| fs::canonicalize(&p).ok())
        .collect();

    let size_map: HashMap<&Path, u64> = info
        .path_sizes
        .iter()
        .map(|ps| (ps.path.as_path(), ps.size_bytes))
        .collect();

    let mut errors = Vec::new();
    let mut removed_paths = Vec::new();
    let mut freed_bytes = 0u64;

    for path in &info.paths {
        if cancel.load(Ordering::Relaxed) {
            return AppCleanItemResult {
                id: info.id,
                slug: info.slug,
                name: info.name,
                category: info.category,
                impact: info.impact,
                paths: info.paths.clone(),
                removed_paths,
                size_bytes: freed_bytes,
                removed: false,
                cancelled: true,
                error: None,
            };
        }

        if !is_real_dir(path) {
            continue;
        }
        if info.id == AppCleanerId::CompilerCache && compiler_cache_has_config(path) {
            errors.push(format!(
                "Refused to remove compiler cache containing ccache configuration '{}'",
                path.display()
            ));
            continue;
        }
        let canon = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        if !allowed.contains(&canon) || !is_safe_target_dir(path, forbidden_roots) {
            errors.push(format!(
                "Refused to remove unexpected path '{}'",
                path.display()
            ));
            continue;
        }

        match remove_app_dir(info.id, path, mode) {
            Ok(()) => {
                if let Some(&bytes) = size_map.get(path.as_path()) {
                    freed_bytes = freed_bytes.saturating_add(bytes);
                }
                removed_paths.push(path.clone());
            }
            Err(err) => errors.push(format!("{}: {err}", path.display())),
        }
    }

    if !errors.is_empty() {
        return AppCleanItemResult {
            id: info.id,
            slug: info.slug,
            name: info.name,
            category: info.category,
            impact: info.impact,
            paths: info.paths.clone(),
            removed_paths,
            size_bytes: freed_bytes,
            removed: false,
            cancelled: false,
            error: Some(errors.join("; ")),
        };
    }

    // Fall back to reported total if caller constructed AppCleanerInfo without path_sizes.
    let final_bytes = if size_map.is_empty() && !removed_paths.is_empty() {
        info.size_bytes
    } else {
        freed_bytes
    };

    AppCleanItemResult {
        id: info.id,
        slug: info.slug,
        name: info.name,
        category: info.category,
        impact: info.impact,
        paths: info.paths.clone(),
        removed_paths,
        size_bytes: final_bytes,
        removed: true,
        cancelled: false,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tempfile::TempDir;

    fn test_env(root: &Path) -> AppEnvDirs {
        AppEnvDirs {
            home: Some(root.join("home")),
            cache_dir: Some(root.join("cache")),
            config_dir: Some(root.join("config")),
            data_local_dir: Some(root.join("local")),
            check_running: false,
        }
    }

    #[test]
    fn electron_app_cleans_only_safe_subdirs_and_preserves_user_state() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(tmp.path());
        let app_root = electron_app_root(&env, "Cursor").unwrap();

        fs::create_dir_all(app_root.join("CachedData")).unwrap();
        fs::create_dir_all(app_root.join("logs")).unwrap();
        fs::create_dir_all(app_root.join("User/globalStorage")).unwrap();
        fs::write(app_root.join("CachedData/bundle.js"), vec![0u8; 300]).unwrap();
        fs::write(app_root.join("logs/main.log"), vec![0u8; 200]).unwrap();
        fs::write(app_root.join("User/settings.json"), b"{\"keep\":true}").unwrap();
        fs::write(app_root.join("User/globalStorage/state.vscdb"), b"db").unwrap();

        let scan = scan_apps_with_env(&env, &[], &[AppCleanerId::Cursor]);
        assert_eq!(scan.items.len(), 1);
        let item = &scan.items[0];
        assert!(item.exists);
        assert_eq!(item.impact, CleanImpact::Safe);
        assert_eq!(item.size_bytes, 500);
        assert_eq!(item.file_count, 2);
        assert_eq!(item.path_sizes.len(), 2);
        assert_eq!(item.path_sizes[0].size_bytes, 300);
        assert_eq!(item.path_sizes[1].size_bytes, 200);

        let callbacks = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let summary = clean_apps_with_env(&env, &scan.items, CleanMode::Permanent, &cancel, |_| {
            callbacks.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(callbacks.load(Ordering::Relaxed), 1);
        assert_eq!(summary.cleaned_count, 1);
        assert_eq!(summary.freed_bytes, 500);
        assert_eq!(summary.results[0].removed_paths.len(), 2);
        assert!(!app_root.join("CachedData").exists());
        assert!(!app_root.join("logs").exists());
        assert!(app_root.join("User/settings.json").exists());
        assert!(app_root.join("User/globalStorage/state.vscdb").exists());
    }

    #[test]
    fn jetbrains_and_android_studio_discover_dynamic_version_dirs() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(tmp.path());

        let (jb_parent, as_parent) = if cfg!(target_os = "macos") {
            let h = env.home.as_ref().unwrap();
            (
                h.join("Library/Caches/JetBrains"),
                h.join("Library/Caches/Google"),
            )
        } else if cfg!(windows) {
            let l = env.data_local_dir.as_ref().unwrap();
            (l.join("JetBrains"), l.join("Google"))
        } else {
            let c = env.cache_dir.as_ref().unwrap();
            (c.join("JetBrains"), c.join("Google"))
        };

        let rr_dir = if cfg!(windows) {
            jb_parent.join("RustRover2026.3/caches")
        } else {
            jb_parent.join("RustRover2026.3")
        };
        let as_dir = if cfg!(windows) {
            as_parent.join("AndroidStudio2025.2/caches")
        } else {
            as_parent.join("AndroidStudio2025.2")
        };
        let chrome_dir = as_parent.join("Chrome");

        fs::create_dir_all(&rr_dir).unwrap();
        fs::create_dir_all(&as_dir).unwrap();
        fs::create_dir_all(&chrome_dir).unwrap();
        fs::write(rr_dir.join("idx"), vec![0u8; 400]).unwrap();
        fs::write(as_dir.join("idx"), vec![0u8; 300]).unwrap();
        fs::write(chrome_dir.join("keep"), vec![0u8; 900]).unwrap();

        let avd = env.home.as_ref().unwrap().join(".android/avd/Pixel.avd");
        fs::create_dir_all(&avd).unwrap();
        fs::write(avd.join("system.img"), vec![0u8; 500]).unwrap();

        let scan = scan_apps_with_env(&env, &[AppCategory::Ide], &[]);
        let jb = scan
            .items
            .iter()
            .find(|i| i.id == AppCleanerId::Jetbrains)
            .unwrap();
        let studio = scan
            .items
            .iter()
            .find(|i| i.id == AppCleanerId::AndroidStudio)
            .unwrap();
        assert_eq!(jb.size_bytes, 400);
        assert_eq!(studio.size_bytes, 300);
    }

    #[test]
    fn refuses_symlinks_and_protects_unexpected_paths_on_clean() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(tmp.path());
        let external = tmp.path().join("external");
        fs::create_dir_all(&external).unwrap();
        fs::write(external.join("secret.txt"), b"do not delete").unwrap();

        #[cfg(unix)]
        {
            let h = env.home.as_ref().unwrap();
            let ollama_parent = h.join(".ollama");
            fs::create_dir_all(&ollama_parent).unwrap();
            std::os::unix::fs::symlink(&external, ollama_parent.join("cache")).unwrap();
        }

        let scan = scan_apps_with_env(&env, &[], &[AppCleanerId::OllamaCache]);
        assert!(!scan.items[0].exists);
        assert_eq!(scan.items[0].size_bytes, 0);

        let fake_info = AppCleanerInfo {
            id: AppCleanerId::OllamaCache,
            slug: "ollama-cache",
            name: "Ollama Cache",
            category: AppCategory::Ai,
            impact: CleanImpact::Safe,
            impact_note: "test impact",
            preserved_note: "test preserved",
            description: "test",
            detail: "external".to_string(),
            paths: vec![external.clone()],
            path_sizes: Vec::new(),
            exists: true,
            is_running: false,
            size_bytes: 13,
            file_count: 1,
        };
        let cancel = AtomicBool::new(false);
        let summary =
            clean_apps_with_env(&env, &[fake_info], CleanMode::Permanent, &cancel, |_| {});
        assert_eq!(summary.failed_count, 1);
        assert_eq!(summary.freed_bytes, 0);
        assert!(external.join("secret.txt").exists());
    }

    #[test]
    fn compiler_cache_revalidates_config_added_after_scan() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(tmp.path());
        let cache = tmp.path().join("ccache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("entry"), b"cache").unwrap();
        // Model a stale selection from before the user added a config file.
        let info = AppCleanerInfo {
            id: AppCleanerId::CompilerCache,
            slug: "compiler-cache",
            name: "ccache / sccache",
            category: AppCategory::Container,
            impact: CleanImpact::Safe,
            impact_note: "test",
            preserved_note: "test",
            description: "test",
            detail: "ccache".to_string(),
            paths: vec![cache.clone()],
            path_sizes: vec![PathSizeInfo {
                path: cache.clone(),
                size_bytes: 5,
                file_count: 1,
            }],
            exists: true,
            is_running: false,
            size_bytes: 5,
            file_count: 1,
        };
        fs::write(cache.join("ccache.conf"), b"max_size = 7G").unwrap();

        let cancel = AtomicBool::new(false);
        let summary = clean_apps_with_env(&env, &[info], CleanMode::Permanent, &cancel, |_| {});
        assert_eq!(summary.failed_count, 1);
        assert_eq!(summary.freed_bytes, 0);
        assert!(summary.results[0].removed_paths.is_empty());
        assert!(
            summary.results[0]
                .error
                .as_ref()
                .unwrap()
                .contains("ccache configuration")
        );
        assert_eq!(
            fs::read(cache.join("ccache.conf")).unwrap(),
            b"max_size = 7G"
        );
        assert!(cache.join("entry").exists());
    }

    #[test]
    fn partial_failure_reports_exact_removed_paths_and_freed_bytes() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(tmp.path());
        let h = env.home.as_ref().unwrap();
        let ok_dir = h.join(".ollama/cache");
        let bad_dir = tmp.path().join("not_allowed");
        fs::create_dir_all(&ok_dir).unwrap();
        fs::create_dir_all(&bad_dir).unwrap();
        fs::write(ok_dir.join("tmp"), vec![0u8; 321]).unwrap();
        fs::write(bad_dir.join("keep"), vec![0u8; 999]).unwrap();

        let info = AppCleanerInfo {
            id: AppCleanerId::OllamaCache,
            slug: "ollama-cache",
            name: "Ollama Cache",
            category: AppCategory::Ai,
            impact: CleanImpact::Safe,
            impact_note: "test",
            preserved_note: "test",
            description: "test",
            detail: "cache".to_string(),
            paths: vec![ok_dir.clone(), bad_dir.clone()],
            path_sizes: vec![
                PathSizeInfo {
                    path: ok_dir.clone(),
                    size_bytes: 321,
                    file_count: 1,
                },
                PathSizeInfo {
                    path: bad_dir.clone(),
                    size_bytes: 999,
                    file_count: 1,
                },
            ],
            exists: true,
            is_running: false,
            size_bytes: 1320,
            file_count: 2,
        };

        let cancel = AtomicBool::new(false);
        let summary = clean_apps_with_env(&env, &[info], CleanMode::Permanent, &cancel, |_| {});
        assert_eq!(summary.failed_count, 1);
        assert_eq!(summary.freed_bytes, 321);
        assert_eq!(summary.results[0].removed_paths, vec![ok_dir.clone()]);
        assert!(!ok_dir.exists());
        assert!(bad_dir.join("keep").exists());
    }

    #[cfg(unix)]
    #[test]
    fn pre_commit_removes_readonly_git_objects() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let env = test_env(tmp.path());
        let h = env.home.as_ref().unwrap();
        let pack_dir = h.join(".cache/pre-commit/repo/.git/objects/pack");
        fs::create_dir_all(&pack_dir).unwrap();
        let pack = pack_dir.join("pack-test.idx");
        fs::write(&pack, vec![0u8; 128]).unwrap();
        fs::set_permissions(&pack, fs::Permissions::from_mode(0o444)).unwrap();
        fs::set_permissions(&pack_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let scan = scan_apps_with_env(&env, &[], &[AppCleanerId::PreCommit]);
        assert_eq!(scan.items[0].size_bytes, 128);

        let cancel = AtomicBool::new(false);
        let summary = clean_apps_with_env(&env, &scan.items, CleanMode::Permanent, &cancel, |_| {});
        assert_eq!(summary.cleaned_count, 1);
        assert_eq!(summary.freed_bytes, 128);
        assert!(!h.join(".cache/pre-commit").exists());
    }

    #[test]
    fn safe_vs_redownload_review_and_cancellation() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(tmp.path());
        let h = env.home.as_ref().unwrap();
        fs::create_dir_all(h.join(".ollama/cache")).unwrap();
        fs::write(h.join(".ollama/cache/tmp"), vec![0u8; 100]).unwrap();
        fs::create_dir_all(h.join(".ollama/models")).unwrap();
        fs::write(h.join(".ollama/models/llama"), vec![0u8; 500]).unwrap();

        let ollama = scan_apps_with_env(&env, &[], &[AppCleanerId::OllamaCache]);
        assert_eq!(ollama.safe_size_bytes, 100);
        assert_eq!(ollama.redownload_size_bytes, 0);
        assert_eq!(ollama.review_size_bytes, 0);

        let cancelled = AtomicBool::new(true);
        let sum = clean_apps_with_env(
            &env,
            &ollama.items,
            CleanMode::Permanent,
            &cancelled,
            |_| {},
        );
        assert_eq!(sum.cancelled_count, 1);
        assert_eq!(sum.freed_bytes, 0);
        assert!(h.join(".ollama/cache/tmp").exists());
        assert!(h.join(".ollama/models/llama").exists());

        assert_eq!(AppCleanerId::XcodeArchives.impact(), CleanImpact::Review);
        assert_eq!(
            AppCleanerId::XcodeDeviceSupport.impact(),
            CleanImpact::Redownload
        );
        assert_eq!(
            AppCleanerId::CodexRuntimes.impact(),
            CleanImpact::Redownload
        );
        assert_eq!(AppCleanerId::Huggingface.impact(), CleanImpact::Redownload);
        assert_eq!(AppCleanerId::Playwright.impact(), CleanImpact::Redownload);
        assert_eq!(AppCleanerId::PreCommit.impact(), CleanImpact::Redownload);
        assert_eq!(AppCleanerId::XcodeCaches.impact(), CleanImpact::Safe);
        assert_eq!(AppCleanerId::Codex.impact(), CleanImpact::Safe);
        assert_eq!(AppCleanerId::DevCliCaches.impact(), CleanImpact::Safe);

        // Verify ambiguous paths were intentionally removed.
        let xcode_paths = resolve_app_paths(AppCleanerId::XcodeCaches, &env);
        assert!(xcode_paths.iter().all(|p| !p.ends_with("Xcode/Products")));
        let claude_paths = resolve_app_paths(AppCleanerId::Claude, &env);
        assert!(claude_paths.iter().all(|p| {
            let s = p.to_string_lossy();
            !s.contains(".claude/downloads")
                && !s.contains(".claude/paste-cache")
                && !s.contains(".claude/shell-snapshots")
        }));
    }

    #[test]
    fn process_marker_matching_avoids_false_positives() {
        let lines = vec![
            "/usr/libexec/codex-helper".to_string(),
            "/applications/visual studio code.app/contents/macos/electron".to_string(),
            "/usr/local/bin/ollama".to_string(),
            "/applications/xcode.app/contents/developer/usr/bin/git".to_string(),
            "/applications/xcode.app/contents/developer/library/xcode/agents/xcode service.app/contents/macos/xcode service".to_string(),
        ];
        assert!(is_cleaner_running(AppCleanerId::Vscode, &lines));
        assert!(is_cleaner_running(AppCleanerId::OllamaCache, &lines));
        assert!(!is_cleaner_running(AppCleanerId::Codex, &lines));
        assert!(!is_cleaner_running(AppCleanerId::Cursor, &lines));
        assert!(!is_cleaner_running(AppCleanerId::XcodeCaches, &lines));
        assert!(!is_cleaner_running(AppCleanerId::XcodeArchives, &lines));

        let xcode_running = vec!["/applications/xcode.app/contents/macos/xcode".to_string()];
        assert!(is_cleaner_running(
            AppCleanerId::XcodeCaches,
            &xcode_running
        ));
        assert!(is_cleaner_running(
            AppCleanerId::XcodeArchives,
            &xcode_running
        ));
    }

    #[test]
    fn forbidden_roots_reject_base_dirs_and_fs_root() {
        let tmp = TempDir::new().unwrap();
        let env = test_env(tmp.path());
        for d in [
            env.home.as_ref().unwrap(),
            env.cache_dir.as_ref().unwrap(),
            env.config_dir.as_ref().unwrap(),
            env.data_local_dir.as_ref().unwrap(),
        ] {
            fs::create_dir_all(d).unwrap();
        }
        let roots = env.forbidden_roots();
        assert!(!is_safe_target_dir(env.home.as_ref().unwrap(), &roots));
        assert!(!is_safe_target_dir(env.cache_dir.as_ref().unwrap(), &roots));
        assert!(!is_safe_target_dir(
            env.config_dir.as_ref().unwrap(),
            &roots
        ));
        assert!(!is_safe_target_dir(
            env.data_local_dir.as_ref().unwrap(),
            &roots
        ));
        assert!(is_safe_target_dir(
            &env.cache_dir.as_ref().unwrap().join("ms-playwright"),
            &roots
        ));
        #[cfg(unix)]
        assert!(!is_safe_target_dir(Path::new("/"), &roots));
    }
}
