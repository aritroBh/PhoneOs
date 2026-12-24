#!/usr/bin/env bash
# build-llama.sh COMMIT OUT: llama.cpp's server for this Arm machine, twice.
#   llama-server         with the instructions the app is built with for the iPhone (dotprod,
#                        i8mm, fp16), and nothing this machine has beyond them (SVE)
#   llama-server-kleidi  the same with Arm's KleidiAI kernels
set -euo pipefail
commit=$1 out=$(mkdir -p "$2" && cd "$2" && pwd)
work=$(mktemp -d)
git -C "$work" init -q src
cd "$work/src"
git fetch -q --depth 1 https://github.com/ggml-org/llama.cpp.git "$commit"
git checkout -q FETCH_HEAD
for kind in "" -kleidi; do
  cmake -S . -B "build$kind" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DGGML_NATIVE=OFF -DGGML_CPU_ARM_ARCH=armv8.6-a+dotprod+i8mm+fp16 -DGGML_OPENMP=OFF \
    -DGGML_CPU_KLEIDIAI="$([ -n "$kind" ] && echo ON || echo OFF)" \
    -DLLAMA_CURL=OFF -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_WEBUI=OFF > /dev/null
  cmake --build "build$kind" -j "$(nproc)" --target llama-server > /dev/null
  cp "build$kind/bin/llama-server" "$out/llama-server$kind"
  # Without these instructions the comparison is worthless.
  objdump -d --no-show-raw-insn "$out/llama-server$kind" > "$work/code"
  for i in smmla sdot; do
    n=$(grep -cw "$i" "$work/code" || true)
    echo "llama-server$kind: $n $i"
    [ "$n" -gt 0 ] || exit 1
  done
done
