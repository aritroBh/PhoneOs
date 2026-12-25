#!/usr/bin/env bash
# Real tasks in real iOS apps with a real local model, on the iPhone Simulator. Used by CI
# (.github/workflows/real-model.yml) and on a Mac. The results are in docs/REAL-TASKS.md.
#
#   scripts/real-model-qa.sh [prepare | run] [options]
#
#   prepare   get llama-server and the model, build the tests once, time a step of the model on
#             this machine beside the booted simulator, let the test process read what iOS holds
#   run       start the model's server, run the tests, stop the server, print the results; as
#             often as wanted after one `prepare`, each time with another --name
#   (neither) both, one after the other
#
#   --part NAME         `prepare` in parts, in this order: get (llama-server and the model), build
#                       (the tests, and what they may read), open (every app of the tasks once, so
#                       that none asks its first questions during one), measure (what a step costs
#                       here; may be left out)
#   --only-testing ID   run only this test (repeatable), e.g. testReadAPage, or with its class:
#                       RealModelProductTests/testAChangeFromAskToHistory, the whole product with
#                       the task typed into Jarvis; default: all of RealModelAgentTests
#   --rounds N          run the tests N times (default 1)
#   --minutes N         start no further task after N minutes; what is left is named in the results
#   --until SECONDS     the same with a time: seconds since 1970 (for two runs that share one limit)
#   --name NAME         name of this run in the results (default: tasks)
#   --video             record a film of every test (costs processor time the model then lacks)
#   --model NAME        qwen3.5-4b (default) or qwen3.5-2b, see `model_facts`
#   --backend B         where the model runs: cpu-N (N threads), metal, or auto (default): the
#                       fastest that `prepare` measured, else on every processor but one
#   --measure-only      `prepare` without the build: only what the machine does with the model
#   --skip-bootstrap    reuse the Rust core built before
#   --device NAME       simulator device to use instead of sim-qa.sh's pick
#   --out DIR           artifact directory (default: Shell/build/real-model)
#
# llama-server is the one in the PATH (brew install llama.cpp) when there is one. Otherwise it is
# a pinned one: on Apple silicon the project's release file, checked by its SHA-256; on Intel,
# where neither the project nor Homebrew has a ready one, built from the pinned commit. The model
# file's SHA-256 is checked every time. Both are kept in JARVIS_MODEL_CACHE.
#
# The server listens on 127.0.0.1 only and never outlives the script. The exit code is that of
# the last round that failed, or 0. Written for bash 3.2 (the macOS system bash).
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
do_prepare=1
do_run=1
rounds=1
minutes=0
until=0
name=tasks
video=0
measure_only=0
part=all
backend=auto
model=qwen3.5-4b
only=()
pass=()

die() { echo "real-model-qa: $*" >&2; exit 2; }
log() { echo "real-model-qa: $*" >&2; }
group() { if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::group::$*"; else echo "== $* =="; fi; }
endgroup() { if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::endgroup::"; fi; }
whole() { case "$2" in ''|*[!0-9]*) die "$1 takes a whole number, not '$2'" ;; esac; }

case "${1:-}" in
  prepare) do_run=0; shift ;;
  run) do_prepare=0; shift ;;
