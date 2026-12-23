use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use serde::Serialize;

/// Supported programming language ecosystems for artifact discovery and global caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ecosystem {
    Rust,
    Node,
    Python,
    Java,
    Swift,
    Cpp,
    Zig,
    Flutter,
    Dotnet,
    Go,
}

impl Ecosystem {
    /// All supported ecosystems in display order.
    pub const ALL: [Self; 10] = [
        Self::Rust,
        Self::Node,
        Self::Python,
        Self::Java,
        Self::Swift,
        Self::Cpp,
        Self::Zig,
        Self::Flutter,
        Self::Dotnet,
        Self::Go,
    ];

    /// Short lowercase identifier used in tables, badges, and JSON reports.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Node => "node",
            Self::Python => "python",
            Self::Java => "java",
            Self::Swift => "swift",
            Self::Cpp => "cpp",
            Self::Zig => "zig",
            Self::Flutter => "flutter",
            Self::Dotnet => "dotnet",
            Self::Go => "go",
        }
    }

    /// Parses an ecosystem name (with common aliases like `js`, `ts`, `py`, `c`, `c++`, `dart`, `cs`).
    pub fn parse_str(input: &str) -> Result<Self, String> {
        match input.trim().to_ascii_lowercase().as_str() {
            "rust" | "rs" | "cargo" => Ok(Self::Rust),
            "node" | "nodejs" | "js" | "ts" | "web" | "npm" => Ok(Self::Node),
            "python" | "py" | "pip" | "uv" => Ok(Self::Python),
            "java" | "kotlin" | "kt" | "gradle" | "maven" | "jvm" => Ok(Self::Java),
            "swift" | "xcode" | "ios" | "cocoapods" => Ok(Self::Swift),
            "cpp" | "c++" | "c" | "cmake" => Ok(Self::Cpp),
            "zig" => Ok(Self::Zig),
            "flutter" | "dart" => Ok(Self::Flutter),
            "dotnet" | ".net" | "csharp" | "cs" | "fsharp" => Ok(Self::Dotnet),
            "go" | "golang" => Ok(Self::Go),
            other => Err(format!(
                "unknown ecosystem '{other}' (expected rust, node, python, java, swift, cpp, zig, flutter, dotnet, or go)"
            )),
        }
    }
}

impl fmt::Display for Ecosystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.short_label())
    }
}

/// Verified build/dependency artifacts detected for one `(project_path, ecosystem)` pair.
#[derive(Debug, Clone)]
pub struct DetectedProject {
    pub ecosystem: Ecosystem,
    pub project_path: PathBuf,
    pub artifact_paths: Vec<PathBuf>,
    pub is_custom_target_dir: bool,
}

const NODE_ARTIFACTS: &[&str] = &[
    "node_modules",
    ".next",
    ".nuxt",
    ".turbo",
    ".svelte-kit",
    ".parcel-cache",
    ".astro",
    ".vite",
    ".angular",
];

const PYTHON_MARKERS: &[&str] = &[
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "requirements.txt",
    "Pipfile",
    "poetry.lock",
    "uv.lock",
];

const PYTHON_ARTIFACTS: &[&str] = &[
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
];

const GRADLE_MARKERS: &[&str] = &[
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];

/// Returns `true` if `path` exists and is a real directory (not a symlink).
pub fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_dir())
        .unwrap_or(false)
}

