#!/usr/bin/env bash
# One command for the iPhone Simulator QA, used by CI (.github/workflows/ios.yml) and on a Mac.
#
#   scripts/sim-qa.sh [--only-testing ID]... [--skip-testing ID]... [--skip-bootstrap]
#                     [--sign-in-probes] [--device NAME] [--out DIR]
#                     [--build-only | --skip-build] [--time-limits DEFAULT MAX]
#                     [--stop-after MINUTES] [--no-diagnostics]
#
#   --only-testing ID   run only this test (repeatable), e.g. JarvisUITests/SomeTests/testFoo
#   --skip-testing ID   leave this test or class out (repeatable). CI splits the suites over
#                       machines with it: what one machine leaves out, another runs.
#   --skip-bootstrap    do not rebuild the Rust core / xcframework (reuse Frameworks/)
#   --sign-in-probes    what CredentialProbeTests need: the simulator build of the app gets the
#                       entitlements of Sign in with Apple and Apple Pay (never a device build),
#                       and this script answers the probes' requests to show the simulator a face
#   --device NAME       simulator device name to use instead of the automatic pick
#   --out DIR           artifact directory (default: Shell/build/qa). It is emptied first; a
#                       folder with files this script did not make is refused
#   --build-only        stop after build-for-testing (the simulator stays booted)
#   --skip-build        test what an earlier --build-only run built (implies --skip-bootstrap).
#                       Together: build once, start something the tests need, then test as
#                       often as wanted, each time with its own --out (real-model-qa.sh)
#   --time-limits DEFAULT MAX
#                       seconds a test may take when it does not say, and at most
#                       (default: 180 480)
#   --stop-after MINUTES
#                       the screen gallery takes no more pictures this long after the tests
#                       began and says which are missing. Less than the job's own limit: a run
#                       that is cut off exports nothing (default: no limit)
#   --no-diagnostics    after a failed test collect no system logs (up to 3 minutes): for runs in
#                       which a failed test is a result, not a fault (real-model-qa.sh)
#
# Steps: tool check, bootstrap, xcodegen, pick + boot a simulator, build-for-testing,
# test-without-building, then ALWAYS export attachments, test summary and logs into the
# artifact directory. The exit code is the test run's (non-zero on failures) even though the
# export still happens.
#
# Written for bash 3.2 (the macOS system bash): no mapfile, no associative arrays, and
# arrays that may be empty are expanded with the ${a[@]+"${a[@]}"} idiom.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
shell="$(dirname "$here")"
qa="$shell/build/qa"
derived="$shell/build/DerivedData"
skip_bootstrap=0
sign_in_probes=0
device_name=""
only_testing=()
skip_testing=()
build_only=0
skip_build=0
time_default=180
time_max=480
stop_after=0
diagnostics=1

die() { echo "sim-qa: $*" >&2; exit 2; }
log() { echo "sim-qa: $*" >&2; }
group() { if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::group::$*"; else echo "== $* =="; fi; }
endgroup() { if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::endgroup::"; fi; }

while [ "$#" -gt 0 ]; do
  case "$1" in
    --only-testing) [ "$#" -ge 2 ] || die "--only-testing needs a test identifier"
                    only_testing+=("-only-testing:$2"); shift 2 ;;
    --skip-testing) [ "$#" -ge 2 ] || die "--skip-testing needs a test identifier"
                    skip_testing+=("-skip-testing:$2"); shift 2 ;;
    --skip-bootstrap) skip_bootstrap=1; shift ;;
    --sign-in-probes) sign_in_probes=1; shift ;;
    --device) [ "$#" -ge 2 ] || die "--device needs a name"; device_name="$2"; shift 2 ;;
    --out) [ "$#" -ge 2 ] || die "--out needs a directory"; qa="$2"; shift 2 ;;
    --build-only) build_only=1; shift ;;
    --skip-build) skip_build=1; skip_bootstrap=1; shift ;;
    --time-limits) [ "$#" -ge 3 ] || die "--time-limits needs two numbers of seconds"
                   time_default="$2"; time_max="$3"; shift 3 ;;
    --stop-after) [ "$#" -ge 2 ] || die "--stop-after needs a number of minutes"; stop_after="$2"; shift 2 ;;
    --no-diagnostics) diagnostics=0; shift ;;
    -h|--help) awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
