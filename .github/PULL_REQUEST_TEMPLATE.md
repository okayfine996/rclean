## Summary

Describe what this PR changes and why.

## Related Issue

Closes #

## Verification

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`
- [ ] `cargo test --all-targets`
- [ ] `sh -n install.sh` (if `install.sh` changed)

## Safety Checklist

- [ ] No symlink traversal or deletion introduced
- [ ] No `unsafe` code introduced
- [ ] Cross-platform path handling preserved (macOS, Linux, Windows)
