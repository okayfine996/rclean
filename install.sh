#!/usr/bin/env sh
set -eu

REPO="okayfine996/rclean"
BIN_NAME="rclean"

choose_prefix() {
    if [ -n "${PREFIX:-}" ]; then
        printf '%s' "$PREFIX"
    elif [ -d "$HOME/.cargo/bin" ]; then
        printf '%s' "$HOME/.cargo/bin"
    else
        printf '%s' "$HOME/.local/bin"
    fi
}

print_completions_hint() {
    printf '\nOptional shell completions:\n'
    printf '  zsh:  %s completions zsh > "${ZDOTDIR:-$HOME}/.zfunc/_%s"\n' "$BIN_NAME" "$BIN_NAME"
    printf '  bash: %s completions bash > ~/.local/share/bash-completion/completions/%s\n' "$BIN_NAME" "$BIN_NAME"
    printf '  fish: %s completions fish > ~/.config/fish/completions/%s.fish\n' "$BIN_NAME" "$BIN_NAME"
}

check_path_hint() {
    install_dir="$1"
    case ":$PATH:" in
        *":$install_dir:"*) ;;
        *)
            printf '\nNote: %s is not in your PATH. Add it with:\n' "$install_dir"
            printf '  export PATH="%s:$PATH"\n' "$install_dir"
            ;;
    esac
}

install_from_source() {
    prefix="$(choose_prefix)"
    script_dir="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
    if [ ! -f "$script_dir/Cargo.toml" ]; then
        printf 'Error: Cargo.toml not found in %s\n' "$script_dir" >&2
        exit 1
    fi
    printf 'Building %s from source (release)...\n' "$BIN_NAME"
    cargo build --release --manifest-path "$script_dir/Cargo.toml"
    mkdir -p "$prefix"
    install -m 0755 "$script_dir/target/release/$BIN_NAME" "$prefix/$BIN_NAME"
    printf 'Installed %s to %s/%s\n' "$BIN_NAME" "$prefix" "$BIN_NAME"
    check_path_hint "$prefix"
    print_completions_hint
}

detect_target() {
    os="$(uname -s)"
    arch="$(uname -m)"

    case "$os" in
        Darwin)
            case "$arch" in
                arm64|aarch64) printf 'aarch64-apple-darwin' ;;
                x86_64|amd64) printf 'x86_64-apple-darwin' ;;
                *)
                    printf 'Error: unsupported macOS architecture: %s\n' "$arch" >&2
                    exit 1
                    ;;
            esac
            ;;
        Linux)
            case "$arch" in
                x86_64|amd64) printf 'x86_64-unknown-linux-gnu' ;;
                *)
                    printf 'Error: unsupported Linux architecture: %s (use --from-source or cargo install)\n' "$arch" >&2
                    exit 1
                    ;;
            esac
            ;;
        *)
            printf 'Error: unsupported OS: %s (download from GitHub Releases or use cargo install)\n' "$os" >&2
            exit 1
            ;;
    esac
}

compute_sha256() {
    file="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$file" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$file" | awk '{print $1}'
    else
        printf 'Error: neither sha256sum nor shasum found to verify download\n' >&2
        exit 1
    fi
}

fetch_latest_tag() {
    api_url="https://api.github.com/repos/$REPO/releases/latest"
    tag="$(curl -fsSL "$api_url" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
    if [ -z "$tag" ]; then
        printf 'Error: failed to determine latest release tag from %s\n' "$api_url" >&2
        exit 1
    fi
    printf '%s' "$tag"
}

install_prebuilt() {
    if ! command -v curl >/dev/null 2>&1; then
        printf 'Error: curl is required to download prebuilt binaries\n' >&2
        exit 1
    fi

    target="$(detect_target)"
    tag="${RCLEAN_VERSION:-$(fetch_latest_tag)}"
    archive="${BIN_NAME}-${tag}-${target}.tar.gz"
    base_url="https://github.com/$REPO/releases/download/$tag"
    prefix="$(choose_prefix)"

    tmpdir="$(mktemp -d)"
    trap 'rm -rf "$tmpdir"' EXIT INT TERM

    printf 'Downloading %s (%s)...\n' "$archive" "$tag"
    curl -fsSL "$base_url/$archive" -o "$tmpdir/$archive"
    curl -fsSL "$base_url/SHA256SUMS.txt" -o "$tmpdir/SHA256SUMS.txt"

    expected="$(grep "  $archive\$" "$tmpdir/SHA256SUMS.txt" | awk '{print $1}' | head -n 1)"
    if [ -z "$expected" ]; then
        printf 'Error: checksum entry for %s not found in SHA256SUMS.txt\n' "$archive" >&2
        exit 1
    fi

    actual="$(compute_sha256 "$tmpdir/$archive")"
    if [ "$expected" != "$actual" ]; then
        printf 'Error: checksum mismatch for %s\n  expected: %s\n  actual:   %s\n' "$archive" "$expected" "$actual" >&2
        exit 1
    fi

    tar -xzf "$tmpdir/$archive" -C "$tmpdir"
    mkdir -p "$prefix"
    install -m 0755 "$tmpdir/$BIN_NAME" "$prefix/$BIN_NAME"

    printf 'Installed %s %s to %s/%s\n' "$BIN_NAME" "$tag" "$prefix" "$BIN_NAME"
    check_path_hint "$prefix"
    print_completions_hint
}

case "${1:-}" in
    --from-source)
        install_from_source
        ;;
    "")
        install_prebuilt
        ;;
    -h|--help)
        printf 'Usage: install.sh [--from-source]\n'
        printf 'Environment variables:\n'
        printf '  PREFIX          Target directory (default: ~/.cargo/bin if present, else ~/.local/bin)\n'
        printf '  RCLEAN_VERSION  Specific release tag to install (e.g. v0.1.0)\n'
        ;;
    *)
        printf 'Error: unknown argument: %s (use --help)\n' "$1" >&2
        exit 1
        ;;
esac