esac
while [ "$#" -gt 0 ]; do
  case "$1" in
    --only-testing) [ "$#" -ge 2 ] || die "--only-testing needs a test"
                    case "$2" in
                      */*) only+=(--only-testing "JarvisUITests/${2#JarvisUITests/}") ;;
                      *) only+=(--only-testing "JarvisUITests/RealModelAgentTests/$2") ;;
                    esac
                    shift 2 ;;
    --rounds) [ "$#" -ge 2 ] || die "--rounds needs a number"; whole --rounds "$2"; rounds="$2"; shift 2 ;;
    --minutes) [ "$#" -ge 2 ] || die "--minutes needs a number"; whole --minutes "$2"; minutes="$2"; shift 2 ;;
    --until) [ "$#" -ge 2 ] || die "--until needs a number of seconds"; whole --until "$2"; until="$2"; shift 2 ;;
    --name) [ "$#" -ge 2 ] || die "--name needs a name"; name="$2"; shift 2 ;;
    --video) video=1; shift ;;
    --skip-bootstrap) pass+=(--skip-bootstrap); shift ;;
    --device) [ "$#" -ge 2 ] || die "--device needs a name"; pass+=(--device "$2"); shift 2 ;;
    --out) [ "$#" -ge 2 ] || die "--out needs a directory"; out="$2"; shift 2 ;;
    --model) [ "$#" -ge 2 ] || die "--model needs a name"; model="$2"; shift 2 ;;
    --backend) [ "$#" -ge 2 ] || die "--backend needs cpu-N, metal or auto"; backend="$2"; shift 2 ;;
    --measure-only) measure_only=1; do_run=0; shift ;;
    --part) [ "$#" -ge 2 ] || die "--part needs get, build, open or measure"; part="$2"; do_run=0; shift 2 ;;
    -h|--help) awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
done
case "$part" in all|get|build|open|measure) ;; *) die "--part takes get, build, open or measure, not '$part'" ;; esac
case "$backend" in cpu-[1-9]|cpu-[1-9][0-9]|metal|auto) ;; *) die "--backend takes cpu-N, metal or auto, not '$backend'" ;; esac
case "$name" in ''|*[!a-z0-9-]*) die "--name takes small letters, digits and hyphens, not '$name'" ;; esac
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
model_path="$cache/$sha.gguf"

[ "$(uname -s)" = "Darwin" ] || die "macOS only (needs Xcode and the iOS Simulator)"
command -v python3 >/dev/null 2>&1 || die "python3 not found (xcode-select --install)"
mkdir -p "$out" "$cache"
sha_of() { shasum -a 256 "$1" | cut -d' ' -f1; }

# ---------------------------------------------------------------- llama-server
# Apple silicon: the file and its hash as GitHub's release page gives them (24 December 2026).
release=b13705
release_sha=c22fa36c7808c080f6a859d7e4d532b1fa032f364b22249d04e04ff60c015d71
# Intel: 1.2.0, the commit Homebrew's formula pins. A commit id proves its content.
commit=7b923e60af99239b876f33c192b736623ab573cf

# The model never gets every processor: the simulator needs one, and all threads of the model wait
# for the slowest. With all four of the Intel Mac a prompt was read at 2 tokens per second, and the
# first reply was not there after 10 minutes (run 51680391342).
cores="$(sysctl -n hw.ncpu)"

# The path of the pinned server; nothing while it is not there.
pinned_server() {
  if [ "$(uname -m)" = arm64 ]; then
    if [ -d "$cache/llama-$release" ]; then find "$cache/llama-$release" -name llama-server -type f; fi
  elif [ -x "$cache/llama-server-$commit-x86_64" ]; then
    echo "$cache/llama-server-$commit-x86_64"
  fi
}

get_server() {
  local work="$out/llama-server-build"
  if [ "$(uname -m)" = arm64 ]; then
    local archive="llama-$release-bin-macos-arm64.tar.gz"
    curl --fail --location --silent --show-error --retry 5 -o "$cache/$archive" \
      "https://github.com/ggml-org/llama.cpp/releases/download/$release/$archive"
    [ "$(sha_of "$cache/$archive")" = "$release_sha" ] || { rm -f "$cache/$archive"; die "$archive has another SHA-256 than expected: not used"; }
    mkdir -p "$cache/llama-$release"
    tar -xzf "$cache/$archive" -C "$cache/llama-$release"
    rm -f "$cache/$archive"
    return
  fi
  # Only the server, linked into one file, for the processors macOS 26 runs on (all have AVX2).
  # Without BLAS: ggml's own code for quantized weights does the whole prompt.
  log "building llama-server from commit $commit"
  mkdir -p "$work/source"
  git -C "$work/source" init -q
  git -C "$work/source" fetch -q --depth 1 https://github.com/ggml-org/llama.cpp.git "$commit"
  git -C "$work/source" -c advice.detachedHead=false checkout -q FETCH_HEAD
  [ "$(git -C "$work/source" rev-parse HEAD)" = "$commit" ] || die "the source of llama.cpp is not commit $commit"
  cmake -S "$work/source" -B "$work/build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DGGML_NATIVE=OFF -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON \
    -DGGML_METAL=OFF -DGGML_BLAS=OFF -DGGML_OPENMP=OFF -DLLAMA_OPENSSL=OFF \
    -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_APP=OFF \
    -DLLAMA_BUILD_UI=OFF -DLLAMA_USE_PREBUILT_UI=OFF > "$out/llama-server-configure.log"
  cmake --build "$work/build" --target llama-server --parallel "$(sysctl -n hw.ncpu)" > "$out/llama-server-build.log" 2>&1 \
    || { tail -n 40 "$out/llama-server-build.log" >&2; die "llama-server did not build"; }
  cp "$work/build/bin/llama-server" "$cache/llama-server-$commit-x86_64"
}

server_program="$(command -v llama-server || true)"
[ -n "$server_program" ] || server_program="$(pinned_server)"
if [ -z "$server_program" ]; then
  [ "$do_prepare" -eq 1 ] || die "there is no llama-server yet: start with prepare"
  group "llama-server"
  get_server
  server_program="$(pinned_server)"
  [ -n "$server_program" ] || die "llama-server was not where it was expected under $cache"
  endgroup
fi
log "llama-server: $server_program"
"$server_program" --version 2>&1 | tee "$out/llama-version.txt"

# ---------------------------------------------------------------- the model
if [ -f "$model_path" ] && [ "$(sha_of "$model_path")" != "$sha" ]; then
  log "the kept model file is damaged; fetching it again"
  rm -f "$model_path"
fi
if [ ! -f "$model_path" ]; then
  [ "$do_prepare" -eq 1 ] || die "the model $file is not there yet: start with prepare"
  log "fetching $file ($bytes bytes) from huggingface.co"
  # -C - goes on where a cut transfer stopped. A name with .part is never loaded.
  curl --fail --location --silent --show-error --retry 5 --retry-delay 5 --retry-all-errors -C - \
    -o "$model_path.part" "https://huggingface.co/$repo/resolve/$revision/$file"
  got="$(sha_of "$model_path.part")"
  if [ "$got" != "$sha" ]; then
    rm -f "$model_path.part"
    die "$file has SHA-256 $got, expected $sha: not used"
  fi
  mv "$model_path.part" "$model_path"
fi
log "model: $file, SHA-256 as expected"

# ---------------------------------------------------------------- the server
server_pid=""
sampler_pid=""
stop_server() {
  [ -n "$server_pid" ] || return 0
  kill "$server_pid" 2>/dev/null || true
  # In the middle of a long evaluation the server ends only after it. Nothing is lost with it.
  local waited=0
  while [ "$waited" -lt 5 ] && kill -0 "$server_pid" 2>/dev/null; do sleep 1; waited=$((waited + 1)); done
  kill -KILL "$server_pid" 2>/dev/null || true
  wait "$server_pid" 2>/dev/null || true
  server_pid=""
}
finish() {
  stop_server
  if [ -n "$sampler_pid" ]; then kill "$sampler_pid" 2>/dev/null || true; fi
}
trap finish EXIT

# start_server KIND LOGFILE; KIND is cpu-N (N threads) or metal. 127.0.0.1 only; one slot, so every
# request finds the evaluated system prompt; no thinking: the reply is one JSON object, and a
# thought before it is lost time.
# --cache-ram 0: by default the server keeps up to 8 GB of old prompts; with it the process grew
# to 7.4 GB in five requests, without it to 3.3 GB (Linux, 1.2.0). The system prompt is still
# reused: the slot's own checkpoints do that, and four are enough for one conversation.
start_server() {
  local where=(--gpu-layers 999)
  if [ "$1" != metal ]; then
    where=(--threads "${1#cpu-}" --threads-batch "${1#cpu-}")
    if [ "$(uname -m)" = arm64 ]; then where+=(--device none); fi
  fi
  "$server_program" --model "$model_path" --alias "$model" --host 127.0.0.1 --port "$port" \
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
    if grep -q '"ok"' <<<"$(curl --silent --max-time 2 "$url/health" 2>/dev/null)"; then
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

# ---------------------------------------------------------------- prepare
if [ "$do_prepare" -eq 1 ] && [ "$measure_only" -eq 0 ] && { [ "$part" = all ] || [ "$part" = build ]; }; then
  "$here/sim-qa.sh" --build-only --out "$out/build" ${pass[@]+"${pass[@]}"}
  udid="$(cut -d'|' -f3 "$out/build/device.txt")"
  git -C "$here" log -1 --format='commit %H of %ci' 2>/dev/null | tee "$out/tested.txt" || true

  # The tests judge a task by what iOS holds (contacts, calendars, reminders), read with Apple's
  # own frameworks from the test process. Permission is given to that process only, never to
  # Jarvis. A usage text must be in its Info.plist or iOS ends the process.
  group "what the test process may read"
  products="$shell/build/DerivedData/Build/Products"
  runner_app="$(find "$products" -maxdepth 2 -name 'JarvisUITests-Runner.app' -type d | head -n 1)"
  [ -n "$runner_app" ] || die "no JarvisUITests-Runner.app under $products"
  runner_id="$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$runner_app/Info.plist")"
  for key in NSContactsUsageDescription NSCalendarsFullAccessUsageDescription NSRemindersFullAccessUsageDescription; do
    /usr/libexec/PlistBuddy -c "Print :$key" "$runner_app/Info.plist" >/dev/null 2>&1 \
      || /usr/libexec/PlistBuddy -c "Add :$key string The tests read what a task left behind." "$runner_app/Info.plist"
  done
  plutil -p "$runner_app/Info.plist" | tee "$out/runner-info.txt" | grep -E "Usage|Transport|Arbitrary|Identifier" || true
  xcrun simctl install "$udid" "$runner_app"
  for service in contacts calendar reminders; do
    xcrun simctl privacy "$udid" grant "$service" "$runner_id" || log "WARNING: could not grant $service to $runner_id"
  done
  endgroup
fi

if [ "$do_prepare" -eq 1 ] && [ "$measure_only" -eq 0 ] && { [ "$part" = all ] || [ "$part" = open ]; }; then
  [ -f "$out/build/device.txt" ] || die "nothing is built yet: --part build comes first"
  udid="$(cut -d'|' -f3 "$out/build/device.txt")"

  # On a new simulator Calendar and Reminders ask for permissions and show welcome pages, some of
  # them over the Home Screen before the next task begins; no owner's phone does that any more
  # (run 51685546007: 5 of 12 failures). simctl grants what it can; the test presses the rest
  # away. The apps of the tasks, and those the model opened by mistake.
  group "the apps' first questions"
  installed="$(xcrun simctl listapps "$udid")"
  apps=""
  for app in com.apple.Preferences com.apple.mobilesafari com.apple.MobileAddressBook com.apple.mobilecal \
             com.apple.reminders com.apple.MobileSMS com.apple.mobilenotes; do
    case "$installed" in *"\"$app\" ="*) ;; *) log "not on this simulator: $app"; continue ;; esac
    apps="$apps $app"
    for service in contacts calendar reminders location photos; do
      xcrun simctl privacy "$udid" grant "$service" "$app" || log "WARNING: could not grant $service to $app"
    done
  done
  endgroup
  TEST_RUNNER_JARVIS_FIRST_APPS="${apps# }" "$here/sim-qa.sh" --skip-build --no-diagnostics --time-limits 900 1800 \
    --out "$out/open" --only-testing JarvisUITests/RealModelFirstOpening ${pass[@]+"${pass[@]}"} \
    || log "WARNING: an app still asks, see $out/open/summary.md; a task that an alert keeps from beginning says so itself"
fi

if [ "$do_prepare" -eq 1 ] && { [ "$part" = all ] || [ "$part" = measure ]; }; then
  if [ "$measure_only" -eq 0 ]; then
    [ -f "$out/build/device.txt" ] || die "nothing is built yet: --part build comes first"
    udid="$(cut -d'|' -f3 "$out/build/device.txt")"
  else
    # Any iPhone does for the measurement: what counts is that one runs beside the model.
    udid="$(xcrun simctl list devices available | sed -n 's/^ *iPhone.*(\([0-9A-F-]\{36\}\)).*/\1/p' | tail -n 1)"
    [ -n "$udid" ] || die "no iPhone simulator is installed"
    xcrun simctl bootstatus "$udid" -b
  fi

  # What a step costs on this machine beside a booted simulator with an app open, and the memory
  # that leaves. The requests are as long as real ones (real-model-host.py).
  group "machine: simulator and model at once"
  xcrun simctl launch "$udid" com.apple.Preferences >/dev/null 2>&1 || true
  python3 -I "$here/real-model-host.py" machine | tee "$out/machine.txt"
  kinds="$backend"
  if [ "$backend" = auto ]; then
    kinds="cpu-$((cores - 1))"
    if [ "$cores" -gt 3 ]; then kinds="cpu-$((cores / 2)) $kinds"; fi
    if [ "$(uname -m)" = arm64 ]; then kinds="$kinds metal"; fi
  fi
  : > "$out/measure.txt"
  for kind in $kinds; do
    if start_server "$kind" "$out/llama-measure-$kind.log"; then
      python3 -I "$here/real-model-host.py" measure "$url" "$kind" "$server_pid" | tee -a "$out/measure.txt" || log "the measurement on $kind did not finish"
    else
      echo "$kind: the server did not start" | tee -a "$out/measure.txt"
    fi
    stop_server
  done
  backend="$(sed -n 's/^\([a-z0-9-]*\): typical step \([0-9.]*\) s.*/\2 \1/p' "$out/measure.txt" | sort -n | head -n 1 | cut -d' ' -f2)"
  [ -n "$backend" ] || die "the model could not be run on this machine, see $out/measure.txt and the llama-measure logs"
  log "the model runs on: $backend"
  echo "$backend" > "$out/backend.txt"
  endgroup
