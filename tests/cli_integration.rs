use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use tempfile::TempDir;

fn bin_cmd() -> Command {
    Command::new(env!("CARGO_BIN_EXE_xclean"))
}

fn create_rust_project(root: &Path, rel: &str, name: &str, bytes: usize) -> PathBuf {
    let project = root.join(rel);
    let src = project.join("src");
    let target = project.join("target");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(target.join("debug")).unwrap();
    fs::write(
        project.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
    )
    .unwrap();
    fs::write(src.join("main.rs"), "fn main() {}\n").unwrap();
    fs::write(target.join("debug/artifact"), vec![b'x'; bytes]).unwrap();
    target
}

fn create_maven_project(root: &Path, rel: &str) -> PathBuf {
    let project = root.join(rel);
    let target = project.join("target");
    fs::create_dir_all(&target).unwrap();
    fs::write(project.join("pom.xml"), "<project/>").unwrap();
    fs::write(target.join("app.jar"), b"jar").unwrap();
    target
}

fn create_node_project(root: &Path, rel: &str, name: &str) -> (PathBuf, PathBuf) {
    let project = root.join(rel);
    let nm = project.join("node_modules");
    let next = project.join(".next");
    fs::create_dir_all(&nm).unwrap();
    fs::create_dir_all(&next).unwrap();
    fs::write(
        project.join("package.json"),
        format!("{{\"name\":\"{name}\"}}"),
    )
    .unwrap();
    fs::write(nm.join("dep.js"), vec![b'n'; 512]).unwrap();
    fs::write(next.join("cache.bin"), vec![b'x'; 256]).unwrap();
    (nm, next)
}

fn create_python_project(root: &Path, rel: &str) -> (PathBuf, PathBuf) {
    let project = root.join(rel);
    let venv = project.join(".venv");
    let pycache = project.join("__pycache__");
    fs::create_dir_all(&venv).unwrap();
    fs::create_dir_all(&pycache).unwrap();
    fs::write(
        project.join("pyproject.toml"),
        "[project]\nname = \"pyapp\"\n",
    )
    .unwrap();
    fs::write(venv.join("pyvenv.cfg"), "home = /usr/bin\n").unwrap();
    fs::write(venv.join("lib.bin"), vec![b'p'; 300]).unwrap();
    fs::write(pycache.join("app.pyc"), vec![b'c'; 100]).unwrap();
    (venv, pycache)
}

#[test]
fn dry_run_lists_targets_without_deleting() {
    let tmp = TempDir::new().unwrap();
    let r1 = create_rust_project(tmp.path(), "alpha", "alpha", 2048);
    let r2 = create_rust_project(tmp.path(), "sub/beta", "beta", 512);
    let maven = create_maven_project(tmp.path(), "java_app");
    let plain_target = tmp.path().join("plain_app/target");
    fs::create_dir_all(&plain_target).unwrap();
    fs::write(plain_target.join("data.bin"), b"keep").unwrap();
    let node_rust = create_rust_project(tmp.path(), "node_modules/pkg", "pkg", 1024);
    let hidden_rust = create_rust_project(tmp.path(), ".hidden_dir/secret", "secret", 1024);

    #[cfg(unix)]
    let symlink_target = {
        let proj = tmp.path().join("link_proj");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("Cargo.toml"), "[package]\nname = \"link_proj\"\n").unwrap();
        let link = proj.join("target");
        std::os::unix::fs::symlink(&r1, &link).unwrap();
        link
    };

    let output = bin_cmd()
        .args(["--no-config", "--dry-run"])
        .arg(tmp.path())
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).replace('\\', "/");
    assert!(stdout.contains("LANG"), "stdout: {stdout}");
    assert!(stdout.contains("USAGE"), "stdout: {stdout}");
    assert!(stdout.contains("alpha/target"), "stdout: {stdout}");
    assert!(stdout.contains("sub/beta/target"), "stdout: {stdout}");
    assert!(stdout.contains("java_app/target"), "stdout: {stdout}");
    assert!(!stdout.contains("plain_app/target"), "stdout: {stdout}");
    assert!(!stdout.contains("node_modules"), "stdout: {stdout}");
    assert!(!stdout.contains(".hidden_dir"), "stdout: {stdout}");
    assert!(stdout.contains("Dry run enabled"), "stdout: {stdout}");

    assert!(r1.exists());
    assert!(r2.exists());
    assert!(maven.exists());
    assert!(plain_target.exists());
    assert!(node_rust.exists());
    assert!(hidden_rust.exists());
    #[cfg(unix)]
    assert!(symlink_target.symlink_metadata().is_ok());
}