done

[ "$build_only" -eq 0 ] || [ "$skip_build" -eq 0 ] || die "--build-only and --skip-build exclude each other"
for n in "$time_default" "$time_max"; do
  case "$n" in ''|*[!0-9]*) die "--time-limits takes whole seconds, not '$n'" ;; esac
done
case "$stop_after" in ''|*[!0-9]*) die "--stop-after takes whole minutes, not '$stop_after'" ;; esac
[ "$time_default" -le "$time_max" ] || die "--time-limits: the default ($time_default) is more than the most ($time_max)"

# ---------------------------------------------------------------- 1. tools
[ "$(uname -s)" = "Darwin" ] || die "macOS only (needs Xcode and the iOS Simulator)"
need() { command -v "$1" >/dev/null 2>&1 || die "$1 not found. $2"; }
need xcodebuild "Install Xcode 26 or newer and run: sudo xcode-select -s /Applications/Xcode.app/Contents/Developer"
need xcrun "Install the Xcode command line tools: xcode-select --install"
need xcodegen "Install it with: brew install xcodegen"
need python3 "Install the command line tools (xcode-select --install) or: brew install python"
if [ "$skip_bootstrap" -eq 0 ]; then
  need rustup "Install Rust from https://rustup.rs"
  need cargo "Install Rust from https://rustup.rs"
  # Inside core/: its rust-toolchain.toml decides which toolchain the targets belong to.
  installed_targets="$(cd "$shell/../core" && rustup target list --installed)"
  for t in aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin; do
    grep -qx "$t" <<<"$installed_targets" || die "Rust target $t missing. Run: rustup target add $t"
  done
fi
xcode_major="$(xcodebuild -version | sed -n 's/^Xcode \([0-9]*\).*/\1/p' | head -n 1)"
if [ -z "$xcode_major" ] || [ "$xcode_major" -lt 26 ]; then
  die "Xcode 26 or newer is required (Package.swift declares iOS 26); found: $(xcodebuild -version | head -n 1). Select one with xcode-select -s or DEVELOPER_DIR."
fi

# The folder is emptied, so it has to be this script's own: the default one, one with the mark an
# earlier run left, or an empty one.
if [ "$qa" != "$shell/build/qa" ] && [ -e "$qa" ] && [ ! -e "$qa/.made-by-sim-qa" ]; then
  if [ ! -d "$qa" ] || [ -n "$(ls -A "$qa")" ]; then
    die "$qa holds something this script did not make; name a new or an empty folder"
  fi
fi
rm -rf "$qa"
mkdir -p "$qa"
: > "$qa/.made-by-sim-qa"
group "environment"
sw_vers
xcodebuild -version
xcrun --show-sdk-version --sdk iphonesimulator || true
xcrun simctl list runtimes
endgroup

# ---------------------------------------------------------------- 2. bootstrap + project
if [ "$skip_bootstrap" -eq 0 ]; then
  group "bootstrap (Rust core, bindings, xcframework)"
  "$here/bootstrap.sh"
  endgroup
fi
[ -d "$shell/Frameworks/JarvisCoreFFI.xcframework" ] \
  || die "Shell/Frameworks/JarvisCoreFFI.xcframework is missing; run without --skip-bootstrap"
if [ "$skip_build" -eq 0 ]; then
  group "xcodegen"
  (cd "$shell" && xcodegen generate)
  endgroup
fi
[ -d "$shell/Jarvis.xcodeproj" ] || die "there is no Shell/Jarvis.xcodeproj (xcodegen makes it; --skip-build needs an earlier --build-only)"

# ---------------------------------------------------------------- 3. simulator
# Picks at runtime instead of hard-coding a name or UDID: runner images change their
# simulator set between releases.
group "simulator selection"
xcrun simctl list devices available --json > "$qa/simctl-devices.json"
xcrun simctl list devicetypes --json > "$qa/simctl-devicetypes.json"
xcrun simctl list runtimes --json > "$qa/simctl-runtimes.json"

pick="$(python3 -I - "$qa/simctl-devices.json" "$device_name" <<'PY'
import json, re, sys

