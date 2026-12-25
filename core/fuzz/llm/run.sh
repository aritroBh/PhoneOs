#!/usr/bin/env bash
# Runs the targets of the model engine for a number of seconds each, llama.cpp and the Rust
# around it compiled with the address and the undefined-behaviour sanitizer.
#
#   core/fuzz/llm/run.sh [SECONDS] [TARGET...]       default: 60 seconds, every target
#
#   JARVIS_LLM_MODELS=DIR   where the test models are, or are fetched to (50 MB)
#
# Needs clang, cmake and libclang. The first build takes some minutes.
set -euo pipefail
cd "$(dirname "$0")"

export JARVIS_LLM_MODELS="${JARVIS_LLM_MODELS:-$PWD/target/models}"

# The C++ code gets libFuzzer's coverage too, or the fuzzer would see only the Rust around
# it. Given to llama.cpp's own build alone: libFuzzer must not watch itself. `vptr` and
# `function` need C++ type information that Rust's runtime does not link. `enum` stops at
# every unknown type number in a header, which the reader's own `default:` then refuses.
flags="-fsanitize=address,undefined,fuzzer-no-link -fno-sanitize=vptr,function,enum"
flags="$flags -fno-sanitize-recover=undefined -fno-omit-frame-pointer -g1 -fPIC"
export CC=clang CXX=clang++ CMAKE_C_FLAGS="$flags" CMAKE_CXX_FLAGS="$flags"

python3 -I models.py "$JARVIS_LLM_MODELS" corpus
FUZZ_DIR="$PWD" SANITIZER=address LIMITS="-timeout=60 -rss_limit_mb=4096" ../run.sh "$@"
