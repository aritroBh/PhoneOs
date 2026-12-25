#!/usr/bin/env bash
# run-tasks.sh OUT MODEL ENGINE RUN FILE TEMPERATURE SEED -- arguments of serve.py: Jarvis's tasks
# (ENGINE: litert, litert-guard, litert-fresh or llama; see serve.py for the first three)
# (TASKS: builtin, the default, or everyday) with one model, one engine, one setting of the sampler.
# Needs: BIN (folder with jarvis-sim and llama-server), PYTHON (with litert-lm-api).
# Every prompt is a whole one (--whole-prompts): serve.py takes a system and one user part. The
# app goes on in one conversation instead.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out=$1 model=$2 engine=$3 run=$4 file=$5 temperature=$6 seed=$7
shift 8
name="$out/${model}__${engine}__${run}"
mkdir -p "$out" "$out/cache"
template="$("$PYTHON" -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]]["template"])' "$here/models.json" "$model")"
case $engine in *-guard) set -- --guard "$@" ;; *-fresh) set -- --fresh "$@" ;; esac
"$PYTHON" "$here/serve.py" --engine "${engine%%-*}" --model "$file" --template "$template" \
  --log "$name.steps.jsonl" --cache "$out/cache" --llama-server "$BIN/llama-server" "$@" > "$name.server.log" 2>&1 &
server=$!
trap 'kill $server 2>/dev/null; wait $server 2>/dev/null || true' EXIT
for _ in $(seq 600); do
  curl -s -o /dev/null http://127.0.0.1:8100/ && break
  kill -0 $server 2>/dev/null || { tail -n 30 "$name.server.log" "$name.steps.jsonl.llama.log" 2>/dev/null; exit 1; }
  sleep 0.5
done
"$BIN/jarvis-sim" eval "${TASKS:-builtin}" ${FILTER:+--filter "$FILTER"} --json --gbnf --whole-prompts --temperature "$temperature" --seed "$seed" \
  --model-url http://127.0.0.1:8100/v1 --model "$model" --context-tokens 4096 --timeout 1200 > "$name.eval.jsonl"
