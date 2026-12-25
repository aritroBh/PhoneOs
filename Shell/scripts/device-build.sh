#!/usr/bin/env bash
# Builds Jarvis and Jarvis's own runner for a real iPhone (arm64), without signing, and packs
# each as an .ipa. Used by CI (ios-build.yml, ios27.yml) and on a Mac.
#
#   scripts/device-build.sh [--skip-bootstrap] [--with-ui-tests] [--out DIR]
#
#   --skip-bootstrap    do not rebuild the Rust core / xcframework (reuse Frameworks/); without
#                       it the core is built for the iPhone only (bootstrap.sh, JARVIS_DEVICE_ONLY)
#   --with-ui-tests     also compile the UI tests (not packed): then every line that only a Mac
#                       can compile has been compiled
#   --out DIR           where the .ipa files and logs go (default: Shell/build/device);
#                       other files in DIR stay as they are
#
# Result: DIR/Jarvis-unsigned.ipa and DIR/JarvisRunner-unsigned.ipa. "Unsigned" means: by
# nobody. They do not install as they are; a sideloading tool signs them with your own Apple ID
# (docs/INSTALL.md). They do have an ad hoc signature, one without a certificate, because such a
# tool gives an app only the entitlements that the program asks for in its signature.
# The runner is packed in the form that starts without Xcode: without its own copy of Apple's
# test libraries, so that it uses the iPhone's. Both packages are checked (check-packages.py).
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
    -h|--help) awk 'NR > 1 { if (!/^#/) exit; print }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
done

[ "$(uname -s)" = "Darwin" ] || die "macOS only (needs Xcode)"
command -v xcodebuild >/dev/null 2>&1 || die "xcodebuild not found. Install Xcode 26 or newer."
command -v xcodegen >/dev/null 2>&1 || die "xcodegen not found. Install it with: brew install xcodegen"

if [ "$skip_bootstrap" -eq 0 ]; then JARVIS_DEVICE_ONLY=1 "$here/bootstrap.sh"; fi
[ -d "$shell/Frameworks/JarvisCoreFFI.xcframework" ] \
  || die "Shell/Frameworks/JarvisCoreFFI.xcframework is missing; run without --skip-bootstrap"
(cd "$shell" && xcodegen generate)
mkdir -p "$out"
out="$(cd "$out" && pwd)"
# Only what an earlier run left: DIR can be any folder of yours.
rm -f "$out"/Jarvis-unsigned.ipa "$out"/JarvisRunner-unsigned.ipa "$out"/jarvis.log "$out"/runner.log "$out"/ui-tests.log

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

# remove_signatures APP: Xcode's own test runner, which the runner's app is made from, comes
# signed by Apple. The tool that signs the package starts from a clean one.
remove_signatures() {
  local file
  find "$1" \( -name _CodeSignature -o -name embedded.mobileprovision \) -prune -exec rm -rf {} +
  find "$1" -type f -print0 | while IFS= read -r -d '' file; do
    case "$(file -b "$file")" in *Mach-O*) codesign --remove-signature "$file" ;; esac
  done
}

# sign CODE [TARGET]: ad hoc, with what the target asks for, if anything
# (App/TARGET/TARGET.entitlements). The build settings in that file are filled in here, because
# Xcode did not sign: ten A's stand for the team until the signing tool puts in the real one.
sign() {
  local code="$1" wanted="$shell/App/${2:-}/${2:-}.entitlements" filled
  if [ -f "$wanted" ]; then
    filled="$(mktemp)"
    sed -e "s/\\\$(JARVIS_BUNDLE_ID)/$bundle_id/g" -e "s/\\\$(AppIdentifierPrefix)/AAAAAAAAAA./g" "$wanted" > "$filled"
    codesign --force --sign - --entitlements "$filled" "$code"
    rm -f "$filled"
  else
    codesign --force --sign - "$code"
  fi
}

# pack APP IPA: the layout every sideloading tool expects (Payload/<name>.app).
pack() {
  local built="$1" ipa="$2" stage app inner
  [ -d "$built" ] || die "$built was not built"
  stage="$(mktemp -d)"
  mkdir -p "$stage/Payload"
  cp -R "$built" "$stage/Payload/"
  app="$stage/Payload/$(basename "$built")"
  # Xcode 26.6 puts the runner's debug symbols beside the test bundle, whatever
  # DEBUG_INFORMATION_FORMAT says; a signing tool takes them for an extension.
  find "$app" -name '*.dSYM' -prune -exec rm -rf {} +
  remove_signatures "$app"
  # Signed from the inside out: the signature of the app covers what is in it.
  if [ "$(basename "$app")" = JarvisRunner-Runner.app ]; then
    # Xcode's copy of the test libraries (project.yml says why). The runner has no others.
    rm -rf "$app/Frameworks"
    # Signing tools treat the test bundle as an extension of the runner, whose id has to continue
    # the runner's. iloader insists on it; Xcode and SideStore's Nightly take any id.
    inner="$app/PlugIns/JarvisRunner.xctest"
    python3 -I "$here/lib/iphone.py" rename "$inner/Info.plist" "$bundle_id.runner.xctrunner.tests"
    sign "$inner"
    sign "$app" JarvisRunner
  else
    for inner in "$app"/Frameworks/* "$app"/PlugIns/*.appex; do
      if [ -e "$inner" ]; then sign "$inner" "$(basename "$inner" .appex)"; fi
    done
    sign "$app" Jarvis
  fi
  (cd "$stage" && /usr/bin/zip -qry "$ipa" Payload)
  rm -rf "$stage"
  log "$(basename "$ipa"): $(du -h "$ipa" | cut -f1 | tr -d ' ')"
}

# The id they are built with: the owner's own when this Mac has one, else the default.
bundle_id="$(python3 -I "$here/lib/iphone.py" setting "$shell/Config/Local.xcconfig" JARVIS_BUNDLE_ID)"
[ -n "$bundle_id" ] || bundle_id="$(python3 -I "$here/lib/iphone.py" setting "$shell/Config/Jarvis.xcconfig" JARVIS_BUNDLE_ID)"

build jarvis -scheme Jarvis -configuration Release build
pack "$derived/Build/Products/Release-iphoneos/Jarvis.app" "$out/Jarvis-unsigned.ipa"

# The runner is a UI-test bundle: Xcode wraps it in an app of its own ("-Runner.app"). Release,
# not Debug as usual for tests: it reads whole screens for days, and the app is built already.
build runner -scheme JarvisRunner -configuration Release build-for-testing
pack "$derived/Build/Products/Release-iphoneos/JarvisRunner-Runner.app" "$out/JarvisRunner-unsigned.ipa"

if [ "$with_ui_tests" -eq 1 ]; then
  build ui-tests -scheme Jarvis -configuration Debug build-for-testing
fi

python3 -I "$here/check-packages.py" --id "$bundle_id" --project "$shell/project.yml" \
  "$out/Jarvis-unsigned.ipa" "$out/JarvisRunner-unsigned.ipa" >&2 \
  || die "the packages are not in order (list above)"
log "done: $out"
