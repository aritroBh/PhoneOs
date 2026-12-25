#!/usr/bin/env bash
# run.sh OUT MODEL WEIGHTS TEMPLATE WAY FLAGS RUN TEMPERATURE SEED [GROUPS]: all of Jarvis's
# tasks with one model, one way to write the prompts and one setting of the sampler, by the app's
# own engine. GROUPS are the native tools the owner has switched on (calendar,reminders): then only
# the everyday tasks run, as "WAY+tools", because the others switch on themselves what they need.
# Needs: BIN (folder with a jarvis-sim built with `--features jarvis-llm/llama`).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out=$1 model=$2 weights=$3 template=$4 way=$5 flags=$6 run=$7 temperature=$8 seed=$9 groups=${10:-}
sets="builtin everyday"
if [ -n "$groups" ]; then
  sets=everyday way="$way+tools" flags="$flags --tools $groups"
fi
mkdir -p "$out"
file="$(python3 "$here/../engine-bench/fetch.py" "$model" "$weights" models)"
for tasks in $sets; do
  name="$out/${model}__${way}__${run}__${tasks}"
  # FLAGS are words.
  # shellcheck disable=SC2086
  /usr/bin/time -o "$name.cpu" -f '%U %S' \
    "$BIN/jarvis-sim" eval "$tasks" --json $flags --model-file "$file" --template "$template" --threads 4 \
    --repack --context-tokens 4096 --temperature "$temperature" --seed "$seed" > "$name.jsonl"
  tail -n 1 "$name.jsonl"
done
