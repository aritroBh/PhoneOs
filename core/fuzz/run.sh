#!/usr/bin/env bash
# Runs every fuzz target (or the ones named) for a number of seconds each and says what
# each of them did. Fails when one of them found something.
#
#   core/fuzz/run.sh [SECONDS] [TARGET...]        default: 60 seconds, every target
#
#   JOBS=4          targets at the same time (default: one per processor)
#   SANITIZER=none  address, thread, leak or none (default none: the core has no unsafe
#                   code, and without a sanitizer several times as many inputs are tried)
#   LIMITS=...      what one input may use; default: 10 seconds and 2 GB (a normal one
#                   takes milliseconds and a few megabytes), so a hang or runaway memory is
#                   a finding like a panic
#   FUZZ_DIR=DIR    another fuzz crate (llm/run.sh sets it)
#
# An input that fails is kept in artifacts/<target>/; the README says how to replay it.
set -euo pipefail
cd "${FUZZ_DIR:-$(dirname "$0")}"

seconds="${1:-60}"
[ $# -gt 0 ] && shift
jobs="${JOBS:-$(getconf _NPROCESSORS_ONLN)}"
sanitizer="${SANITIZER:-none}"
read -ra limits <<<"${LIMITS:--timeout=10 -rss_limit_mb=2048}"
if [ $# -gt 0 ]; then
    targets=("$@")
else
    targets=()
    for f in fuzz_targets/*.rs; do
        targets+=("$(basename "$f" .rs)")
    done
fi

# The repository's own trees, replies and messages, for the targets that read raw bytes.
if [ -f src/bin/seeds.rs ]; then
    cargo run -q --release --no-default-features --features tools --bin seeds
fi

cargo fuzz build --fuzz-dir . --sanitizer "$sanitizer"
triple="$(rustc -vV | sed -n 's/^host: //p')"
logs="$(mktemp -d)"
# Other names than cargo's: a build started meanwhile does not replace a running target.
bins="$logs/bin"
mkdir -p "$bins"
for t in ${targets[@]+"${targets[@]}"}; do
    cp "${CARGO_TARGET_DIR:-target}/$triple/release/$t" "$bins/$t"
done

one() {
    local t="$1" status=0
    mkdir -p "corpus/$t" "artifacts/$t" "seeds/$t"
    "$bins/$t" "corpus/$t" "seeds/$t" \
        -max_total_time="$seconds" ${limits[@]+"${limits[@]}"} -len_control=20 \
        -print_final_stats=1 -artifact_prefix="artifacts/$t/" >"$logs/$t.log" 2>&1 || status=$?
    echo "$status" >"$logs/$t.status"
}

for t in ${targets[@]+"${targets[@]}"}; do
    while [ "$(jobs -rp | wc -l)" -ge "$jobs" ]; do
        wait -n || true
    done
    one "$t" &
done
wait

failed=0
printf '%-14s %12s %10s %8s  %s\n' target executions per_second peak_mb result
for t in ${targets[@]+"${targets[@]}"}; do
    stat() { sed -n "s/^stat::$1: *//p" "$logs/$t.log" | tail -1; }
    runs="$(stat number_of_executed_units)"
    speed="$(stat average_exec_per_sec)"
    peak="$(stat peak_rss_mb)"
    result=ok
    if [ "$(cat "$logs/$t.status")" != 0 ]; then
        failed=1
        result="FAILED $(sed -n 's/.*Test unit written to //p' "$logs/$t.log" | tail -1)"
    fi
    printf '%-14s %12s %10s %8s  %s\n' "$t" "${runs:-?}" "${speed:-?}" "${peak:-?}" "$result"
    if [ "$result" != ok ]; then
        grep -B2 -A12 -m1 -E 'panicked at|ERROR: libFuzzer|SUMMARY' "$logs/$t.log" || tail -20 "$logs/$t.log"
    fi
done
echo "logs: $logs"
exit "$failed"
