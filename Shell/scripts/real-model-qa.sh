#!/usr/bin/env bash
# Real tasks in real iOS apps with a real local model, on the iPhone Simulator. Used by CI
# (.github/workflows/real-model.yml) and on a Mac. The results are in docs/REAL-TASKS.md.
#
#   scripts/real-model-qa.sh [--only-testing ID]... [--rounds N] [--video] [--skip-bootstrap]
#                            [--device NAME] [--out DIR] [--model NAME] [--backend cpu|metal|auto]
#                            [--measure-only]
#
#   --only-testing ID   run only this test (repeatable); default: the class RealModelAgentTests
#   --rounds N          run the tests N times, each round with its own result (default 1)
#   --video             record a film of every test (costs processor time the model then lacks)
#   --skip-bootstrap    reuse the Rust core built before
#   --device NAME       simulator device to use instead of sim-qa.sh's pick
#   --out DIR           artifact directory (default: Shell/build/real-model)
#   --model NAME        qwen3.5-4b (default) or qwen3.5-2b, see `model_facts`
#   --backend B         where the model runs: cpu, metal, or auto (default): both are timed on
#                       this machine beside the booted simulator, and the faster one is used
#   --measure-only      stop after that measurement: no build, no tests
#
# Steps: llama-server (Homebrew), the model file (its SHA-256 checked every time, kept in
# JARVIS_MODEL_CACHE), build once with sim-qa.sh, let the test process read contacts, calendars,
# reminders and photos, start the server on 127.0.0.1 only and wait until it answers, then
# sim-qa.sh once per round with TEST_RUNNER_JARVIS_MODEL_URL. The server never outlives the
# script. The exit code is that of the last round that failed, or 0.
#
# Written for bash 3.2 (the macOS system bash), like sim-qa.sh.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
shell="$(dirname "$here")"
out="$shell/build/real-model"
cache="${JARVIS_MODEL_CACHE:-$HOME/Library/Caches/jarvis-models}"
port="${JARVIS_MODEL_PORT:-8080}"
url="http://127.0.0.1:$port"
# The app's own context size for a server (JarvisSettings.modelContextTokens' default, and the
# client's): the core keeps every prompt under it.
context=8192
rounds=1
video=0
measure_only=0
backend=auto
model=qwen3.5-4b
only=()
pass=()

die() { echo "real-model-qa: $*" >&2; exit 2; }
log() { echo "real-model-qa: $*" >&2; }
group() { if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::group::$*"; else echo "== $* =="; fi; }
endgroup() { if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::endgroup::"; fi; }

while [ "$#" -gt 0 ]; do
  case "$1" in
    --only-testing) [ "$#" -ge 2 ] || die "--only-testing needs a test identifier"; only+=(--only-testing "$2"); shift 2 ;;
    --rounds) [ "$#" -ge 2 ] || die "--rounds needs a number"; rounds="$2"; shift 2 ;;
    --video) video=1; shift ;;
    --skip-bootstrap) pass+=(--skip-bootstrap); shift ;;
    --device) [ "$#" -ge 2 ] || die "--device needs a name"; pass+=(--device "$2"); shift 2 ;;
    --out) [ "$#" -ge 2 ] || die "--out needs a directory"; out="$2"; shift 2 ;;
    --model) [ "$#" -ge 2 ] || die "--model needs a name"; model="$2"; shift 2 ;;
    --backend) [ "$#" -ge 2 ] || die "--backend needs cpu, metal or auto"; backend="$2"; shift 2 ;;
    --measure-only) measure_only=1; shift ;;
    -h|--help) sed -n '2,27p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
done
case "$rounds" in ''|*[!0-9]*|0) die "--rounds takes a whole number from 1, not '$rounds'" ;; esac
case "$backend" in cpu|metal|auto) ;; *) die "--backend takes cpu, metal or auto, not '$backend'" ;; esac
[ "${#only[@]}" -gt 0 ] || only=(--only-testing JarvisUITests/RealModelAgentTests)

# repository, revision, file, bytes, SHA-256. The revision pins the file, the hash proves it.
model_facts() {
  case "$1" in
    qwen3.5-4b) echo "unsloth/Qwen3.5-4B-GGUF e87f176479d0855a907a41277aca2f8ee7a09523 Qwen3.5-4B-Q4_K_M.gguf 2740937888 00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4" ;;
    qwen3.5-2b) echo "unsloth/Qwen3.5-2B-GGUF f6d5376be1edb4d416d56da11e5397a961aca8ae Qwen3.5-2B-Q4_K_M.gguf 1280835840 aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223" ;;
    *) return 1 ;;
  esac
}
facts="$(model_facts "$model")" || die "unknown model '$model' (see --help)"
read -r repo revision file bytes sha <<<"$facts"