devices_file, wanted = sys.argv[1], sys.argv[2].strip().lower()
data = json.load(open(devices_file))["devices"]

def version(key):
    m = re.search(r"SimRuntime\.iOS-(\d+)-(\d+)(?:-(\d+))?$", key)
    return tuple(int(x or 0) for x in m.groups()) if m else None

rows = []
for key, devs in data.items():
    v = version(key)
    if v is None:
        continue
    for d in devs:
        if d.get("isAvailable", True):
            rows.append((v, d["name"], d["udid"], d.get("state", "?")))
rows.sort(key=lambda r: (r[0], r[1]), reverse=True)
sys.stderr.write("available iOS simulator devices (newest runtime first):\n")
for v, name, udid, state in rows:
    sys.stderr.write("  iOS %-8s %-34s %s  %s\n" % (".".join(map(str, v)), name, udid, state))

def tier(name):
    if name == "iPhone 17 Pro Max":
        return 0
    if name.startswith("iPhone") and "Pro Max" in name:
        return 1
    return 2 if name.startswith("iPhone") else 9

def model_number(name):
    m = re.match(r"iPhone (\d+)", name)
    return int(m.group(1)) if m else 0

cands = []
for v, name, udid, state in rows:
    if v < (26, 0):  # Package.swift declares .iOS("26.0")
        continue
    if wanted:
        if name.lower() == wanted:
            cands.append(((0, tuple(-x for x in v), 0), v, name, udid))
    elif tier(name) < 9:
        cands.append(((tier(name), tuple(-x for x in v), -model_number(name)), v, name, udid))
if not cands:
    sys.exit(4)
cands.sort()
_, v, name, udid = cands[0]
print("%s\t%s\t%s" % (udid, name, ".".join(map(str, v))))
PY
)" || pick_rc=$?
pick_rc="${pick_rc:-0}"

if [ "$pick_rc" -ne 0 ] || [ -z "$pick" ]; then
  log "no matching iOS 26+ simulator device is installed; trying to create one"
  create="$(python3 -I - "$qa/simctl-devicetypes.json" "$qa/simctl-runtimes.json" "$device_name" <<'PY'
import json, re, sys

types = json.load(open(sys.argv[1]))["devicetypes"]
runtimes = json.load(open(sys.argv[2]))["runtimes"]
wanted = sys.argv[3].strip().lower()

def version(r):
    return tuple(int(x) for x in re.findall(r"\d+", r.get("version", "0")))

ios = [r for r in runtimes
       if r.get("isAvailable", True) and r.get("identifier", "").find("SimRuntime.iOS-") >= 0
       and version(r) >= (26, 0)]
if not ios:
    sys.exit(4)
runtime = max(ios, key=version)
iphones = [t for t in types if t["name"].startswith("iPhone")]

def rank(t):
    name = t["name"]
    if wanted:
        return (0 if name.lower() == wanted else 9, 0)
    if name == "iPhone 17 Pro Max":
        return (0, 0)
    n = re.match(r"iPhone (\d+)", name)
    return (1 if "Pro Max" in name else 2, -(int(n.group(1)) if n else 0))

best = min(iphones, key=rank, default=None)
if best is None or (wanted and rank(best)[0] != 0):
    sys.exit(4)
print("%s\t%s\t%s" % (best["identifier"], runtime["identifier"], best["name"]))
PY
)" || die "no iOS 26+ runtime / iPhone device type available. Install the iOS 26 simulator runtime (Xcode > Settings > Components); see $qa/simctl-*.json"
  type_id="$(cut -f1 <<<"$create")"
  runtime_id="$(cut -f2 <<<"$create")"
  name="$(cut -f3 <<<"$create")"
  udid="$(xcrun simctl create "Jarvis QA $name" "$type_id" "$runtime_id")"
  ios_version="$(sed -n 's/.*SimRuntime\.iOS-\([0-9-]*\)$/\1/p' <<<"$runtime_id" | tr - .)"
else
  udid="$(cut -f1 <<<"$pick")"
  name="$(cut -f2 <<<"$pick")"
  ios_version="$(cut -f3 <<<"$pick")"
fi
log "picked: $name (iOS $ios_version) $udid"
echo "$name|$ios_version|$udid" > "$qa/device.txt"
endgroup

