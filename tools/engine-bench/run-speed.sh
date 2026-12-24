#!/usr/bin/env bash
# run-speed.sh OUT MODEL MODELS: replays the same recorded steps of Jarvis's tasks on each engine
# with 1, 2 and 4 threads, one engine after the other for each number of threads.
# Needs: BIN (folder with jarvis-sim and the llama-servers), PYTHON (with litert-lm-api).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out=$1 model=$2 models=$3
mkdir -p "$out/cache"
"$BIN/jarvis-sim" grammar > "$out/action.gbnf"
"$BIN/jarvis-sim" eval builtin --grammar --json > "$out/scripted.jsonl"
"$PYTHON" "$here/steps.py" "$out/scripted.jsonl" "${STEPS:-8}" > "$out/steps.jsonl"
field() { "$PYTHON" -c 'import json,sys; v=json.load(open(sys.argv[1]))
for k in sys.argv[2:]: v=v[k]
print(v)' "$here/models.json" "$@"; }
replay() {
  local engine=$1 name=$2 server=$3 file
  file="$models/$(basename "$(field "$model" "$engine" url)")"
  echo "== $model $name"
  "$PYTHON" "$here/serve.py" --engine "$engine" --model "$file" --template "$(field "$model" template)" \
    --grammar "$out/action.gbnf" --log "$out/${model}__${name}.steps.jsonl" --cache "$out/cache" \
    --llama-server "$BIN/$server" --threads "$threads" --replay "$out/steps.jsonl" 2>&1 | cut -c1-220
}
for threads in 2 4 1; do
  replay litert "litert__$threads" llama-server
  replay llama "llama__$threads" llama-server
  replay llama "llama-kleidi__$threads" llama-server-kleidi
done