[ "$(uname -s)" = "Darwin" ] || die "macOS only (needs Xcode and the iOS Simulator)"
command -v python3 >/dev/null 2>&1 || die "python3 not found (xcode-select --install)"
mkdir -p "$out" "$cache"

# ---------------------------------------------------------------- 1. llama-server
group "llama-server"
if ! command -v llama-server >/dev/null 2>&1; then
  command -v brew >/dev/null 2>&1 || die "neither llama-server nor Homebrew is installed (https://brew.sh)"
  brew install llama.cpp
fi
llama-server --version 2>&1 | tee "$out/llama-version.txt"
llama-server --list-devices 2>&1 | tee -a "$out/llama-version.txt" || true
endgroup

# ---------------------------------------------------------------- 2. the model
sha_of() { shasum -a 256 "$1" | cut -d' ' -f1; }
fetch_model() {
  model_path="$cache/$sha.gguf"
  if [ -f "$model_path" ]; then
    if [ "$(sha_of "$model_path")" = "$sha" ]; then log "model $file: kept from before, SHA-256 as expected"; return; fi
    log "the kept model file is damaged; fetching it again"
    rm -f "$model_path"
  fi
  log "fetching $file ($bytes bytes) from huggingface.co"
  # -C - goes on where a cut transfer stopped. A name with .part is never loaded.
  curl --fail --location --silent --show-error --retry 5 --retry-delay 5 --retry-all-errors -C - \
    -o "$model_path.part" "https://huggingface.co/$repo/resolve/$revision/$file"
  local got
  got="$(sha_of "$model_path.part")"
  if [ "$got" != "$sha" ]; then
    rm -f "$model_path.part"
    die "$file has SHA-256 $got, expected $sha: not used"
  fi
  mv "$model_path.part" "$model_path"
  log "model $file: SHA-256 as expected"
}
group "model"
fetch_model
ls -la "$cache"
endgroup

# ---------------------------------------------------------------- 3. the server
server_pid=""
sampler_pid=""
stop_server() {
  [ -n "$server_pid" ] || return 0
  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" 2>/dev/null || true
  server_pid=""
}
finish() {
  stop_server
  if [ -n "$sampler_pid" ]; then kill "$sampler_pid" 2>/dev/null || true; fi
}
trap finish EXIT

# start_server cpu|metal LOGFILE. 127.0.0.1 only; one slot, so every request finds the evaluated
# system prompt; no thinking: the reply is one JSON object, and a thought before it is lost time.
# --cache-ram 0: by default the server keeps up to 8 GB of old prompts; with it the process grew
# to 7.4 GB in five requests, without it to 3.3 GB (Linux, 1.2.0). The system prompt is still
# reused: the slot's own checkpoints do that, and four are enough for one conversation.
start_server() {
  local where=(--device none --gpu-layers 0)
  if [ "$1" = metal ]; then where=(--gpu-layers 999); fi
  llama-server --model "$model_path" --alias "$model" --host 127.0.0.1 --port "$port" \
    --ctx-size "$context" --parallel 1 --cache-ram 0 --ctx-checkpoints 4 \
    --reasoning off --no-ui --offline "${where[@]}" > "$2" 2>&1 &
  server_pid=$!
  local waited=0
  # Reading 2.7 GB from a cold disk and the warm-up run take most of this; 180 s is generous.
  while [ "$waited" -lt 180 ]; do
    if ! kill -0 "$server_pid" 2>/dev/null; then
      server_pid=""
      log "llama-server ($1) ended while starting; the end of its log:"
      tail -n 30 "$2" >&2
      return 1
    fi
    if curl --silent --max-time 2 "$url/health" 2>/dev/null | grep -q '"ok"'; then
      log "llama-server ($1) answers at $url after ${waited} s"
      return 0
    fi
    sleep 1
    waited=$((waited + 1))
  done
  log "llama-server ($1) did not answer within 180 s"
  stop_server
  return 1
}

# ---------------------------------------------------------------- 4. build, boot
if [ "$measure_only" -eq 0 ]; then
  "$here/sim-qa.sh" --build-only --out "$out/build" ${pass[@]+"${pass[@]}"}
  udid="$(cut -d'|' -f3 "$out/build/device.txt")"
else
  # Any iPhone does for the measurement: what counts is that one runs beside the model.
  udid="$(xcrun simctl list devices available | sed -n 's/^ *iPhone.*(\([0-9A-F-]\{36\}\)).*/\1/p' | tail -n 1)"
  [ -n "$udid" ] || die "no iPhone simulator is installed"
  xcrun simctl bootstatus "$udid" -b
fi

