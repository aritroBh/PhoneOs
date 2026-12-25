#!/usr/bin/env bash
# Starts Jarvis's runner in a simulator the way an iPhone does when its icon is tapped: as an
# app on its own, without Xcode and without a test run around it. Then it looks whether
#   1. the runner gets out of the front, opens Jarvis by itself, and Jarvis proves the key it
#      was given,
#   2. starting it a second time leaves both as they are (a picture of its screen is kept),
#   3. Jarvis proves its key again to a runner that was closed and started again.
#
#   scripts/runner-alone-sim.sh [--out DIR]
#
# Needs a booted simulator and what scripts/sim-qa.sh built. Used by CI after the UI tests.
# What it cannot show: the developer disk image, the passcode question and the signature of a
# real iPhone (docs/spikes/S1-runner.md).
#
# Written for bash 3.2 (the macOS system bash).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
shell="$(dirname "$here")"
products="$shell/build/DerivedData/Build/Products/Debug-iphonesimulator"
out="$shell/build/qa/runner-alone"

die() { echo "runner-alone-sim: $*" >&2; exit 1; }
log() { echo "runner-alone-sim: $*" >&2; }

while [ "$#" -gt 0 ]; do
  case "$1" in
    --out) [ "$#" -ge 2 ] || die "--out needs a directory"; out="$2"; shift 2 ;;
    -h|--help) awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
done

[ "$(uname -s)" = "Darwin" ] || die "macOS only (needs the iOS Simulator)"
for package in Jarvis.app JarvisRunner-Runner.app; do
  [ -d "$products/$package" ] || die "$products/$package is missing; run scripts/sim-qa.sh first"
done
mkdir -p "$out"
out="$(cd "$out" && pwd)"
udid="$(xcrun simctl list devices booted | sed -n 's/.*(\([0-9A-F-]\{36\}\)) (Booted).*/\1/p' | head -n 1)"
[ -n "$udid" ] || die "no simulator is booted"

id_of() { plutil -extract CFBundleIdentifier raw -o - "$products/$1/Info.plist"; }
jarvis="$(id_of Jarvis.app)"
runner="$(id_of JarvisRunner-Runner.app)"
pid_of() { pgrep -f "/$1( |\$)" | head -n 1 || true; }
jarvis_pid() { pid_of Jarvis.app/Jarvis; }
runner_pid() { pid_of JarvisRunner-Runner.app/JarvisRunner-Runner; }

started="$(date '+%Y-%m-%d %H:%M:%S')"
touch "$out/started"
# What the runner said since this script began (kinds of events only, by its own rule). It writes
# its lines into this file, because the system's log can lose them (RunnerLog.swift); the log is
# asked when there is none.
says="$out/says.txt"
: > "$says"
said() {
  if [ -s "$says" ]; then cat "$says"; return 0; fi
  xcrun simctl spawn "$udid" log show --start "$started" --style compact \
    --predicate 'process == "JarvisRunner-Runner" AND eventMessage BEGINSWITH "JarvisRunner:"' 2>/dev/null
}
proofs() { said | grep -c 'JarvisRunner: authenticated' || true; }

# Why the runner ended: its crash report, which the system writes some seconds after a crash.
crash() {
  local report="" left
  for ((left = 10; left > 0; left--)); do
    report="$(find "$HOME/Library/Logs/DiagnosticReports" -name 'JarvisRunner-Runner*.ips' -newer "$out/started" 2>/dev/null | tail -n 1)"
    [ -z "$report" ] || break
    sleep 2
  done
  [ -n "$report" ] || { log "no crash report of the runner"; return 0; }
  cp "$report" "$out/"
  python3 -I - "$report" >&2 <<'PY' || true
import json, sys
report = json.loads(open(sys.argv[1], encoding="utf-8", errors="replace").read().split("\n", 1)[1])
end = report.get("termination") or {}
print("runner-alone-sim: crash report:", end.get("namespace"), end.get("indicator"), (report.get("exception") or {}).get("type"))
for line in end.get("reasons", []) + end.get("details", []) + [str(report.get("asi") or "")]:
    print("  " + line)
PY
}

# failed WHAT: the end, with everything known. The system's own lines about the runner say what
# it does not live to say itself: a library that is missing, or who ended it.
failed() {
  said > "$out/runner-log.txt" || true
  xcrun simctl spawn "$udid" log show --start "$started" --info --style compact --predicate \
    'process == "JarvisRunner-Runner" OR (process IN {"SpringBoard", "runningboardd", "launchd_sim", "testmanagerd"} AND (eventMessage CONTAINS "JarvisRunner" OR eventMessage CONTAINS "xctrunner"))' \
    > "$out/system-log.txt" 2>/dev/null || true
  xcrun simctl io "$udid" screenshot "$out/failed.png" >/dev/null 2>&1 || true
  tail -n 40 "$out/runner-log.txt" >&2
  echo "-- the system about the runner, the last lines:" >&2
  cut -c 1-300 "$out/system-log.txt" | tail -n 60 >&2 || true
  [ -n "$(runner_pid)" ] || crash
  die "$1 (Jarvis: $(jarvis_pid), runner: $(runner_pid)); pictures and log in $out"
}

