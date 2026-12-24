#!/usr/bin/env bash
# run-speed.sh OUT MODEL MODELS: replays the same recorded steps of Jarvis's tasks on each engine
# with 1, 2 and 4 threads, one engine after the other for each number of threads.
# Needs: BIN (folder with jarvis-sim and the llama-servers), PYTHON (with litert-lm-api).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out=$1 model=$2 models=$3
mkdir -p "$out/cache"
"$PYTHON" "$here/steps.py" "$BIN/jarvis-sim" builtin 8 > "$out/steps.jsonl"
"$PYTHON" "$here/steps.py" "$BIN/jarvis-sim" everyday 6 >> "$out/steps.jsonl"
field() { "$PYTHON" -c 'import json,sys; v=json.load(open(sys.argv[1]))
for k in sys.argv[2:]: v=v[k]
print(v)' "$here/models.json" "$@"; }
# replay NAME ENTRY SERVER -- arguments of serve.py. ENTRY: the file in models.json.
replay() {
  local name=$1 entry=$2 server=$3 file
  shift 4
  file="$models/$(basename "$(field "$model" "$entry" url)")"
  echo "== $model $name, $threads threads"
  "$PYTHON" "$here/serve.py" --engine "${entry%%-*}" --model "$file" --template "$(field "$model" template)" \
    --log "$out/${model}__${name}__$threads.steps.jsonl" --cache "$out/cache" \
    --llama-server "$BIN/$server" --threads "$threads" --replay "$out/steps.jsonl" "$@" 2>&1 | cut -c1-220 || failed="$failed $name/$threads"
}
failed=""
for threads in ${THREADS:-2 4}; do
  case $model in
    qwen*)
      replay litert-guard litert llama-server -- --guard
      replay litert-fresh litert llama-server -- --fresh
      replay llama llama llama-server --
      replay llama-q4_0 llama-q4_0 llama-server --
      replay llama-q4_0-kleidi llama-q4_0 llama-server-kleidi --
      ;;
    *)
      replay litert litert llama-server --
      replay llama llama llama-server --
      replay llama-kleidi llama llama-server-kleidi --
      if [ "$model" = gemma-4-e4b-q4_k_m ]; then
        # Three tokens at a time guessed by the model's own small draft model.
        replay llama-draft llama llama-server -- "--llama-args=-md $models/$(basename "$(field "$model" llama-draft url)") \
          --spec-type draft-mtp -td $threads -tbd $threads --spec-draft-poll 0 --spec-draft-poll-batch 0"
      fi
      ;;
  esac
  # Weights read from the mapped file, without the copy that counts against the app's memory.
  replay llama-mapped llama llama-server -- --llama-args=--no-repack
done
[ -z "$failed" ] || { echo "did not finish:$failed"; exit 1; }