fi
[ "$do_run" -eq 1 ] || exit 0

# ---------------------------------------------------------------- run
[ -f "$out/build/device.txt" ] || die "nothing is built yet: start with prepare"
udid="$(cut -d'|' -f3 "$out/build/device.txt")"
if [ "$backend" = auto ]; then
  if [ -f "$out/backend.txt" ]; then backend="$(cat "$out/backend.txt")"; else backend="cpu-$((cores - 1))"; fi
fi
log "the model runs on: $backend"
start_server "$backend" "$out/llama-server-$name.log" || die "llama-server did not start, see $out/llama-server-$name.log"
python3 -I "$here/real-model-host.py" sample "$server_pid" "$out/memory-$name.csv" &
sampler_pid=$!
if [ "$minutes" -gt 0 ]; then until=$(( $(date +%s) + minutes * 60 )); fi

result=0
round=1
while [ "$round" -le "$rounds" ]; do
  dir="$out/$name-$round"
  film_pid=""
  if [ "$video" -eq 1 ]; then
    # Follows the test log: one film per test, named after it.
    mkdir -p "$out/video"
    python3 -I "$here/real-model-host.py" film "$udid" "$dir/xcodebuild-test.log" "$out/video" "$name-$round" &
    film_pid=$!
  fi
  rc=0
  # A step of the model takes from seconds to a minute, a task up to about 25 steps: the time
  # limits are the class's own, not those of the scripted tests. The longest is that of the model
  # inside Jarvis: its download and a task at half speed (65 minutes).
  TEST_RUNNER_JARVIS_MODEL_URL="$url" TEST_RUNNER_JARVIS_MODEL_NAME="$model" TEST_RUNNER_JARVIS_MODEL_UNTIL="$until" \
    "$here/sim-qa.sh" --skip-build --no-diagnostics --time-limits 900 4200 --out "$dir" "${only[@]}" ${pass[@]+"${pass[@]}"} || rc=$?
  if [ -n "$film_pid" ]; then kill -INT "$film_pid" 2>/dev/null || true; wait "$film_pid" 2>/dev/null || true; fi
  [ "$rc" -eq 0 ] || result="$rc"
  if ! kill -0 "$server_pid" 2>/dev/null; then
    log "llama-server ended during round $round; the end of its log:"
    tail -n 40 "$out/llama-server-$name.log" >&2
    [ "$round" -eq "$rounds" ] || start_server "$backend" "$out/llama-server-$name-$round.log" || break
  fi
  if [ "$until" -gt 0 ] && [ "$(date +%s)" -ge "$until" ]; then break; fi
  round=$((round + 1))
done

group "machine afterwards"
python3 -I "$here/real-model-host.py" machine | tee "$out/machine-after-$name.txt"
endgroup
python3 -I "$here/real-model-host.py" table "$out" "$name" | tee "$out/$name.md"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then cat "$out/$name.md" >> "$GITHUB_STEP_SUMMARY"; fi
exit "$result"
