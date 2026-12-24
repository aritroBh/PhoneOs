#!/usr/bin/env bash
# Puts CMake into a folder, for a Mac that has none: Kitware's own release, pinned by its
# SHA-256. The engine that runs the model (llama.cpp, in the Rust core) is built with it.
#
#   scripts/install-cmake.sh DIR
#
# It is then DIR/cmake-<version>-macos-universal/CMake.app/Contents/bin/cmake. Called by
# install-on-iphone.sh; on a Mac with Homebrew `brew install cmake` does as well.
set -euo pipefail

version=4.4.0
sha256=09d6382059aa1b986b25fd1809459f5eb3da6a1ab342d44d6084265f38541397

[ "$#" -eq 1 ] || { echo "usage: install-cmake.sh DIR" >&2; exit 2; }
name="cmake-$version-macos-universal"
mkdir -p "$1"
archive="$1/$name.tar.gz"
trap 'rm -f "$archive"' EXIT
curl -fsSL --retry 3 --max-time 900 -o "$archive" "https://github.com/Kitware/CMake/releases/download/v$version/$name.tar.gz"
echo "$sha256  $archive" | shasum -a 256 -c -
tar -xzf "$archive" -C "$1"
"$1/$name/CMake.app/Contents/bin/cmake" --version