/// Returns `true` if `path` is a real Rust `Cargo.toml` custom `build.target-dir`.
pub fn read_custom_rust_target_dir(project_path: &Path) -> Option<PathBuf> {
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

/// Inspects `dir` for all matching ecosystems and their safe-to-clean artifact dirs.
///
/// A polyglot repository (for example a Tauri project with both `Cargo.toml` and
/// `package.json`) produces one [`DetectedProject`] per matching ecosystem.
pub fn detect_projects_in_dir(dir: &Path) -> Vec<DetectedProject> {
    let mut found = Vec::new();

    // Rust (standard `target/` and optional custom `.cargo/config(.toml)` `build.target-dir`).
    if dir.join("Cargo.toml").is_file() {
        let mut standard = Vec::new();
        let std_target = dir.join("target");
        let canon_std_target = if is_real_dir(&std_target) {
            let canon = fs::canonicalize(&std_target).unwrap_or_else(|_| std_target.clone());
            standard.push(std_target);
            Some(canon)
        } else {
            None
        };
        if !standard.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Rust,
                project_path: dir.to_path_buf(),
                artifact_paths: standard,
                is_custom_target_dir: false,
            });
        }

        if let Some(custom_target) = read_custom_rust_target_dir(dir)
            && is_valid_custom_target(&custom_target, dir)
        {
            let canon_custom =
                fs::canonicalize(&custom_target).unwrap_or_else(|_| custom_target.clone());
            if canon_std_target.as_ref() != Some(&canon_custom) {
                found.push(DetectedProject {
                    ecosystem: Ecosystem::Rust,
                    project_path: dir.to_path_buf(),
                    artifact_paths: vec![custom_target],
                    is_custom_target_dir: true,
                });
            }
        }
    }

    // Node / Frontend.
    if dir.join("package.json").is_file() {
        let artifacts = collect_real_subdirs(dir, NODE_ARTIFACTS);
        if !artifacts.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Node,
                project_path: dir.to_path_buf(),
                artifact_paths: artifacts,
                is_custom_target_dir: false,
            });
        }
    }

    // Python.
    if has_any_file(dir, PYTHON_MARKERS) {
        let mut artifacts = Vec::new();
        for name in PYTHON_ARTIFACTS {
            let path = dir.join(name);
            if !is_real_dir(&path) {
                continue;
            }
            if (*name == ".venv" || *name == "venv") && !looks_like_python_venv(&path) {
                continue;
            }
            artifacts.push(path);
        }
        if !artifacts.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Python,
                project_path: dir.to_path_buf(),
                artifact_paths: artifacts,
                is_custom_target_dir: false,
            });
        }
    }

    // Java / Kotlin (Maven & Gradle).
    {
        let mut artifacts = Vec::new();
        if dir.join("pom.xml").is_file() {
            let target = dir.join("target");
            if is_real_dir(&target) {
                artifacts.push(target);
            }
        }
        if has_any_file(dir, GRADLE_MARKERS) {
            for name in ["build", ".gradle"] {
                let path = dir.join(name);
                if is_real_dir(&path) && !artifacts.contains(&path) {
                    artifacts.push(path);
                }
            }
        }
        if !artifacts.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Java,
                project_path: dir.to_path_buf(),
                artifact_paths: artifacts,
                is_custom_target_dir: false,
            });
        }
    }

    // Swift / CocoaPods.
    {
        let mut artifacts = Vec::new();
        if dir.join("Package.swift").is_file() {
            for name in [".build", ".swiftpm"] {
                let path = dir.join(name);
                if is_real_dir(&path) {
                    artifacts.push(path);
                }
            }
        }
        if dir.join("Podfile").is_file() || has_xcode_project_entry(dir) {
            let pods = dir.join("Pods");
            if is_real_dir(&pods) && !artifacts.contains(&pods) {
                artifacts.push(pods);
            }
        }
        if !artifacts.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Swift,
                project_path: dir.to_path_buf(),
                artifact_paths: artifacts,
                is_custom_target_dir: false,
            });
        }
    }

    // C / C++ (CMake).
    if dir.join("CMakeLists.txt").is_file() {
        let mut artifacts = Vec::new();
        let build = dir.join("build");
        if is_real_dir(&build) && build.join("CMakeCache.txt").is_file() {
            artifacts.push(build);
        }
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if let Some(s) = name.to_str()
                    && s.starts_with("cmake-build-")
                {
                    let p = entry.path();
                    if is_real_dir(&p) {
                        artifacts.push(p);
                    }
                }
            }
        }
        artifacts.sort();
        if !artifacts.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Cpp,
                project_path: dir.to_path_buf(),
                artifact_paths: artifacts,
                is_custom_target_dir: false,
            });
        }
    }

    // Zig.
    if dir.join("build.zig").is_file() {
        let artifacts = collect_real_subdirs(dir, &["zig-out", ".zig-cache", "zig-cache"]);
        if !artifacts.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Zig,
                project_path: dir.to_path_buf(),
                artifact_paths: artifacts,
                is_custom_target_dir: false,
            });
        }
    }

    // Flutter / Dart.
    if dir.join("pubspec.yaml").is_file() {
        let artifacts = collect_real_subdirs(dir, &["build", ".dart_tool"]);
        if !artifacts.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Flutter,
                project_path: dir.to_path_buf(),
                artifact_paths: artifacts,
                is_custom_target_dir: false,
            });
        }
    }

    // .NET (C# / F# / VB).
    if has_dotnet_project_file(dir) {
        let mut artifacts = Vec::new();
        let obj = dir.join("obj");
        let obj_exists = is_real_dir(&obj);
        if obj_exists {
            artifacts.push(obj);
        }
        let bin = dir.join("bin");
        if is_real_dir(&bin)
            && (obj_exists || is_real_dir(&bin.join("Debug")) || is_real_dir(&bin.join("Release")))
        {
            artifacts.push(bin);
        }
        if !artifacts.is_empty() {
            found.push(DetectedProject {
                ecosystem: Ecosystem::Dotnet,
                project_path: dir.to_path_buf(),
                artifact_paths: artifacts,
                is_custom_target_dir: false,
            });
        }
    }

    found
}

