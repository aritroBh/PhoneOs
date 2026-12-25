#!/usr/bin/env bash
# Does the code that only a Mac can compile still compile? Checks the app, its Live Activity, the
# UI tests and the runner, and what JarvisKit has for Apple's systems only, against the iOS
# simulator's SDK. Nothing is built, packed or linked, and the Rust core is not needed as a
# library, only its bindings: minutes instead of most of an hour.
#
#   scripts/typecheck-app.sh [NAME...]     NAME: kit app app-release activity tests runner; default all
#
# Needs a Mac with Xcode 26 or newer and the generated bindings: Generated/JarvisCoreFFI and
# Sources/JarvisCore/JarvisCore.swift (scripts/bootstrap.sh in host mode, on any machine).
#
# The compiler runs up to its last diagnostics (canonical SIL), so a variable that is used before
# it is set and a value that crosses actors are found as well. What stays for a real build
# (scripts/device-build.sh): faults of the optimiser, linking, resources, packaging.
# The settings are those of project.yml and Package.swift; a new one belongs here too. A source
# folder that only project.yml knows makes this check fail.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
shell="$(dirname "$here")"
cd "$shell"

die() { echo "typecheck-app: $*" >&2; exit 1; }

command -v xcrun >/dev/null 2>&1 || die "xcrun not found: this needs a Mac with Xcode"
ffi="Generated/JarvisCoreFFI"
[ -s "$ffi/module.modulemap" ] && [ -s Sources/JarvisCore/JarvisCore.swift ] \
  || die "the bindings are missing: run JARVIS_LINK=host scripts/bootstrap.sh first"

wanted=("$@")
[ "${#wanted[@]}" -gt 0 ] || wanted=(kit app app-release activity tests runner)

sdk="$(xcrun --sdk iphonesimulator --show-sdk-path)"
platform="$(xcrun --sdk iphonesimulator --show-sdk-platform-path)"
target="$(uname -m)-apple-ios26.0-simulator"
out="$(mktemp -d "${TMPDIR:-/tmp}/typecheck-app.XXXXXX")"
trap 'rm -rf "$out"' EXIT

swift=(xcrun --sdk iphonesimulator swiftc -sdk "$sdk" -target "$target"
  -module-cache-path "$out/cache" -I "$ffi" -I "$out")
# The package is Swift 6; the app's own targets are Swift 5 with every concurrency check on.
package=(-swift-version 6 -parse-as-library)
app=(-swift-version 5 -strict-concurrency=complete -parse-as-library)
header="$(sed -n 's/^ *SWIFT_OBJC_BRIDGING_HEADER: *//p' project.yml | sort -u)"
[ -f "$header" ] || die "project.yml should name one Objective-C header for the UI tests and the runner, it says: $header"
xctest=(-F "$platform/Developer/Library/Frameworks" -I "$platform/Developer/usr/lib"
  -import-objc-header "$header")

files() { find "$@" -name '*.swift' -print | sort; }

# module NAME FILES_FROM... -- FLAGS...: the module the others import, without its function bodies.
module() {
  local name="$1"; shift
  local from=()
  while [ "$1" != "--" ]; do from+=("$1"); shift; done; shift
  files ${from[@]+"${from[@]}"} > "$out/$name.files"
  "${swift[@]}" "${package[@]}" ${1+"$@"} -module-name "$name" -emit-module \
    -emit-module-path "$out/$name.swiftmodule" \
    -Xfrontend -experimental-skip-non-inlinable-function-bodies-without-types \
    "@$out/$name.files" > "$out/$name.log" 2>&1 || { report "$name"; die "the module $name does not compile"; }
}

# check NAME MODULE FILES_FROM... -- FLAGS...: every file of one target, bodies included.
check() {
  local name="$1" module="$2" started="$SECONDS" rc=0; shift 2
  local from=()
  while [ "$1" != "--" ]; do from+=("$1"); shift; done; shift
  files ${from[@]+"${from[@]}"} > "$out/$name.files"
  "${swift[@]}" ${1+"$@"} -module-name "$module" -enable-batch-mode -j 2 -emit-sil \
    "@$out/$name.files" > /dev/null 2> "$out/$name.log" || rc=$?
  echo "$rc $((SECONDS - started))" > "$out/$name.result"
}

# The errors, once each, with paths from the repository; as annotations too when GitHub reads.
report() {
  local name="$1"
  grep -E '^[^ ].*: error: |^error: |^<unknown>:0: error|Stack dump|While running pass' "$out/$name.log" \
    | sed -E "s|^$shell/||; s|^([A-Za-z]+/[^:]*\.swift:)|Shell/\1|" | sort -u | head -n 60 > "$out/$name.errors" || true
  cat "$out/$name.errors"
  if [ -n "${GITHUB_ACTIONS:-}" ]; then
    sed -nE 's|^([^:]+\.swift):([0-9]+):([0-9]+): error: (.*)$|::error file=\1,line=\2,col=\3::\4|p' "$out/$name.errors"
  fi
}

wants() { local w; for w in "${wanted[@]}"; do [ "$w" = "$1" ] && return 0; done; return 1; }

xcrun swiftc --version 2>/dev/null | head -n 1
module JarvisCore Sources/JarvisCore --
module JarvisKit Sources/JarvisKit -- -enable-upcoming-feature ExistentialAny
echo "modules made in $SECONDS s"

running=()
start() {
  local name="$1"
  printf '%s\n' "$@" >> "$out/named"
  if wants "$name"; then running+=("$name"); check "$@" & fi
}

start kit JarvisKit Sources/JarvisKit -- "${package[@]}" -enable-upcoming-feature ExistentialAny
start app Jarvis App/Jarvis App/JarvisShared App/RemoteNetwork App/RunnerNetwork -- "${app[@]}" -D DEBUG
start app-release Jarvis App/Jarvis App/JarvisShared App/RemoteNetwork App/RunnerNetwork -- "${app[@]}"
start activity JarvisActivity App/JarvisActivity App/JarvisShared Sources/JarvisKit/Design/Palette.swift \
  App/Jarvis/Design/Theme.swift App/Jarvis/Design/JarvisIcon.swift -- \
  "${app[@]}" -D DEBUG -D JARVIS_ACTIVITY_EXTENSION -application-extension
start tests JarvisUITests App/JarvisUITests App/RemoteNetwork App/RunnerXCUITest App/RunnerNetwork -- \
  "${app[@]}" -D DEBUG "${xctest[@]}"
start runner JarvisRunner App/JarvisRunner App/RunnerXCUITest App/RunnerNetwork -- \
  "${app[@]}" -D DEBUG "${xctest[@]}"
[ "${#running[@]}" -gt 0 ] || die "nothing to check: ${wanted[*]}"
wait

failed=0
while read -r path; do
  grep -qxF -- "$path" "$out/named" || { echo "FAILED  project.yml compiles $path, and nothing here checks it"; failed=1; }
done < <(sed -n 's/^ *- path: *//p' project.yml | sort -u)
for name in "${running[@]}"; do
  read -r rc seconds < "$out/$name.result" || { rc=1; seconds="?"; }
  count="$(wc -l < "$out/$name.files" | tr -d ' ')"
  if [ "$rc" = 0 ]; then
    echo "ok      $name: $count files in $seconds s"
  else
    failed=1
    echo "FAILED  $name: $count files in $seconds s"
    report "$name"
    # A compiler that fell over says so in its last lines, not in an error of its own.
    [ -s "$out/$name.errors" ] || tail -n 25 "$out/$name.log"
  fi
done
echo "all in $SECONDS s"
exit "$failed"