group "boot simulator"
# The UI tests type through the software keyboard; with a hardware keyboard "connected"
# the simulator hides it and typing can fail. Set before the Simulator app starts.
defaults write com.apple.iphonesimulator ConnectHardwareKeyboard -bool false || true
# bootstatus -b boots the device if needed and returns once it is usable; the watchdog
# stops a hung boot from eating the whole job timeout.
boot_timeout=420
( xcrun simctl bootstatus "$udid" -b ) &
boot_pid=$!
( sleep "$boot_timeout"; kill "$boot_pid" 2>/dev/null ) &
watchdog_pid=$!
boot_rc=0
wait "$boot_pid" || boot_rc=$?
kill "$watchdog_pid" 2>/dev/null || true
wait "$watchdog_pid" 2>/dev/null || true
[ "$boot_rc" -eq 0 ] || die "simulator $udid did not finish booting within ${boot_timeout}s (exit $boot_rc)"
xcrun simctl list devices | grep -F "$udid" || true
endgroup

# What only the host can do to a simulator, for the sign-in probes
# (App/JarvisUITests/Support/SimulatorHost.swift): a probe leaves a file with one fixed word in
# the temporary folder of its container, this loop answers it beside it with the exit status and
# the output. Words, never commands: nothing a request holds is run.
serve_host_requests() {
  local root="$HOME/Library/Developer/CoreSimulator/Devices/$udid/data/Containers/Data/Application"
  local enrolment="com.apple.BiometricKit.enrollmentChanged" face="com.apple.BiometricKit_Sim.pearl"
  local notify="xcrun simctl spawn $udid notifyutil"
  local f word out rc
  while :; do
    for f in "$root"/*/tmp/jarvis-sim-host/*.request; do
      [ -f "$f" ] || continue
      word="$(head -c 40 "$f" | tr -cd 'a-z-')"
      rc=0
      case "$word" in
        enrol) out="$( { $notify -s "$enrolment" 1 && $notify -p "$enrolment"; } 2>&1)" || rc=$? ;;
        unenrol) out="$( { $notify -s "$enrolment" 0 && $notify -p "$enrolment"; } 2>&1)" || rc=$? ;;
        match) out="$($notify -p "$face.match" 2>&1)" || rc=$? ;;
        no-match) out="$($notify -p "$face.nomatch" 2>&1)" || rc=$? ;;
        *) out="unknown request"; rc=2 ;;
      esac
      rm -f "$f"
      printf '%s %s %s\n' "$rc" "$word" "$out" > "${f%.request}.part"
      mv "${f%.request}.part" "${f%.request}.answer"
      echo "sim-qa: host request $word: exit $rc $out" >&2
    done
    sleep 0.2
  done
}
if [ "$sign_in_probes" -eq 1 ]; then
  serve_host_requests &
  host_requests_pid=$!
  trap 'kill "$host_requests_pid" 2>/dev/null || true' EXIT
fi

# ---------------------------------------------------------------- 4. build + test
# Pipes through xcbeautify only when it is installed; the raw log is always kept.
run_xcodebuild() { # run_xcodebuild LOGFILE args...
  local logfile="$1"; shift
  local rc=0
  if command -v xcbeautify >/dev/null 2>&1; then
    local beautify=(xcbeautify)
    if [ -n "${GITHUB_ACTIONS:-}" ]; then beautify+=(--renderer github-actions); fi
    xcodebuild "$@" 2>&1 | tee "$logfile" | "${beautify[@]}" || rc=$?
  else
    xcodebuild "$@" 2>&1 | tee "$logfile" || rc=$?
  fi
  return "$rc"
}

common=(
  -project "$shell/Jarvis.xcodeproj"
  -scheme Jarvis
  -destination "platform=iOS Simulator,id=$udid"
  -derivedDataPath "$derived"
  CODE_SIGNING_ALLOWED=NO
)
# Signing is off here, so Xcode embeds no entitlements; a simulator app then has them in two
# sections of its executable (the property list, and the same in DER form), which is where the
# simulator's system services look. project.yml adds these flags to the app target only, for the
# simulator only, and only when this script passes them.
if [ "$sign_in_probes" -eq 1 ]; then
  ents="$shell/build/probe-entitlements"
  mkdir -p "$ents"
  cat > "$ents/probe.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.developer.applesignin</key>
  <array><string>Default</string></array>
  <key>com.apple.developer.in-app-payments</key>
  <array><string>merchant.dev.jarvis.probe</string></array>
</dict>
</plist>
PLIST
  flags="-Wl,-sectcreate,__TEXT,__entitlements,$ents/probe.plist"
  if derq query -f xml -i "$ents/probe.plist" -o "$ents/probe.der" --raw && [ -s "$ents/probe.der" ]; then
    flags="$flags -Wl,-sectcreate,__TEXT,__ents_der,$ents/probe.der"
  else
    log "WARNING: derq did not write the DER form of the probe entitlements; only the property list is embedded"
  fi
  # The debug build keeps the app's code in a library beside a small executable; the sections
  # must be in the executable itself.
  common+=("JARVIS_PROBE_LDFLAGS=$flags" ENABLE_DEBUG_DYLIB=NO)
fi
result="$qa/Jarvis.xcresult"
build_result="$qa/Jarvis-build.xcresult"
rm -rf "$result" "$build_result"

build_rc=0
if [ "$skip_build" -eq 0 ]; then
  group "xcodebuild build-for-testing"
  run_xcodebuild "$qa/xcodebuild-build.log" build-for-testing "${common[@]}" \
    -resultBundlePath "$build_result" || build_rc=$?
  endgroup
fi
write_failure_summary() {
  {
    echo "### iPhone Simulator QA: build failed"
    echo
    echo "Device: $name, iOS $ios_version"
    echo
    echo '```'
    grep -E "error:|\*\* BUILD FAILED|Command .* failed" "$qa/xcodebuild-build.log" | head -n 40 || true
    echo '```'
  } > "$qa/summary.md"
  cat "$qa/summary.md"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then cat "$qa/summary.md" >> "$GITHUB_STEP_SUMMARY"; fi
}
if [ "$build_rc" -ne 0 ]; then
  log "build-for-testing failed (exit $build_rc)"
  write_failure_summary
  exit "$build_rc"
fi
if [ "$build_only" -eq 1 ]; then
  log "built; not testing (--build-only)"
  exit 0
fi

# Per-test time limits: a test that waits on something that never happens (a lock that is
# never seen to clear) must fail with its diagnostics in minutes, not eat the job timeout.
group "xcodebuild test-without-building"
test_rc=0
# xcodebuild hands variables with this prefix to the tests, without the prefix.
if [ "$stop_after" -gt 0 ]; then export TEST_RUNNER_JARVIS_STOP_AT="$(($(date +%s) + stop_after * 60))"; fi
: > "$qa/.test-start"
run_xcodebuild "$qa/xcodebuild-test.log" test-without-building "${common[@]}" \
  -resultBundlePath "$result" \
  -parallel-testing-enabled NO \
  -test-timeouts-enabled YES \
  -default-test-execution-time-allowance "$time_default" \
  -maximum-test-execution-time-allowance "$time_max" \
  ${only_testing[@]+"${only_testing[@]}"} \
  ${skip_testing[@]+"${skip_testing[@]}"} || test_rc=$?
endgroup
log "test-without-building exit code: $test_rc"

# ---------------------------------------------------------------- 5. export (always)
# Best-effort from here on: a failed export must not hide the test result.
xcrun simctl io "$udid" screenshot "$qa/final-screen.png" >/dev/null 2>&1 || true

# After a failed run, keep what says why a process died: crash reports written since the tests
# began and the errors and faults the app, the test runner and the test daemon logged. (A
# run ended with "Test crashed with signal term" and nothing in the artifact said which
# process went first or why.) Text only, best effort, bounded in time and size.
if [ "$test_rc" -ne 0 ] && [ "$diagnostics" -eq 1 ]; then
  group "diagnostics after a failed run"
  mkdir -p "$qa/diagnostics"
  find "$HOME/Library/Logs/DiagnosticReports" -type f \( -name "*.ips" -o -name "*.crash" \) \
    -newer "$qa/.test-start" -exec cp {} "$qa/diagnostics/" \; 2>/dev/null || true
  ls -1 "$qa/diagnostics" 2>/dev/null | sed 's/^/sim-qa: crash report: /' >&2 || true
  ( xcrun simctl spawn "$udid" log show --last 100m --style compact \
      --predicate '(process == "Jarvis" OR process == "JarvisUITests-Runner" OR process == "testmanagerd") AND (messageType == error OR messageType == fault)' \
      2>/dev/null | tail -n 20000 > "$qa/diagnostics/simulator-errors.txt" ) &
  log_pid=$!
  ( sleep 180; pkill -P "$log_pid" 2>/dev/null; kill "$log_pid" 2>/dev/null ) >/dev/null 2>&1 &
  watch_pid=$!
  wait "$log_pid" 2>/dev/null || true
  pkill -P "$watch_pid" 2>/dev/null || true
  kill "$watch_pid" 2>/dev/null || true
  endgroup
fi

if [ -d "$result" ]; then
  group "export attachments and test results"
  # Syntax per `xcresulttool` man page (Xcode 16+/26): export attachments --path --output-path.
  mkdir -p "$qa/attachments"
  if ! xcrun xcresulttool export attachments --path "$result" --output-path "$qa/attachments"; then
    log "WARNING: 'xcresulttool export attachments' failed; the .xcresult itself is still kept"
  fi
  xcrun xcresulttool get test-results summary --path "$result" --compact > "$qa/summary.json" \
    || { log "WARNING: 'xcresulttool get test-results summary' failed"; rm -f "$qa/summary.json"; }
  xcrun xcresulttool get test-results tests --path "$result" --compact > "$qa/tests.json" \
    || { log "WARNING: 'xcresulttool get test-results tests' failed"; rm -f "$qa/tests.json"; }
  # What SpeedUITests measured, when they ran.
  xcrun xcresulttool get test-results metrics --path "$result" --compact > "$qa/metrics.json" 2>/dev/null \
    || rm -f "$qa/metrics.json"
  # Attachment files are exported under opaque names; add a copy under readable names.
  python3 -I - "$qa/attachments" <<'PY' || log "WARNING: could not build the readable attachment index"
import json, os, re, shutil, sys

root = sys.argv[1]
manifest = os.path.join(root, "manifest.json")
if not os.path.exists(manifest):
    sys.exit(0)
for entry in json.load(open(manifest)):
    test = re.sub(r"[^A-Za-z0-9._-]+", "_", str(entry.get("testIdentifier", "unknown")))
    for att in entry.get("attachments", []):
        src = os.path.join(root, att.get("exportedFileName", ""))
        # The screen gallery's files go to its contact sheet instead.
        if not os.path.isfile(src) or (att.get("suggestedHumanReadableName") or "").startswith(("gallery--", "checks--", "reading--")):
            continue
        human = re.sub(r"[^A-Za-z0-9._-]+", "_", att.get("suggestedHumanReadableName") or att["exportedFileName"])
        dest_dir = os.path.join(root, "by-test", test)
        os.makedirs(dest_dir, exist_ok=True)
        shutil.copyfile(src, os.path.join(dest_dir, human))
PY
  # The screen gallery (when it ran): every picture on one page, with what the checks found.
  python3 -I "$here/contact-sheet.py" "$qa/attachments" "$qa" || log "WARNING: no contact sheet"
  endgroup
else
  log "WARNING: no result bundle at $result (the test run did not get far enough)"
fi

# The launch screen shows only until the app has drawn itself, too short for a UI test: take
# pictures in a row while it starts. The first ones may still show the Home Screen.
if [ -d "$qa/gallery" ]; then
  group "launch screen"
  xcrun simctl terminate "$udid" dev.jarvis.app >/dev/null 2>&1 || true
  xcrun simctl launch "$udid" dev.jarvis.app -jarvis-playground -jarvis-reset -jarvis-regular-tabs >/dev/null 2>&1 &
  launch_pid=$!
  for n in 1 2 3 4 5 6; do
    xcrun simctl io "$udid" screenshot "$qa/gallery/launch.$n.png" >/dev/null 2>&1 || true
  done
  wait "$launch_pid" || log "WARNING: the app did not start for the launch pictures"
  endgroup
fi

# ---------------------------------------------------------------- 6. summary
group "test summary"
python3 -I - "$qa" "$name" "$ios_version" "$test_rc" <<'PY' | tee "$qa/summary.md"
import json, os, re, sys

qa, device, ios, rc = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])

def load(name):
    try:
        return json.load(open(os.path.join(qa, name)))
    except Exception:
        return None

summary, tests = load("summary.json"), load("tests.json")
cases = []  # (identifier, result, [failure messages])
durations = []  # (seconds, identifier)

def walk(node, path):
    kind, label = node.get("nodeType", ""), node.get("name", "")
    if kind == "Test Case":
        msgs = []
        def collect(n):
            for c in n.get("children", []):
                if c.get("nodeType") == "Failure Message":
                    msgs.append(c.get("name", ""))
                collect(c)
        collect(node)
        cases.append(("/".join(path + [label]), node.get("result", "Unknown"), msgs))
        try:
            durations.append((float(node.get("durationInSeconds") or 0), "/".join(path + [label])))
        except (TypeError, ValueError):
            pass
        return
    nxt = path if kind in ("Test Plan", "Test Target") else path + [label]
    for c in node.get("children", []):
        walk(c, nxt)

if tests:
    for n in tests.get("testNodes", []):
        walk(n, [])

passed = sum(1 for c in cases if c[1] == "Passed")
failed = sum(1 for c in cases if c[1] == "Failed")
skipped = sum(1 for c in cases if c[1] == "Skipped")
total = len(cases)
if not cases and summary:
    passed, failed = summary.get("passedTests", 0), summary.get("failedTests", 0)
    skipped, total = summary.get("skippedTests", 0), summary.get("totalTestCount", 0)

failures = [(i, m) for i, r, m in cases if r == "Failed"]
if not failures and summary:
    failures = [(f.get("testIdentifierString") or f.get("testName", "?"), [f.get("failureText", "")])
                for f in summary.get("testFailures", [])]

have_results = bool(cases) or bool(summary)
verdict = "PASSED" if rc == 0 else "FAILED"
out = ["### iPhone Simulator QA: %s" % verdict, "",
       "- Device: %s, iOS %s" % (device, ios)]
if have_results:
    out.append("- Tests: %d total, %d passed, %d failed, %d skipped" % (total, passed, failed, skipped))
else:
    out.append("- Tests: no readable result bundle (see xcodebuild-test.log)")
if rc != 0 and not failures:
    out.append("- xcodebuild exited %d without per-test failures (build/launch problem; see xcodebuild-test.log)" % rc)
if failures:
    out += ["", "Failed tests:", ""]
    for ident, msgs in failures:
        out.append("- `%s`" % ident)
        for m in msgs:
            if m:
                out.append("  - %s" % " ".join(str(m).split()))
# Slowest tests: a test drifting toward its time limit shows here before it starts failing.
if durations:
    durations.sort(reverse=True)
    out += ["", "Slowest tests (%.0f s in all):" % sum(d for d, _ in durations), ""]
    out += ["- %.0f s `%s`" % (d, ident) for d, ident in durations[:6]]
# What the speed tests measured, as XCTest writes it into the log.
measured = []
try:
    with open(os.path.join(qa, "xcodebuild-test.log"), encoding="utf-8", errors="replace") as log:
        for line in log:
            m = re.search(r"\[(?:\w+\.)?(\w+ \w+)\]' measured \[([^\]]+)\] average: ([\d.]+), relative standard deviation: ([\d.]+)%", line)
            if m:
                measured.append("- `%s`: %s, average %s, deviation %s %%" % (m[1].replace(" ", "/"), m[2], m[3], m[4]))
except OSError:
    pass
if measured:
    out += ["", "Measured:", ""] + measured
print("\n".join(out))

if os.environ.get("GITHUB_STEP_SUMMARY"):
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as f:
        f.write("\n".join(out) + "\n")
if os.environ.get("GITHUB_ACTIONS"):
    for ident, msgs in failures:
        text = " | ".join(" ".join(str(m).split()) for m in msgs if m) or "failed"
        sys.stderr.write("::error title=UI test failed::%s: %s\n" % (ident, text.replace("\n", "%0A")))
PY
endgroup

log "artifacts in $qa"
ls -la "$qa" >&2 || true
exit "$test_rc"