/// Re-validates a single artifact directory immediately before deletion.
pub fn is_valid_artifact_path(
    ecosystem: Ecosystem,
    project_path: &Path,
    artifact_path: &Path,
    is_custom: bool,
) -> bool {
    if !is_real_dir(artifact_path) {
        return false;
    }

    if ecosystem == Ecosystem::Rust && is_custom {
        return project_path.join("Cargo.toml").is_file()
            && is_valid_custom_target(artifact_path, project_path);
    }

    let Some(name) = artifact_path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };

    if !is_direct_child(artifact_path, project_path) {
        return false;
    }

    match ecosystem {
        Ecosystem::Rust => name == "target" && project_path.join("Cargo.toml").is_file(),
        Ecosystem::Node => {
            NODE_ARTIFACTS.contains(&name) && project_path.join("package.json").is_file()
        }
        Ecosystem::Python => {
            if !has_any_file(project_path, PYTHON_MARKERS) || !PYTHON_ARTIFACTS.contains(&name) {
                return false;
            }
            if name == ".venv" || name == "venv" {
                looks_like_python_venv(artifact_path)
            } else {
                true
            }
        }
        Ecosystem::Java => {
            (name == "target" && project_path.join("pom.xml").is_file())
                || ((name == "build" || name == ".gradle")
                    && has_any_file(project_path, GRADLE_MARKERS))
        }
        Ecosystem::Swift => {
            ((name == ".build" || name == ".swiftpm")
                && project_path.join("Package.swift").is_file())
                || (name == "Pods"
                    && (project_path.join("Podfile").is_file()
                        || has_xcode_project_entry(project_path)))
        }
        Ecosystem::Cpp => {
            project_path.join("CMakeLists.txt").is_file()
                && ((name == "build" && artifact_path.join("CMakeCache.txt").is_file())
                    || name.starts_with("cmake-build-"))
        }
        Ecosystem::Zig => {
            project_path.join("build.zig").is_file()
                && matches!(name, "zig-out" | ".zig-cache" | "zig-cache")
        }
        Ecosystem::Flutter => {
            project_path.join("pubspec.yaml").is_file() && matches!(name, "build" | ".dart_tool")
        }
        Ecosystem::Dotnet => {
            has_dotnet_project_file(project_path)
                && (name == "obj"
                    || (name == "bin"
                        && (is_real_dir(&project_path.join("obj"))
                            || is_real_dir(&artifact_path.join("Debug"))
                            || is_real_dir(&artifact_path.join("Release")))))
        }
        Ecosystem::Go => false,
    }
}