# Apple's test libraries: an iPhone has them from the developer disk image, in a simulator Xcode
# names its own. Xcode 26 also copies them into the runner, Xcode 27 does not, and without them
# the runner ends before its first line.
libraries="$(xcrun --sdk iphonesimulator --show-sdk-platform-path)/Developer"
start_runner() {
  SIMCTL_CHILD_DYLD_FRAMEWORK_PATH="$libraries/Library/Frameworks:$libraries/Library/PrivateFrameworks" \
    SIMCTL_CHILD_DYLD_LIBRARY_PATH="$libraries/usr/lib" \
    SIMCTL_CHILD_JARVIS_RUNNER_SERVE=1 SIMCTL_CHILD_JARVIS_RUNNER_SAYS="$says" \
    xcrun simctl launch "$udid" "$runner" || failed "the runner did not start"
}

# wait_for WHAT SECONDS COMMAND...: until COMMAND succeeds, or the end.
wait_for() {
  local what="$1" left="$2"
  shift 2
  while ! "$@"; do
    left=$((left - 2))
    [ "$left" -gt 0 ] || failed "did not happen: $what"
    sleep 2
  done
  log "ok: $what"
}

log "libraries inside the runner: $(find "$products/JarvisRunner-Runner.app/Frameworks" -mindepth 1 -maxdepth 1 -exec basename {} \; 2>/dev/null | sort | tr '\n' ' ')"
xcrun simctl terminate "$udid" "$jarvis" >/dev/null 2>&1 || true
xcrun simctl terminate "$udid" "$runner" >/dev/null 2>&1 || true
xcrun simctl install "$udid" "$products/Jarvis.app"
xcrun simctl install "$udid" "$products/JarvisRunner-Runner.app"

# 1. A test runner app that leaves the front (XCTest gives it 30 seconds) and opens Jarvis, on a
# slow machine.
start_runner
proved() { [ "$(proofs)" -ge "$1" ]; }
wait_for "the runner opened Jarvis by itself and Jarvis proved its key" 180 proved 1
first_runner="$(runner_pid)"
first_jarvis="$(jarvis_pid)"
[ -n "$first_jarvis" ] || die "the key was proved, but no Jarvis is running"
xcrun simctl io "$udid" screenshot "$out/1-jarvis.png" >/dev/null 2>&1 || true

# 2. The icon again: the runner's own screen comes to the front, nothing starts over. It would
# start Jarvis again after 8 seconds at most (RunnerHost.answerWait), so both are watched longer.
fronts() { said | grep -c 'JarvisRunner: its screen is in front' || true; }
before="$(fronts)"
start_runner
in_front_again() { [ "$(fronts)" -gt "$before" ]; }
wait_for "the runner's screen came to the front again" 60 in_front_again
for ((second = 1; second <= 12; second++)); do
  [ "$(runner_pid)" = "$first_runner" ] || die "the second start replaced the runner"
  [ "$(jarvis_pid)" = "$first_jarvis" ] || die "the second start restarted Jarvis"
  if [ "$second" -eq 3 ]; then xcrun simctl io "$udid" screenshot "$out/2-runner-screen.png" >/dev/null 2>&1 || true; fi
  sleep 1
done
log "ok: a second start changed nothing"

# 3. Closed and started again. A runner that could keep its key leaves Jarvis as it is; one that
# could not (an unsigned build may have no Keychain) has a new key and starts Jarvis with it.
xcrun simctl terminate "$udid" "$runner"
again=$(( $(proofs) + 1 ))
start_runner
wait_for "Jarvis proved its key to the runner that was started again" 180 proved "$again"
[ "$(runner_pid)" != "$first_runner" ] || die "the runner did not end"
if [ "$(jarvis_pid)" = "$first_jarvis" ]; then
  log "ok: the runner kept its key and left Jarvis as it was"
else
  log "ok: the runner has no Keychain here; Jarvis was started again with the new key"
fi

said > "$out/runner-log.txt" || true
cat "$out/runner-log.txt" >&2
# On a Mac, XCTest writes every launch with its environment, and so the key, into the result of a
# test run. Whether a runner on its own writes it into the system's log is only counted here.
recorded="$(xcrun simctl spawn "$udid" log show --start "$started" --info --debug --style compact 2>/dev/null | grep -c JARVIS_RUNNER_KEY || true)"
log "launches with the key in the system's log: $recorded"
xcrun simctl terminate "$udid" "$runner" >/dev/null 2>&1 || true
xcrun simctl terminate "$udid" "$jarvis" >/dev/null 2>&1 || true
log "done; pictures and the runner's log are in $out"
