# Security Policy

## Supported Versions

| Version | Supported |
| ------- | --------- |
| 0.1.x   | Yes       |

## Safety Guarantees

Because **xclean** deletes files on disk, safety is a primary design requirement:

- **No symlink traversal or deletion**: traversal uses `follow_links(false)` and target checks use `fs::symlink_metadata`.
- **Strict Rust target validation**: standard targets must be named `target` and live directly beside a `Cargo.toml`; custom `build.target-dir` paths must not be a filesystem root or ancestor of the project.
- **Active build protection**: targets whose `.cargo-lock` file is locked by another process are skipped unless `--include-locked` is explicitly provided.
- **Pre-delete re-validation**: every directory is re-checked immediately before removal.
- **Trash support**: `--trash` moves artifacts to the OS Trash / Recycle Bin instead of permanently deleting them.
- **Checksummed releases**: release binaries include a `SHA256SUMS.txt` verified by `install.sh`.

## Reporting a Vulnerability

If you discover a security or data-loss vulnerability (for example, a path traversal bug, symlink bypass, or unintended deletion outside verified Rust build directories):

1. **Please do not open a public issue.**
2. Report it privately via email to **litesky@foxmail.com** or via GitHub Private Vulnerability Reporting on `okayfine996/xclean`.
3. Include steps to reproduce, OS/version, and `xclean --version`.

You should receive an initial response within 72 hours. Once a fix is prepared, we will coordinate a release and credit reporters who wish to be acknowledged.
