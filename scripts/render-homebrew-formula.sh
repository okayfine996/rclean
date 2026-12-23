#!/usr/bin/env sh
set -eu

if [ "$#" -ne 2 ]; then
    printf 'Usage: %s <version_without_v> <sha256sums_file>\n' "$0" >&2
    exit 1
fi

VERSION="$1"
SUMS_FILE="$2"
TAG="v${VERSION}"
REPO="okayfine996/xclean"

if [ ! -f "$SUMS_FILE" ]; then
    printf 'Error: checksum file not found: %s\n' "$SUMS_FILE" >&2
    exit 1
fi

lookup_sha() {
    archive="$1"
    sha="$(awk -v name="$archive" '$2 == name { print $1; exit }' "$SUMS_FILE")"
    if [ -z "$sha" ]; then
        printf 'Error: missing checksum entry for %s in %s\n' "$archive" "$SUMS_FILE" >&2
        exit 1
    fi
    printf '%s' "$sha"
}

ARM_MAC_SHA="$(lookup_sha "xclean-${TAG}-aarch64-apple-darwin.tar.gz")"
INTEL_MAC_SHA="$(lookup_sha "xclean-${TAG}-x86_64-apple-darwin.tar.gz")"
LINUX_X64_SHA="$(lookup_sha "xclean-${TAG}-x86_64-unknown-linux-gnu.tar.gz")"

cat <<EOF
class Xclean < Formula
  desc "Fast, safe, interactive multi-language build artifact and developer cache cleaner"
  homepage "https://github.com/${REPO}"
  version "${VERSION}"
  license any_of: ["MIT", "Apache-2.0"]

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/${REPO}/releases/download/${TAG}/xclean-${TAG}-aarch64-apple-darwin.tar.gz"
      sha256 "${ARM_MAC_SHA}"
    else
      url "https://github.com/${REPO}/releases/download/${TAG}/xclean-${TAG}-x86_64-apple-darwin.tar.gz"
      sha256 "${INTEL_MAC_SHA}"
    end
  end

  on_linux do
    if Hardware::CPU.intel?
      url "https://github.com/${REPO}/releases/download/${TAG}/xclean-${TAG}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "${LINUX_X64_SHA}"
    end
  end

  def install
    bin.install "xclean"
    generate_completions_from_executable(bin/"xclean", "completions")
  end

  test do
    assert_match "xclean #{version}", shell_output("#{bin}/xclean --version")
    project = testpath/"demo"
    (project/"src").mkpath
    (project/"target/debug").mkpath
    (project/"Cargo.toml").write("[package]\\nname = \\"demo\\"\\nversion = \\"0.1.0\\"\\n")
    (project/"target/debug/bin").write("artifact")

    output = shell_output("#{bin}/xclean --no-config --dry-run --json #{testpath}")
    assert_match "\\"matched_count\\": 1", output
  end
end
EOF