/// Best-effort project name and workspace flag extraction for any ecosystem.
pub fn read_project_metadata(ecosystem: Ecosystem, project_path: &Path) -> (String, bool) {
    let fallback_name = project_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| project_path.display().to_string());

    match ecosystem {
        Ecosystem::Rust => {
            let mut name = None;
            let mut is_workspace = false;
            if let Ok(content) = fs::read_to_string(project_path.join("Cargo.toml")) {
                let (parsed, ws) = parse_cargo_toml_meta(&content);
                name = parsed;
                is_workspace = ws;
            }
            (name.unwrap_or(fallback_name), is_workspace)
        }
        Ecosystem::Node => {
            let name = fs::read_to_string(project_path.join("package.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v| {
                    v.get("name")
                        .and_then(|n| n.as_str())
                        .map(str::trim)
                        .filter(|n| !n.is_empty())
                        .map(ToOwned::to_owned)
                });
            let is_workspace = fs::read_to_string(project_path.join("package.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .is_some_and(|v| v.get("workspaces").is_some())
                || project_path.join("pnpm-workspace.yaml").is_file();
            (name.unwrap_or(fallback_name), is_workspace)
        }
        Ecosystem::Python => {
            let name = fs::read_to_string(project_path.join("pyproject.toml"))
                .ok()
                .and_then(|s| toml::from_str::<toml::Value>(&s).ok())
                .and_then(|v| {
                    v.get("project")
                        .and_then(|p| p.get("name"))
                        .and_then(|n| n.as_str())
                        .or_else(|| {
                            v.get("tool")
                                .and_then(|t| t.get("poetry"))
                                .and_then(|p| p.get("name"))
                                .and_then(|n| n.as_str())
                        })
                        .map(str::trim)
                        .filter(|n| !n.is_empty())
                        .map(ToOwned::to_owned)
                });
            (name.unwrap_or(fallback_name), false)
        }
        Ecosystem::Flutter => {
            let name = fs::read_to_string(project_path.join("pubspec.yaml"))
                .ok()
                .and_then(|content| parse_yaml_name(&content));
            (name.unwrap_or(fallback_name), false)
        }
        _ => (fallback_name, false),
    }
}

/// Builds a compact comma-separated list of artifact directory names.
pub fn format_artifact_summary(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .filter_map(|p| p.file_name().and_then(OsStr::to_str))
        .collect::<Vec<_>>()
        .join(", ")
}

fn is_valid_custom_target(target_path: &Path, project_path: &Path) -> bool {
    if !is_real_dir(target_path) {
        return false;
    }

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

fn is_direct_child(artifact_path: &Path, project_path: &Path) -> bool {
    let parent = artifact_path.parent().unwrap_or_else(|| Path::new(""));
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

    match (
        fs::canonicalize(normalized_parent),
        fs::canonicalize(normalized_project),
    ) {
        (Ok(cp), Ok(cproj)) => cp == cproj,
        _ => false,
    }
}

fn collect_real_subdirs(dir: &Path, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| dir.join(name))
        .filter(|path| is_real_dir(path))
        .collect()
}

fn has_any_file(dir: &Path, names: &[&str]) -> bool {
    names.iter().any(|name| dir.join(name).is_file())
}

fn looks_like_python_venv(venv_dir: &Path) -> bool {
    venv_dir.join("pyvenv.cfg").is_file()
        || venv_dir.join("bin/python").exists()
        || venv_dir.join("Scripts/python.exe").is_file()
}

fn has_xcode_project_entry(dir: &Path) -> bool {
    fs::read_dir(dir).ok().is_some_and(|entries| {
        entries.flatten().any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|s| s.ends_with(".xcodeproj") || s.ends_with(".xcworkspace"))
        })
    })
}

