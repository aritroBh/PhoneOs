#!/usr/bin/env bash
# run-tasks.sh OUT MODEL ENGINE VARIANT FILE -- arguments of serve.py: every built-in task of
# jarvis-sim with one model, one engine and one setting of the sampler.
# Needs: BIN (folder with jarvis-sim and llama-server), PYTHON (with litert-lm-api).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out=$1 model=$2 engine=$3 variant=$4 file=$5
shift 6
name="$out/${model}__${engine}__${variant}"
mkdir -p "$out" "$out/cache"
"$BIN/jarvis-sim" grammar > "$out/action.gbnf"
template="$("$PYTHON" -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]]["template"])' "$here/models.json" "$model")"
"$PYTHON" "$here/serve.py" --engine "$engine" --model "$file" --template "$template" --grammar "$out/action.gbnf" \
  --log "$name.steps.jsonl" --cache "$out/cache" --llama-server "$BIN/llama-server" "$@" > "$name.server.log" 2>&1 &
server=$!
trap 'kill $server 2>/dev/null; pkill -P $server 2>/dev/null || true' EXIT
for _ in $(seq 600); do
  curl -s -o /dev/null http://127.0.0.1:8100/ && break
  kill -0 $server 2>/dev/null || { tail -30 "$name.server.log" "$name.steps.jsonl.llama.log" 2>/dev/null; exit 1; }
  sleep 0.5
done
"$BIN/jarvis-sim" eval builtin ${FILTER:+--filter "$FILTER"} --json --model-url http://127.0.0.1:8100/v1 --model "$model" --grammar \
  --context-tokens 4096 --timeout 1200 > "$name.eval.jsonl"