# ---------------------------------------------------------------- 5. measure
# What a step costs on this machine beside a booted simulator with an app open, and the memory
# that leaves. The requests are as long as real ones (real-model-host.py).
group "machine: simulator and model at once"
xcrun simctl launch "$udid" com.apple.Preferences >/dev/null 2>&1 || true
python3 -I "$here/real-model-host.py" machine | tee "$out/machine-before.txt"
if [ "$backend" = auto ]; then kinds="cpu metal"; else kinds="$backend"; fi
: > "$out/measure.txt"
for kind in $kinds; do
  if start_server "$kind" "$out/llama-measure-$kind.log"; then
    python3 -I "$here/real-model-host.py" measure "$url" "$kind" "$server_pid" | tee -a "$out/measure.txt" || log "the measurement on $kind did not finish"
  else
    echo "$kind: the server did not start" | tee -a "$out/measure.txt"
  fi
  stop_server
done
if [ "$backend" = auto ]; then
  backend="$(sed -n 's/^\([a-z]*\): typical step \([0-9.]*\) s.*/\2 \1/p' "$out/measure.txt" | sort -n | head -n 1 | cut -d' ' -f2)"
  [ -n "$backend" ] || die "the model could not be run on this machine, see $out/measure.txt and the llama-measure logs"
fi
log "the model runs on: $backend"
endgroup
if [ "$measure_only" -eq 1 ]; then exit 0; fi

# ---------------------------------------------------------------- 6. let the tests read iOS
# The tests judge a task by what iOS holds (contacts, calendars, reminders, photos), read with
# Apple's own frameworks from the test process. Permission is given to that process only, never
# to Jarvis. A usage text must be in its Info.plist or iOS ends the process.
group "what the test process may read"
products="$shell/build/DerivedData/Build/Products"
runner_app="$(find "$products" -maxdepth 2 -name 'JarvisUITests-Runner.app' -type d | head -n 1)"
[ -n "$runner_app" ] || die "no JarvisUITests-Runner.app under $products"
runner_id="$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$runner_app/Info.plist")"
for key in NSContactsUsageDescription NSCalendarsFullAccessUsageDescription NSRemindersFullAccessUsageDescription NSPhotoLibraryUsageDescription; do
  /usr/libexec/PlistBuddy -c "Print :$key" "$runner_app/Info.plist" >/dev/null 2>&1 \
    || /usr/libexec/PlistBuddy -c "Add :$key string The tests read what a task left behind." "$runner_app/Info.plist"
done
plutil -p "$runner_app/Info.plist" | tee "$out/runner-info.txt" | grep -E "Usage|Transport|Arbitrary|Identifier" || true
xcrun simctl install "$udid" "$runner_app"
for service in contacts calendar reminders photos; do
  xcrun simctl privacy "$udid" grant "$service" "$runner_id" || log "WARNING: could not grant $service to $runner_id"
done
endgroup

# ---------------------------------------------------------------- 7. the rounds
start_server "$backend" "$out/llama-server.log" || die "llama-server did not start, see $out/llama-server.log"
python3 -I "$here/real-model-host.py" sample "$server_pid" "$out/memory.csv" &
sampler_pid=$!

result=0
round=1
while [ "$round" -le "$rounds" ]; do
  dir="$out/round-$round"
  mkdir -p "$out/video"
  film_pid=""
  if [ "$video" -eq 1 ]; then
    # Follows the test log: one film per test, named after it.
    python3 -I "$here/real-model-host.py" film "$udid" "$dir/xcodebuild-test.log" "$out/video" "$round" &
    film_pid=$!
  fi
  rc=0
  # A step of the 4B model takes from seconds to a minute, a task up to about 25 steps: the
  # time limits are the class's own, not those of the scripted tests.
  TEST_RUNNER_JARVIS_MODEL_URL="$url" TEST_RUNNER_JARVIS_MODEL_NAME="$model" \
    TEST_RUNNER_JARVIS_MODEL_ROUND="$round" \
    "$here/sim-qa.sh" --skip-build --time-limits 900 1800 --out "$dir" "${only[@]}" ${pass[@]+"${pass[@]}"} || rc=$?
  if [ -n "$film_pid" ]; then kill -INT "$film_pid" 2>/dev/null || true; wait "$film_pid" 2>/dev/null || true; fi
  [ "$rc" -eq 0 ] || result="$rc"
  if ! kill -0 "$server_pid" 2>/dev/null; then
    log "llama-server ended during round $round; the end of its log:"
    tail -n 40 "$out/llama-server.log" >&2
    [ "$round" -eq "$rounds" ] || start_server "$backend" "$out/llama-server-$round.log" || break
  fi
  round=$((round + 1))
done

# ---------------------------------------------------------------- 8. the table
group "real tasks"
python3 -I "$here/real-model-host.py" machine | tee "$out/machine-after.txt"
python3 -I "$here/real-model-host.py" table "$out" | tee "$out/real-tasks.md"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then cat "$out/real-tasks.md" >> "$GITHUB_STEP_SUMMARY"; fi
endgroup
exit "$result"
