use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use tempfile::TempDir;

fn bin_cmd() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rclean"))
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

#[test]
fn dry_run_lists_targets_without_deleting() {
    let tmp = TempDir::new().unwrap();
    let r1 = create_rust_project(tmp.path(), "alpha", "alpha", 2048);
    let r2 = create_rust_project(tmp.path(), "sub/beta", "beta", 512);
    let maven = create_maven_project(tmp.path(), "java_app");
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
    assert!(stdout.contains("USAGE"), "stdout: {stdout}");
    assert!(stdout.contains("alpha/target"), "stdout: {stdout}");
    assert!(stdout.contains("sub/beta/target"), "stdout: {stdout}");
    assert!(!stdout.contains("java_app/target"), "stdout: {stdout}");
    assert!(!stdout.contains("node_modules"), "stdout: {stdout}");
    assert!(!stdout.contains(".hidden_dir"), "stdout: {stdout}");
    assert!(stdout.contains("Dry run enabled"), "stdout: {stdout}");

    assert!(r1.exists());
    assert!(r2.exists());
    assert!(maven.exists());
    assert!(node_rust.exists());
    assert!(hidden_rust.exists());
    #[cfg(unix)]
    assert!(symlink_target.symlink_metadata().is_ok());
}

#[test]
fn one_click_yes_deletes_only_rust_targets() {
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
        .args(["--no-config", "-y"])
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
    let cfg_path = tmp.path().join("cfg/rclean.toml");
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
    assert!(String::from_utf8_lossy(&path_out.stdout).contains("rclean.toml"));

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
fn cargo_cache_subcommand_dry_run_and_clean() {
    let tmp = TempDir::new().unwrap();
    let cargo_home = tmp.path().join("cargo");
    fs::create_dir_all(cargo_home.join("registry/cache")).unwrap();
    fs::create_dir_all(cargo_home.join("registry/src")).unwrap();
    fs::write(cargo_home.join("registry/cache/foo.crate"), vec![0u8; 512]).unwrap();
    fs::write(cargo_home.join("registry/src/foo.rs"), vec![0u8; 1024]).unwrap();

    let dry = bin_cmd()
        .args(["cache", "--cargo-home"])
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
        .args(["cache", "--cargo-home"])
        .arg(&cargo_home)
        .args(["--only", "registry-cache", "-y", "--json"])
        .output()
        .unwrap();
    assert!(clean.status.success());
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
    assert!(String::from_utf8_lossy(&zsh.stdout).contains("rclean"));

    let bash = bin_cmd().args(["completions", "bash"]).output().unwrap();
    assert!(bash.status.success());
    assert!(String::from_utf8_lossy(&bash.stdout).contains("_rclean"));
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
