#!/usr/bin/env bash
# Installs xcodegen on a CI Mac that lacks it. Homebrew has no ready package for Intel Macs
# with macOS 26 and compiles it there (7 minutes, measured), so this takes the project's own
# release, pinned by its SHA-256, and falls back to Homebrew when that does not work.
#
#   scripts/install-xcodegen.sh
#
# In GitHub Actions the directory is added to the PATH of the steps that follow. On your own
# Mac `brew install xcodegen` is the normal way.
set -euo pipefail

version=2.49.1
sha256=85a9fc411a8d0c1679093b9cd56f6cc4d6b360758eb8a0819cc730e10730f63b

if command -v xcodegen >/dev/null 2>&1; then
  echo "xcodegen: $(xcodegen --version) is there"
  exit 0
fi

pinned() {
  local dir="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/xcodegen-$version"
  mkdir -p "$dir"
  curl -fsSL --retry 3 --max-time 120 -o "$dir/xcodegen.zip" \
    "https://github.com/yonaskolb/XcodeGen/releases/download/$version/xcodegen.zip" || return 1
  echo "$sha256  $dir/xcodegen.zip" | shasum -a 256 -c - || return 1
  unzip -qo "$dir/xcodegen.zip" -d "$dir" || return 1
  "$dir/xcodegen/bin/xcodegen" --version || return 1
  if [ -n "${GITHUB_PATH:-}" ]; then
    echo "$dir/xcodegen/bin" >> "$GITHUB_PATH"
  else
    echo "xcodegen: add $dir/xcodegen/bin to your PATH"
  fi
}

if ! pinned; then
  echo "xcodegen: the pinned release cannot be used here; Homebrew instead"
  brew install xcodegen
fi