fn has_dotnet_project_file(dir: &Path) -> bool {
    fs::read_dir(dir).ok().is_some_and(|entries| {
        entries.flatten().any(|entry| {
            entry.path().is_file()
                && entry.file_name().to_str().is_some_and(|s| {
                    s.ends_with(".csproj") || s.ends_with(".fsproj") || s.ends_with(".vbproj")
                })
        })
    })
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

fn parse_yaml_name(content: &str) -> Option<String> {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("name:") {
            let val = rest.trim().trim_matches('"').trim_matches('\'').trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_ecosystem_aliases() {
        assert_eq!(Ecosystem::parse_str("rs").unwrap(), Ecosystem::Rust);
        assert_eq!(Ecosystem::parse_str("js").unwrap(), Ecosystem::Node);
        assert_eq!(Ecosystem::parse_str("py").unwrap(), Ecosystem::Python);
        assert_eq!(Ecosystem::parse_str("gradle").unwrap(), Ecosystem::Java);
        assert_eq!(Ecosystem::parse_str("xcode").unwrap(), Ecosystem::Swift);
        assert_eq!(Ecosystem::parse_str("cmake").unwrap(), Ecosystem::Cpp);
        assert_eq!(Ecosystem::parse_str("dart").unwrap(), Ecosystem::Flutter);
        assert_eq!(Ecosystem::parse_str("csharp").unwrap(), Ecosystem::Dotnet);
        assert_eq!(Ecosystem::parse_str("golang").unwrap(), Ecosystem::Go);
        assert!(Ecosystem::parse_str("unknown").is_err());
    }

    #[test]
    fn detects_all_supported_ecosystems_safely() {
        let tmp = TempDir::new().unwrap();

        // Polyglot Rust + Node project.
        let poly = tmp.path().join("tauri_app");
        fs::create_dir_all(poly.join("target")).unwrap();
        fs::create_dir_all(poly.join("node_modules")).unwrap();
        fs::create_dir_all(poly.join(".next")).unwrap();
        fs::write(poly.join("Cargo.toml"), "[package]\nname = \"tauri_app\"\n").unwrap();
        fs::write(poly.join("package.json"), r#"{"name":"tauri-web"}"#).unwrap();

        let poly_found = detect_projects_in_dir(&poly);
        assert_eq!(poly_found.len(), 2);
        assert!(poly_found.iter().any(|p| p.ecosystem == Ecosystem::Rust));
        let node = poly_found
            .iter()
            .find(|p| p.ecosystem == Ecosystem::Node)
            .unwrap();
        assert_eq!(node.artifact_paths.len(), 2);

        // Python: real venv accepted, fake venv rejected.
        let py = tmp.path().join("py_app");
        fs::create_dir_all(py.join(".venv")).unwrap();
        fs::create_dir_all(py.join("venv")).unwrap();
        fs::write(py.join(".venv/pyvenv.cfg"), "home = /usr/bin\n").unwrap();
        fs::write(py.join("pyproject.toml"), "[project]\nname = \"py-demo\"\n").unwrap();
        let py_found = detect_projects_in_dir(&py);
        assert_eq!(py_found.len(), 1);
        assert_eq!(py_found[0].artifact_paths.len(), 1);
        assert!(py_found[0].artifact_paths[0].ends_with(".venv"));

        // CMake: build/ without CMakeCache.txt must be ignored.
        let cpp = tmp.path().join("cpp_app");
        fs::create_dir_all(cpp.join("build")).unwrap();
        fs::write(cpp.join("CMakeLists.txt"), "project(demo)").unwrap();
        assert!(detect_projects_in_dir(&cpp).is_empty());
        fs::write(
            cpp.join("build/CMakeCache.txt"),
            "CMAKE_HOME_DIRECTORY:INTERNAL=.",
        )
        .unwrap();
        assert_eq!(detect_projects_in_dir(&cpp).len(), 1);

        // Java Maven & Gradle.
        let java = tmp.path().join("java_app");
        fs::create_dir_all(java.join("target")).unwrap();
        fs::create_dir_all(java.join("build")).unwrap();
        fs::write(java.join("pom.xml"), "<project/>").unwrap();
        fs::write(java.join("build.gradle.kts"), "").unwrap();
        let java_found = detect_projects_in_dir(&java);
        assert_eq!(java_found.len(), 1);
        assert_eq!(java_found[0].artifact_paths.len(), 2);

        // Swift SPM.
        let swift = tmp.path().join("swift_app");
        fs::create_dir_all(swift.join(".build")).unwrap();
        fs::write(swift.join("Package.swift"), "// swift-tools-version:6.0").unwrap();
        assert_eq!(detect_projects_in_dir(&swift).len(), 1);

        // Zig.
        let zig = tmp.path().join("zig_app");
        fs::create_dir_all(zig.join("zig-out")).unwrap();
        fs::write(zig.join("build.zig"), "").unwrap();
        assert_eq!(detect_projects_in_dir(&zig).len(), 1);

        // Flutter.
        let flutter = tmp.path().join("flutter_app");
        fs::create_dir_all(flutter.join(".dart_tool")).unwrap();
        fs::write(flutter.join("pubspec.yaml"), "name: my_flutter\n").unwrap();
        assert_eq!(detect_projects_in_dir(&flutter).len(), 1);
        assert_eq!(
            read_project_metadata(Ecosystem::Flutter, &flutter).0,
            "my_flutter"
        );

        // .NET.
        let dotnet = tmp.path().join("dotnet_app");
        fs::create_dir_all(dotnet.join("obj")).unwrap();
        fs::create_dir_all(dotnet.join("bin/Debug")).unwrap();
        fs::write(dotnet.join("App.csproj"), "<Project/>").unwrap();
        let dn_found = detect_projects_in_dir(&dotnet);
        assert_eq!(dn_found.len(), 1);
        assert_eq!(dn_found[0].artifact_paths.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_artifacts() {
        let tmp = TempDir::new().unwrap();
        let real = tmp.path().join("real_deps");
        fs::create_dir_all(&real).unwrap();

        let proj = tmp.path().join("web_app");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("package.json"), r#"{"name":"web_app"}"#).unwrap();
        std::os::unix::fs::symlink(&real, proj.join("node_modules")).unwrap();

        assert!(detect_projects_in_dir(&proj).is_empty());
        assert!(!is_valid_artifact_path(
            Ecosystem::Node,
            &proj,
            &proj.join("node_modules"),
            false
        ));
    }

    #[test]
    fn deduplicates_rust_custom_target_matching_standard_target() {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("tabula_like");
        fs::create_dir_all(proj.join(".cargo")).unwrap();
        fs::create_dir_all(proj.join("target/debug")).unwrap();
        fs::write(proj.join("Cargo.toml"), "[package]\nname = \"tabula\"\n").unwrap();
        fs::write(
            proj.join(".cargo/config.toml"),
            "[build]\ntarget-dir = \"target\"\n",
        )
        .unwrap();

        let found = detect_projects_in_dir(&proj);
        assert_eq!(found.len(), 1);
        assert!(!found[0].is_custom_target_dir);
    }

    #[test]
    fn extracts_project_metadata_for_rust_node_and_python() {
        let tmp = TempDir::new().unwrap();

        let rust_p = tmp.path().join("r");
        fs::create_dir_all(&rust_p).unwrap();
        fs::write(
            rust_p.join("Cargo.toml"),
            "[workspace]\nmembers=[\"a\"]\n[package]\nname = \"demo_rs\"\n",
        )
        .unwrap();
        assert_eq!(
            read_project_metadata(Ecosystem::Rust, &rust_p),
            ("demo_rs".to_string(), true)
        );

        let node_p = tmp.path().join("n");
        fs::create_dir_all(&node_p).unwrap();
        fs::write(
            node_p.join("package.json"),
            r#"{"name":"@org/web","workspaces":["apps/*"]}"#,
        )
        .unwrap();
        assert_eq!(
            read_project_metadata(Ecosystem::Node, &node_p),
            ("@org/web".to_string(), true)
        );

        let py_p = tmp.path().join("p");
        fs::create_dir_all(&py_p).unwrap();
        fs::write(
            py_p.join("pyproject.toml"),
            "[project]\nname = \"py_svc\"\n",
        )
        .unwrap();
        assert_eq!(
            read_project_metadata(Ecosystem::Python, &py_p),
            ("py_svc".to_string(), false)
        );
    }
}