#[test]
fn one_click_yes_with_lang_rust_deletes_only_rust_targets() {
    let tmp = TempDir::new().unwrap();
    let r1 = create_rust_project(tmp.path(), "alpha", "alpha", 4096);
    let r2 = create_rust_project(tmp.path(), "nested/beta", "beta", 1024);
    let maven = create_maven_project(tmp.path(), "java_app");

    let real_external = tmp.path().join("external_dir");
    fs::create_dir_all(&real_external).unwrap();
    fs::write(real_external.join("important.txt"), b"keep me").unwrap();

    #[cfg(unix)]
    let symlink_target = {
        let proj = tmp.path().join("link_proj");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("Cargo.toml"), "[package]\nname = \"link_proj\"\n").unwrap();
        let link = proj.join("target");
        std::os::unix::fs::symlink(&real_external, &link).unwrap();
        link
    };

    let output = bin_cmd()
        .args(["--no-config", "--lang", "rust", "-y"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert!(!r1.exists());
    assert!(!r2.exists());
    assert!(tmp.path().join("alpha/Cargo.toml").exists());
    assert!(tmp.path().join("alpha/src/main.rs").exists());
    assert!(tmp.path().join("nested/beta/Cargo.toml").exists());
    assert!(maven.join("app.jar").exists());
    assert!(real_external.join("important.txt").exists());
    #[cfg(unix)]
    assert!(symlink_target.symlink_metadata().is_ok());
}

#[test]
fn multi_language_discovery_and_cleanup() {
    let tmp = TempDir::new().unwrap();
    let rust_t = create_rust_project(tmp.path(), "rs_app", "rs_app", 512);
    let (node_nm, node_next) = create_node_project(tmp.path(), "web_app", "web_app");
    // Python: root __pycache__ + nested src/pkg/__pycache__ + .venv.
    let (py_venv, py_cache) = create_python_project(tmp.path(), "py_app");
    let py_nested_cache = tmp.path().join("py_app/src/pkg/__pycache__");
    fs::create_dir_all(&py_nested_cache).unwrap();
    fs::write(py_nested_cache.join("mod.pyc"), vec![b'p'; 64]).unwrap();
    let maven_t = create_maven_project(tmp.path(), "jvm_app");

    // Android Gradle NDK (.cxx) + validated build/classes.
    let gradle_proj = tmp.path().join("gradle_app");
    fs::create_dir_all(gradle_proj.join("build/classes")).unwrap();
    fs::create_dir_all(gradle_proj.join(".cxx")).unwrap();
    fs::write(gradle_proj.join("build.gradle.kts"), "").unwrap();
    fs::write(gradle_proj.join("build/classes/App.class"), vec![b'j'; 128]).unwrap();
    fs::write(gradle_proj.join(".cxx/obj.o"), vec![b'n'; 64]).unwrap();

    // Swift SPM (`.swiftpm` MUST be preserved!)
    let swift_proj = tmp.path().join("swift_app");
    let swift_build = swift_proj.join(".build");
    let swift_pm = swift_proj.join(".swiftpm/xcode/xcshareddata");
    fs::create_dir_all(&swift_build).unwrap();
    fs::create_dir_all(&swift_pm).unwrap();
    fs::write(
        swift_proj.join("Package.swift"),
        "// swift-tools-version:5.9\n",
    )
    .unwrap();
    fs::write(swift_build.join("out"), vec![b's'; 128]).unwrap();
    fs::write(swift_pm.join("app.xcscheme"), "<Scheme/>").unwrap();

    // CMake C++ (custom out/ dir with CMakeCache.txt)
    let cpp_proj = tmp.path().join("cpp_app");
    let cpp_build = cpp_proj.join("out");
    fs::create_dir_all(&cpp_build).unwrap();
    fs::write(cpp_proj.join("CMakeLists.txt"), "project(cpp_app)\n").unwrap();
    fs::write(
        cpp_build.join("CMakeCache.txt"),
        "CMAKE_BUILD_TYPE:STRING=Debug\n",
    )
    .unwrap();
    fs::write(cpp_build.join("app.o"), vec![b'o'; 128]).unwrap();

    // Zig
    let zig_proj = tmp.path().join("zig_app");
    let zig_out = zig_proj.join("zig-out");
    let zig_cache = zig_proj.join(".zig-cache");
    fs::create_dir_all(&zig_out).unwrap();
    fs::create_dir_all(&zig_cache).unwrap();
    fs::write(zig_proj.join("build.zig"), "pub fn build() void {}\n").unwrap();
    fs::write(zig_out.join("bin"), vec![b'z'; 128]).unwrap();
    fs::write(zig_cache.join("obj"), vec![b'z'; 64]).unwrap();

    // Flutter/Dart
    let flutter_proj = tmp.path().join("flutter_app");
    let flutter_build = flutter_proj.join("build");
    let dart_tool = flutter_proj.join(".dart_tool");
    fs::create_dir_all(flutter_build.join("app")).unwrap();
    fs::create_dir_all(&dart_tool).unwrap();
    fs::write(flutter_proj.join("pubspec.yaml"), "name: flutter_app\n").unwrap();
    fs::write(flutter_build.join("app/app.apk"), vec![b'f'; 128]).unwrap();
    fs::write(dart_tool.join("package_config.json"), "{}").unwrap();

    // .NET
    let dotnet_proj = tmp.path().join("dotnet_app");
    let dotnet_obj = dotnet_proj.join("obj");
    let dotnet_bin_dbg = dotnet_proj.join("bin/Debug");
    fs::create_dir_all(&dotnet_obj).unwrap();
    fs::create_dir_all(&dotnet_bin_dbg).unwrap();
    fs::write(dotnet_proj.join("dotnet_app.csproj"), "<Project/>").unwrap();
    fs::write(dotnet_obj.join("project.assets.json"), "{}").unwrap();
    fs::write(dotnet_bin_dbg.join("app.dll"), vec![b'd'; 128]).unwrap();

    let dry = bin_cmd()
        .args(["--no-config", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let json: Value = serde_json::from_slice(&dry.stdout).unwrap();
    // 12 entries: rust, node(build), node(deps), python(build), python(deps), maven, gradle, swift, cpp, zig, flutter, dotnet
    assert_eq!(json["matched_count"], 12, "json: {json}");

    let clean = bin_cmd()
        .args(["--no-config", "-y"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(clean.status.success());

    assert!(!rust_t.exists());
    assert!(!node_nm.exists());
    assert!(!node_next.exists());
    assert!(!py_venv.exists());
    assert!(!py_cache.exists());
    assert!(!py_nested_cache.exists());
    assert!(!maven_t.exists());
    assert!(!gradle_proj.join("build").exists());
    assert!(!gradle_proj.join(".cxx").exists());
    assert!(!swift_build.exists());
    assert!(swift_pm.join("app.xcscheme").exists());
    assert!(!cpp_build.exists());
    assert!(!zig_out.exists());
    assert!(!zig_cache.exists());
    assert!(!flutter_build.exists());
    assert!(!dart_tool.exists());
    assert!(!dotnet_obj.exists());
    assert!(!dotnet_proj.join("bin").exists());

    // Source files & manifests remain intact.
    assert!(tmp.path().join("rs_app/Cargo.toml").exists());
    assert!(tmp.path().join("web_app/package.json").exists());
    assert!(tmp.path().join("py_app/pyproject.toml").exists());
    assert!(tmp.path().join("jvm_app/pom.xml").exists());
    assert!(tmp.path().join("swift_app/Package.swift").exists());
    assert!(tmp.path().join("cpp_app/CMakeLists.txt").exists());
    assert!(tmp.path().join("zig_app/build.zig").exists());
    assert!(tmp.path().join("flutter_app/pubspec.yaml").exists());
    assert!(tmp.path().join("dotnet_app/dotnet_app.csproj").exists());
}

#[test]
fn multi_language_safety_guards() {
    let tmp = TempDir::new().unwrap();

    // Fake venv without pyvenv.cfg or python binary.
    let py = tmp.path().join("fake_py");
    fs::create_dir_all(py.join("venv")).unwrap();
    fs::write(py.join("pyproject.toml"), "[project]\nname = \"fake_py\"\n").unwrap();
    fs::write(py.join("venv/notes.txt"), b"important").unwrap();

    // CMake build/ and out/ without CMakeCache.txt.
    let cpp = tmp.path().join("fake_cpp");
    fs::create_dir_all(cpp.join("build")).unwrap();
    fs::create_dir_all(cpp.join("out")).unwrap();
    fs::write(cpp.join("CMakeLists.txt"), "project(fake_cpp)\n").unwrap();
    fs::write(cpp.join("build/manual.txt"), b"important").unwrap();
    fs::write(cpp.join("out/manual.txt"), b"important").unwrap();

    // Swift `.swiftpm` must never be treated as cleanable.
    let swift = tmp.path().join("swift_cfg");
    fs::create_dir_all(swift.join(".swiftpm/xcode")).unwrap();
    fs::write(swift.join("Package.swift"), "// swift-tools-version:6.0\n").unwrap();
    fs::write(swift.join(".swiftpm/xcode/scheme.xml"), b"<Scheme/>").unwrap();

    // Gradle build/ without Gradle indicator subdirs.
    let gradle = tmp.path().join("fake_gradle");
    fs::create_dir_all(gradle.join("build")).unwrap();
    fs::write(gradle.join("build.gradle.kts"), "").unwrap();
    fs::write(gradle.join("build/notes.txt"), b"keep").unwrap();

    // Flutter build/ without Flutter output dirs or .dart_tool.
    let flutter = tmp.path().join("fake_flutter");
    fs::create_dir_all(flutter.join("build")).unwrap();
    fs::write(flutter.join("pubspec.yaml"), "name: fake_flutter\n").unwrap();
    fs::write(flutter.join("build/notes.txt"), b"keep").unwrap();

    // Random unmarked target/.
    let plain = tmp.path().join("plain_dir/target");
    fs::create_dir_all(&plain).unwrap();
    fs::write(plain.join("data.txt"), b"important").unwrap();

    // Symlinked node_modules.
    let ext = tmp.path().join("real_deps");
    fs::create_dir_all(&ext).unwrap();
    fs::write(ext.join("keep.js"), b"keep").unwrap();
    #[cfg(unix)]
    let node_link = {
        let proj = tmp.path().join("linked_node");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("package.json"), "{\"name\":\"linked\"}").unwrap();
        let link = proj.join("node_modules");
        std::os::unix::fs::symlink(&ext, &link).unwrap();
        link
    };

    let out = bin_cmd()
        .args(["--no-config", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["matched_count"], 0, "json: {json}");
    assert!(py.join("venv/notes.txt").exists());
    assert!(cpp.join("build/manual.txt").exists());
    assert!(cpp.join("out/manual.txt").exists());
    assert!(swift.join(".swiftpm/xcode/scheme.xml").exists());
    assert!(gradle.join("build/notes.txt").exists());
    assert!(flutter.join("build/notes.txt").exists());
    assert!(plain.join("data.txt").exists());
    assert!(ext.join("keep.js").exists());
    #[cfg(unix)]
    assert!(node_link.symlink_metadata().is_ok());
}

#[test]
fn lang_filter_and_polyglot_monorepo() {
    let tmp = TempDir::new().unwrap();
    let poly = tmp.path().join("poly");
    fs::create_dir_all(poly.join("src")).unwrap();
    fs::create_dir_all(poly.join("target/debug")).unwrap();
    fs::create_dir_all(poly.join("node_modules")).unwrap();
    fs::write(
        poly.join("Cargo.toml"),
        "[package]\nname = \"poly_rs\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(poly.join("package.json"), "{\"name\":\"poly_web\"}").unwrap();
    fs::write(poly.join("target/debug/bin"), vec![b'r'; 256]).unwrap();
    fs::write(poly.join("node_modules/pkg.js"), vec![b'n'; 256]).unwrap();
    let _py = create_python_project(tmp.path(), "py_only");

    let out = bin_cmd()
        .args(["--no-config", "--lang", "rust,node", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["matched_count"], 2, "json: {json}");
    let ecos: Vec<&str> = json["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["ecosystem"].as_str().unwrap())
        .collect();
    assert!(ecos.contains(&"rust"));
    assert!(ecos.contains(&"node"));
    assert!(!ecos.contains(&"python"));
}

#[test]
fn kind_filter_separates_build_and_deps() {
    let tmp = TempDir::new().unwrap();
    let (nm, next) = create_node_project(tmp.path(), "web_app", "web_app");
    let (venv, pycache) = create_python_project(tmp.path(), "py_app");

    // --kind build deletes .next and __pycache__ while preserving node_modules and .venv.
    let clean_build = bin_cmd()
        .args(["--no-config", "--kind", "build", "-y"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        clean_build.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&clean_build.stderr)
    );
    assert!(!next.exists());
    assert!(!pycache.exists());
    assert!(nm.exists());
    assert!(venv.exists());

    // --kind deps deletes node_modules and .venv.
    let clean_deps = bin_cmd()
        .args(["--no-config", "--kind", "deps", "-y"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        clean_deps.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&clean_deps.stderr)
    );
    assert!(!nm.exists());
    assert!(!venv.exists());
}

#[test]
fn interactive_cli_confirmation_accept_and_abort() {
    let tmp = TempDir::new().unwrap();
    let target = create_rust_project(tmp.path(), "app", "app", 512);

    // Piped stdin automatically chooses classic CLI confirmation mode.
    let mut child = bin_cmd()
        .arg("--no-config")
        .arg(tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Aborted"));
    assert!(target.exists());

    let mut child = bin_cmd()
        .arg("--no-config")
        .arg(tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"n\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Aborted"));
    assert!(target.exists());

    let mut child = bin_cmd()
        .arg("--no-config")
        .arg(tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"y\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(!target.exists());
}

#[test]
fn min_size_older_than_and_keep_recent_filters() {
    let tmp = TempDir::new().unwrap();
    let small_old = create_rust_project(tmp.path(), "small_old", "small_old", 100);
    let big_old = create_rust_project(tmp.path(), "big_old", "big_old", 200 * 1024);
    let big_recent = create_rust_project(tmp.path(), "big_recent", "big_recent", 200 * 1024);

    let now = SystemTime::now();
    File::options()
        .write(true)
        .open(small_old.join("debug/artifact"))
        .unwrap()
        .set_modified(now - Duration::from_secs(12 * 86_400))
        .unwrap();
    File::options()
        .write(true)
        .open(big_old.join("debug/artifact"))
        .unwrap()
        .set_modified(now - Duration::from_secs(12 * 86_400))
        .unwrap();

    // --min-size + --older-than + --keep-recent leaves only big_old.
    let out = bin_cmd()
        .args([
            "--no-config",
            "--min-size",
            "10KB",
            "--older-than",
            "5",
            "--keep-recent",
            "1",
            "-y",
        ])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(small_old.exists());
    assert!(!big_old.exists());
    assert!(big_recent.exists());
}

#[test]
fn profile_only_cleaning_preserves_other_profiles() {
    let tmp = TempDir::new().unwrap();
    let target = create_rust_project(tmp.path(), "prof_app", "prof_app", 1024);
    fs::create_dir_all(target.join("release")).unwrap();
    fs::write(target.join("release/bin"), vec![1u8; 2048]).unwrap();

    let out = bin_cmd()
        .args(["--no-config", "--profile", "debug", "-y"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!target.join("debug").exists());
    assert!(target.join("release/bin").exists());
}

#[test]
fn max_depth_exclude_and_include_hidden() {
    let tmp = TempDir::new().unwrap();
    let _shallow = create_rust_project(tmp.path(), "shallow", "shallow", 128);
    let _deep = create_rust_project(tmp.path(), "a/b/c/deep", "deep", 128);
    let _excluded = create_rust_project(tmp.path(), "vendor_app", "vendor_app", 128);
    let _hidden = create_rust_project(tmp.path(), ".cache/hidden_app", "hidden_app", 128);

    let out = bin_cmd()
        .args(["--no-config", "-d", "2", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["matched_count"], 2);

    let out = bin_cmd()
        .args(["--no-config", "-e", "vendor*", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    let names: Vec<&str> = json["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["project_name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"shallow"));
    assert!(names.contains(&"deep"));
    assert!(!names.contains(&"vendor_app"));
    assert!(!names.contains(&"hidden_app"));

    let out = bin_cmd()
        .args(["--no-config", "--include-hidden", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["matched_count"], 4);
}

#[test]
fn custom_target_dir_from_cargo_config() {
    let tmp = TempDir::new().unwrap();
    let proj = tmp.path().join("custom_app");
    fs::create_dir_all(proj.join(".cargo")).unwrap();
    fs::create_dir_all(proj.join("custom_out/debug")).unwrap();
    fs::write(
        proj.join("Cargo.toml"),
        "[package]\nname = \"custom_app\"\n",
    )
    .unwrap();
    fs::write(
        proj.join(".cargo/config.toml"),
        "[build]\ntarget-dir = \"custom_out\"\n",
    )
    .unwrap();
    fs::write(proj.join("custom_out/debug/bin"), vec![0u8; 512]).unwrap();

    let out = bin_cmd()
        .args(["--no-config", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["matched_count"], 1);
    assert_eq!(json["targets"][0]["is_custom_target_dir"], true);

    let clean = bin_cmd()
        .args(["--no-config", "-y"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(clean.status.success());
    assert!(!proj.join("custom_out").exists());
    assert!(proj.join("Cargo.toml").exists());
}

#[test]
fn locked_target_skipped_by_default_and_cleaned_with_include_locked() {
    let tmp = TempDir::new().unwrap();
    let target = create_rust_project(tmp.path(), "busy_app", "busy_app", 256);

    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(target.join(".cargo-lock"))
        .unwrap();
    lock.try_lock().unwrap();

    // Default run skips the locked target.
    let skipped = bin_cmd()
        .args(["--no-config", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(skipped.status.success());
    let json: Value = serde_json::from_slice(&skipped.stdout).unwrap();
    assert_eq!(json["matched_count"], 0);
    assert_eq!(json["locked_skipped_count"], 1);

    // --include-locked overrides the guard while the lock is held.
    let included = bin_cmd()
        .args(["--no-config", "--include-locked", "--dry-run", "--json"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(included.status.success());
    let json: Value = serde_json::from_slice(&included.stdout).unwrap();
    assert_eq!(json["matched_count"], 1);
    assert_eq!(json["targets"][0]["is_locked"], true);

    // Release lock before deleting (Windows cannot remove files held open by another process).
    lock.unlock().unwrap();
    drop(lock);

    let cleaned = bin_cmd()
        .args(["--no-config", "-y"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(cleaned.status.success());
    assert!(!target.exists());
}

#[test]
fn config_init_show_path_and_protected_paths() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("cfg/xclean.toml");
    let workspace = tmp.path().join("ws");
    let kept = create_rust_project(&workspace, "keep_me", "keep_me", 256);
    let cleaned = create_rust_project(&workspace, "clean_me", "clean_me", 256);

    let init = bin_cmd()
        .args(["--config"])
        .arg(&cfg_path)
        .args(["config", "init"])
        .output()
        .unwrap();
    assert!(
        init.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    assert!(cfg_path.exists());

    let path_out = bin_cmd()
        .args(["--config"])
        .arg(&cfg_path)
        .args(["config", "path"])
        .output()
        .unwrap();
    assert!(path_out.status.success());
    assert!(String::from_utf8_lossy(&path_out.stdout).contains("xclean.toml"));

    // Protect keep_me via config file (use TOML literal strings for Windows backslashes).
    fs::write(
        &cfg_path,
        format!(
            "default_paths = ['{}']\nprotected = ['{}']\n",
            workspace.display(),
            kept.parent().unwrap().display()
        ),
    )
    .unwrap();

    let show = bin_cmd()
        .args(["--config"])
        .arg(&cfg_path)
        .args(["config", "show"])
        .output()
        .unwrap();
    assert!(show.status.success());
    assert!(String::from_utf8_lossy(&show.stdout).contains("keep_me"));

    let run = bin_cmd()
        .args(["--config"])
        .arg(&cfg_path)
        .arg("-y")
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(kept.exists());
    assert!(!cleaned.exists());
}

#[test]
fn global_cache_subcommand_dry_run_and_clean() {
    let tmp = TempDir::new().unwrap();
    let cargo_home = tmp.path().join("cargo");
    fs::create_dir_all(cargo_home.join("registry/cache")).unwrap();
    fs::create_dir_all(cargo_home.join("registry/src")).unwrap();
    fs::write(cargo_home.join("registry/cache/foo.crate"), vec![0u8; 512]).unwrap();
    fs::write(cargo_home.join("registry/src/foo.rs"), vec![0u8; 1024]).unwrap();

    let dry = bin_cmd()
        .args(["cache", "--lang", "rust", "--cargo-home"])
        .arg(&cargo_home)
        .args(["--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let json: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(json["mode"], "dry_run");
    assert_eq!(json["total_size_bytes"], 1536);

    let clean = bin_cmd()
        .args(["cache", "--lang", "rust", "--cargo-home"])
        .arg(&cargo_home)
        .args(["--only", "cargo-registry-cache", "-y", "--json"])
        .output()
        .unwrap();
    assert!(
        clean.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&clean.stderr)
    );
    let json: Value = serde_json::from_slice(&clean.stdout).unwrap();
    assert_eq!(json["mode"], "cleaned");
    assert_eq!(json["freed_bytes"], 512);
    assert!(!cargo_home.join("registry/cache").exists());
    assert!(cargo_home.join("registry/src/foo.rs").exists());
}

#[test]
fn completions_subcommand_generates_zsh_and_bash() {
    let zsh = bin_cmd().args(["completions", "zsh"]).output().unwrap();
    assert!(zsh.status.success());
    assert!(String::from_utf8_lossy(&zsh.stdout).contains("xclean"));

    let bash = bin_cmd().args(["completions", "bash"]).output().unwrap();
    assert!(bash.status.success());
    assert!(String::from_utf8_lossy(&bash.stdout).contains("_xclean"));
}

#[test]
fn json_output_validation_and_error_cases() {
    let tmp = TempDir::new().unwrap();
    let target = create_rust_project(tmp.path(), "json_app", "json_app", 1024);

    // --json without -y or -n fails.
    assert!(
        !bin_cmd()
            .args(["--no-config", "--json"])
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );

    // --interactive without TTY fails cleanly.
    assert!(
        !bin_cmd()
            .args(["--no-config", "--interactive"])
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );

    // Missing path fails.
    assert!(
        !bin_cmd()
            .args(["--no-config", "-y"])
            .arg(tmp.path().join("missing"))
            .output()
            .unwrap()
            .status
            .success()
    );

    // --jobs 0 fails.
    assert!(
        !bin_cmd()
            .args(["--no-config", "--jobs", "0", "--dry-run"])
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );

    // --json -y succeeds and reports full schema.
    let out = bin_cmd()
        .args(["--no-config", "--json", "-y", "--jobs", "2"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["mode"], "cleaned");
    assert_eq!(json["delete_mode"], "permanent");
    assert_eq!(json["profile"], "all");
    assert_eq!(json["cleaned_count"], 1);
    assert_eq!(json["failed_count"], 0);
    assert_eq!(json["freed_bytes"], json["total_reclaimable_bytes"]);
    assert!(!target.exists());
}

#[test]
fn apps_subcommand_dry_run_filters_and_validation() {
    // --json without -y or -n must fail with exit code 2.
    let err = bin_cmd().args(["apps", "--json"]).output().unwrap();
    assert_eq!(err.status.code(), Some(2));

    // --dry-run --json succeeds and emits valid schema.
    let dry = bin_cmd()
        .args(["apps", "--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let json: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert!(matches!(json["mode"].as_str(), Some("dry_run" | "empty")));
    assert!(json["apps"].is_array());
    assert_eq!(json["cleaned_count"], 0);

    // --all lists all 36 cleaners even on clean CI machines.
    let all = bin_cmd()
        .args(["apps", "--all", "--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(all.status.success());
    let json: Value = serde_json::from_slice(&all.stdout).unwrap();
    assert_eq!(json["apps"].as_array().unwrap().len(), 36);
    assert!(json["apps"][0]["impact"].is_string());
    assert!(json["apps"][0]["impact_note"].is_string());
    assert!(json["apps"][0]["preserved_note"].is_string());
    assert!(json["redownload_size_bytes"].is_number());
    assert!(json["review_size_bytes"].is_number());

    // --category ide restricts strictly to IDE entries.
    let ide = bin_cmd()
        .args(["apps", "--all", "--category", "ide", "--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(ide.status.success());
    let json: Value = serde_json::from_slice(&ide.stdout).unwrap();
    let apps = json["apps"].as_array().unwrap();
    assert!(!apps.is_empty());
    assert!(apps.iter().all(|a| a["category"] == "ide"));

    // --only vscode returns exactly one entry.
    let only = bin_cmd()
        .args(["apps", "--only", "vscode", "--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(only.status.success());
    let json: Value = serde_json::from_slice(&only.stdout).unwrap();
    let apps = json["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["slug"], "vscode");

    // --dry-run -v with --include-redownload / --include-review succeeds cleanly.
    let verbose = bin_cmd()
        .args([
            "apps",
            "--all",
            "--dry-run",
            "-v",
            "--include-redownload",
            "--include-review",
            "--only",
            "xcode-archives",
        ])
        .output()
        .unwrap();
    assert!(
        verbose.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&verbose.stderr)
    );
    let stdout = String::from_utf8_lossy(&verbose.stdout);
    assert!(stdout.contains("xcode-archives"), "stdout: {stdout}");
    assert!(stdout.contains("review!"), "stdout: {stdout}");
}

#[test]
fn apps_compiler_cache_preserves_configuration() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let ccache = tmp.path().join("ccache");
    let sccache = tmp.path().join("sccache");
    for dir in [&home, &ccache, &sccache] {
        fs::create_dir_all(dir).unwrap();
    }
    let config = ccache.join("ccache.conf");
    let cache_entry = ccache.join("entry");
    fs::write(&config, b"max_size = 7G").unwrap();
    fs::write(&cache_entry, b"cached object").unwrap();
    fs::write(sccache.join("entry"), b"sccache").unwrap();

    let command = || {
        let mut cmd = bin_cmd();
        cmd.args(["apps", "--no-config", "--only", "compiler-cache", "--json"])
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("CCACHE_DIR", &ccache)
            .env("SCCACHE_DIR", &sccache)
            .env_remove("CCACHE_CONFIGPATH");
        cmd
    };

    let preview = command().arg("--dry-run").output().unwrap();
    assert!(preview.status.success());
    let json: Value = serde_json::from_slice(&preview.stdout).unwrap();
    let paths = json["apps"][0]["paths"].as_array().unwrap();
    assert_eq!(paths.len(), 1);
    assert_eq!(Path::new(paths[0].as_str().unwrap()), sccache);
    assert_eq!(json["safe_size_bytes"], 7);

    let clean = command().arg("--yes").output().unwrap();
    assert!(
        clean.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&clean.stderr)
    );
    assert_eq!(fs::read(&config).unwrap(), b"max_size = 7G");
    assert_eq!(fs::read(&cache_entry).unwrap(), b"cached object");
    assert!(!sccache.exists());

    // An explicitly configured, differently named file is protected too.
    let custom = ccache.join("settings.conf");
    fs::rename(&config, &custom).unwrap();
    let preview = command()
        .env("CCACHE_CONFIGPATH", &custom)
        .arg("--dry-run")
        .output()
        .unwrap();
    assert!(preview.status.success());
    let json: Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["safe_size_bytes"], 0);
    let clean = command()
        .env("CCACHE_CONFIGPATH", &custom)
        .arg("--yes")
        .output()
        .unwrap();
    assert!(clean.status.success());
    assert_eq!(fs::read(&custom).unwrap(), b"max_size = 7G");
    assert!(cache_entry.exists());

    // Without a configuration file, a dedicated ccache root is still eligible.
    fs::remove_file(&custom).unwrap();
    let preview = command().arg("--dry-run").output().unwrap();
    assert!(preview.status.success());
    let json: Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["safe_size_bytes"], 13);
    let clean = command().arg("--yes").output().unwrap();
    assert!(clean.status.success());
    assert!(!ccache.exists());
}
