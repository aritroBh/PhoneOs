#!/usr/bin/env bash
# Builds Jarvis and Jarvis's own runner for a real iPhone (arm64), without signing, and packs
# each as an .ipa. Used by CI (.github/workflows/ios-build.yml) and on a Mac.
#
#   scripts/device-build.sh [--skip-bootstrap] [--with-ui-tests] [--out DIR]
#
#   --skip-bootstrap    do not rebuild the Rust core / xcframework (reuse Frameworks/)
#   --with-ui-tests     also compile the UI tests (not packed): then every line that only a Mac
#                       can compile has been compiled
#   --out DIR           where the .ipa files and logs go (default: Shell/build/device)
#
# Result: DIR/Jarvis-unsigned.ipa and DIR/JarvisRunner-unsigned.ipa. An unsigned .ipa does not
# install as it is: a sideloading tool signs it with your own Apple ID (docs/INSTALL.md).
#
# Written for bash 3.2 (the macOS system bash).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
shell="$(dirname "$here")"
out="$shell/build/device"
derived="$shell/build/DerivedData-device"
skip_bootstrap=0
with_ui_tests=0

die() { echo "device-build: $*" >&2; exit 2; }
log() { echo "device-build: $*" >&2; }

while [ "$#" -gt 0 ]; do
  case "$1" in
    --skip-bootstrap) skip_bootstrap=1; shift ;;
    --with-ui-tests) with_ui_tests=1; shift ;;
    --out) [ "$#" -ge 2 ] || die "--out needs a directory"; out="$2"; shift 2 ;;
    -h|--help) sed -n '2,15p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
done

[ "$(uname -s)" = "Darwin" ] || die "macOS only (needs Xcode)"
command -v xcodebuild >/dev/null 2>&1 || die "xcodebuild not found. Install Xcode 26 or newer."
command -v xcodegen >/dev/null 2>&1 || die "xcodegen not found. Install it with: brew install xcodegen"

if [ "$skip_bootstrap" -eq 0 ]; then "$here/bootstrap.sh"; fi
[ -d "$shell/Frameworks/JarvisCoreFFI.xcframework" ] \
  || die "Shell/Frameworks/JarvisCoreFFI.xcframework is missing; run without --skip-bootstrap"
(cd "$shell" && xcodegen generate)
rm -rf "$out"
mkdir -p "$out"
out="$(cd "$out" && pwd)"

# build LOG_NAME ARGS...: xcodebuild for a generic iPhone, unsigned; the full log is kept and
# the errors are repeated at the end, where they are read first.
build() {
  local name="$1" rc=0; shift
  log "xcodebuild $*"
  xcodebuild -project "$shell/Jarvis.xcodeproj" -destination 'generic/platform=iOS' \
    -derivedDataPath "$derived" -skipPackagePluginValidation \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" \
    COMPILER_INDEX_STORE_ENABLE=NO "$@" > "$out/$name.log" 2>&1 || rc=$?
  if [ "$rc" -ne 0 ]; then
    grep -E "error:" "$out/$name.log" | sort -u | head -n 120 >&2 || true
    tail -n 40 "$out/$name.log" >&2
    die "xcodebuild failed ($name, exit $rc); full log: $out/$name.log"
  fi
}

# pack APP IPA: the layout every sideloading tool expects (Payload/<name>.app).
pack() {
  local app="$1" ipa="$2" stage
  [ -d "$app" ] || die "$app was not built"
  stage="$(mktemp -d)"
  mkdir -p "$stage/Payload"
  cp -R "$app" "$stage/Payload/"
  (cd "$stage" && /usr/bin/zip -qry "$ipa" Payload)
  rm -rf "$stage"
  log "$(basename "$ipa"): $(du -h "$ipa" | cut -f1 | tr -d ' ')"
}

build jarvis -scheme Jarvis -configuration Release build
pack "$derived/Build/Products/Release-iphoneos/Jarvis.app" "$out/Jarvis-unsigned.ipa"

# The runner is a UI-test bundle: Xcode wraps it in an app of its own ("-Runner.app").
build runner -scheme JarvisRunner -configuration Debug build-for-testing
pack "$derived/Build/Products/Debug-iphoneos/JarvisRunner-Runner.app" "$out/JarvisRunner-unsigned.ipa"

if [ "$with_ui_tests" -eq 1 ]; then
  build ui-tests -scheme Jarvis -configuration Debug build-for-testing
fi
log "done: $out"
