#!/usr/bin/env bash
# Builds JarvisCore.xcframework (static libraries for iOS device, iOS simulator and macOS,
# with the C header and module map) plus the generated JarvisCore.swift. macOS with Xcode only.
#
#   scripts/build-xcframework.sh [OUT_DIR]
#
# OUT_DIR defaults to ../../build relative to core/jarvis-ffi (the repository's build/).
# Result:
#   OUT_DIR/JarvisCore.xcframework/   three slices; each has Headers/{JarvisCoreFFI.h,module.modulemap}
#   OUT_DIR/JarvisCore.swift          add to the app target (it does `import JarvisCoreFFI`)
#
# Slices (`xcodebuild -create-xcframework` takes exactly one -library per platform variant,
# so architectures of one variant are lipo'd together first):
#   ios-arm64               aarch64-apple-ios                      required
#   ios-arm64(_x86_64)-simulator  aarch64-apple-ios-sim [+ x86_64-apple-ios]   arm64 required
#   macos-arm64(_x86_64)    aarch64-apple-darwin [+ x86_64-apple-darwin]       arm64 required
# The macOS slice is what lets `swift test` link the Rust core on the Mac host.
#
# Environment:
#   IPHONEOS_DEPLOYMENT_TARGET  minimum iOS version for the Rust objects (default 16.0)
#   MACOSX_DEPLOYMENT_TARGET    minimum macOS version for the Rust objects (default 15.0,
#                               the Shell package's platform)
#   CARGO_TARGET_DIR            honoured, like bootstrap.sh
#   JARVIS_LLM                  1 (default): the iOS slices can run a language model
#                               (llama.cpp, C++: the app links libc++, see Shell/Package.swift).
#                               0 (default with JARVIS_SIMULATOR_ONLY=1): without it;
#                               LocalModel.open then throws NotBuiltIn. The macOS slice never
#                               has it: `swift test` runs no model, and it would be one more
#                               llama.cpp build of several minutes.
#   JARVIS_DEVICE_ONLY=1        only the iPhone: one Rust build instead of up to five, and one
#                               Rust target to install. For whoever only wants Jarvis on a phone
#                               (Shell/scripts/install-on-iphone.sh, device-build.sh). The result
#                               serves neither a simulator nor `swift test` on the Mac.
#   JARVIS_SIMULATOR_ONLY=1     only the simulator of this Mac's own processor: one Rust build
#                               instead of up to five, for a run that does nothing but simulator
#                               tests (about 3 minutes each on a 4-core Intel Mac). The result
#                               serves neither an iPhone nor `swift test` on the Mac.
#
# Every Mac workflow runs this script. On Linux only its steps can be tried one by one
# (Shell/scripts/tests/test_build_scripts.py, with stand-ins for Apple's tools).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
crate="$(dirname "$here")"
core="$(dirname "$crate")"
out_arg="${1:-$crate/../../build}"

die() { echo "build-xcframework: $*" >&2; exit 1; }
log() { echo "build-xcframework: $*" >&2; }

[ "$(uname -s)" = "Darwin" ] || die "macOS only (needs xcodebuild and the Apple SDKs); on Linux use scripts/gen-swift.sh / scripts/swift-smoke.sh"
command -v xcodebuild >/dev/null 2>&1 || die "xcodebuild not found; install Xcode and run: sudo xcode-select -s /Applications/Xcode.app"
command -v lipo >/dev/null 2>&1 || die "lipo not found (Xcode command line tools)"
command -v rustup >/dev/null 2>&1 || die "rustup not found"
command -v cargo >/dev/null 2>&1 || die "cargo not found"

cd "$core"
installed="$(rustup target list --installed)"
need_target() {
  grep -qx "$1" <<<"$installed" || die "Rust target $1 missing; run: rustup target add $1"
}
slices=(ios-arm64 ios-sim macos)
if [ "${JARVIS_DEVICE_ONLY:-0}" = 1 ]; then
  [ "${JARVIS_SIMULATOR_ONLY:-0}" != 1 ] || die "JARVIS_DEVICE_ONLY and JARVIS_SIMULATOR_ONLY leave nothing to build"
  slices=(ios-arm64)
  need_target aarch64-apple-ios
  log "JARVIS_DEVICE_ONLY=1: only aarch64-apple-ios"
elif [ "${JARVIS_SIMULATOR_ONLY:-0}" = 1 ]; then
  slices=(ios-sim)
  if [ "$(uname -m)" = x86_64 ]; then sim_targets=(x86_64-apple-ios); else sim_targets=(aarch64-apple-ios-sim); fi
  need_target "${sim_targets[0]}"
  log "JARVIS_SIMULATOR_ONLY=1: only ${sim_targets[0]}"
else
  need_target aarch64-apple-ios
  need_target aarch64-apple-ios-sim
  need_target aarch64-apple-darwin
  sim_targets=(aarch64-apple-ios-sim)
  mac_targets=(aarch64-apple-darwin)
  if grep -qx x86_64-apple-ios <<<"$installed"; then
    sim_targets+=(x86_64-apple-ios)
  else
    log "x86_64-apple-ios not installed; simulator slice is arm64 only (rustup target add x86_64-apple-ios for Intel Macs)"
  fi
  if grep -qx x86_64-apple-darwin <<<"$installed"; then
    mac_targets+=(x86_64-apple-darwin)
  else
    log "x86_64-apple-darwin not installed; macOS slice is arm64 only"
  fi
fi

mkdir -p "$out_arg"
out="$(cd "$out_arg" && pwd)"
target_dir="${CARGO_TARGET_DIR:-}"
if [ -z "$target_dir" ]; then
  target_dir="$(cargo metadata --format-version 1 --no-deps \
    | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
fi
target_dir="${target_dir:-$core/target}"
work="$target_dir/xcframework"
rm -rf "$work"
mkdir -p "$work"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-16.0}"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-15.0}"

# llama.cpp is built by CMake inside cargo's build; these are its options.
if [ "${JARVIS_SIMULATOR_ONLY:-0}" = 1 ]; then llm="${JARVIS_LLM:-0}"; else llm="${JARVIS_LLM:-1}"; fi
# llama.cpp takes its instructions from the compiler's target, which is the oldest iPhone of
# the deployment target. Without the 8-bit dot product (sdot) and matrix product (smmla)
# replies are slower, and so are prompts wherever Accelerate is not used. A15 and newer have
# both; on an older iPhone LocalModel.open throws Unsupported. For the phone only: the
# compiler gives the simulator what every Apple silicon Mac has, and smmla would crash on an
# M1.
phone_arch="armv8.6-a+dotprod+i8mm+fp16"
unset GGML_CPU_ARM_ARCH
case "$llm" in
  0) log "JARVIS_LLM=0: the library cannot run a language model" ;;
  1)
    command -v cmake >/dev/null 2>&1 || die "cmake not found (needed for llama.cpp; brew install cmake, or JARVIS_LLM=0)"
    # The processor only: iOS refuses GPU work from an app in the background, and that is
    # where Jarvis runs while it drives another app.
    export GGML_METAL=OFF
    # Apple's Accelerate reads prompts 4 to 9 times faster than llama.cpp's own code (the app
    # links it, Shell/Package.swift), and the memory of a closed model has to leave the app's
    # count. The file says why it takes a file for both.
    export CMAKE_PROJECT_INCLUDE="$core/jarvis-llm/cmake/jarvis.cmake"
    [ -f "$CMAKE_PROJECT_INCLUDE" ] || die "$CMAKE_PROJECT_INCLUDE is missing"
    # Arm's own kernels are a download of their own and slower for this kind of file
    # (docs/research/iphone/cpu-speed.md).
    export GGML_CPU_KLEIDIAI=OFF
    command -v xcrun >/dev/null 2>&1 || die "xcrun not found (Xcode command line tools)"
    # bindgen reads llama.cpp's headers with the libclang of the Xcode in use.
    clang_lib="$(xcode-select -p)/Toolchains/XcodeDefault.xctoolchain/usr/lib"
    if [ -z "${LIBCLANG_PATH:-}" ] && [ -f "$clang_lib/libclang.dylib" ]; then
      export LIBCLANG_PATH="$clang_lib"
    fi
    ;;
  *) die "JARVIS_LLM must be 0 or 1, got '$llm'" ;;
esac

# 1. Static libraries. `cargo rustc --crate-type staticlib` builds ONLY the staticlib: with
#    the manifest's `lib` (rlib) output alongside, rustc skips LTO for the staticlib
#    (measured on Linux: 34 MB without LTO vs 9.9 MB with). `--no-default-features` keeps
#    the bindings generator (feature `cli`) out of the library.
lib_path() { echo "$target_dir/$1/release/libjarvis_core_ffi.a"; }
# Throws an earlier build of llama.cpp for target $1 away when it had other options than now
# ($2: the one only some targets have). cargo does build it again when an option changes, but
# then CMake is not configured again and keeps the options of the first time; CI keeps build
# folders from run to run.
drop_other_options() {
  local cache option
  for cache in "$target_dir/$1"/release/build/llama-cpp-sys-2*/out/build/CMakeCache.txt \
    "$target_dir/$1"/release/build/llama-cpp-sys-2*/*/out/build/CMakeCache.txt; do
    [ -f "$cache" ] || continue
    for option in GGML_BLAS=ON JARVIS_VM_ALLOCATE=ON GGML_METAL=OFF GGML_CPU_KLEIDIAI=OFF \
      "${2:-GGML_CPU_ARM_ARCH=}"; do
      if [ "$(sed -n "s/^${option%%=*}:[A-Z]*=//p" "$cache")" != "${option#*=}" ]; then
        log "$1: llama.cpp was built without $option before; building it again"
        cargo clean --release --target "$1" -p llama-cpp-sys-2 >&2
        return
      fi
    done
  done
}
build_lib() {
  local features=() options=()
  if [ "$llm" = 1 ]; then
    case "$1" in *-apple-ios*) features=(--features jarvis-llm/llama) ;; esac
    if [ "$1" = aarch64-apple-ios ]; then options=(GGML_CPU_ARM_ARCH="$phone_arch"); fi
    drop_other_options "$1" "${options[0]-}"
  fi
  log "${options[*]-} cargo rustc --target $1 ${features[*]-}"
  env ${options[@]+"${options[@]}"} \
    cargo rustc -p jarvis-ffi --lib --release --no-default-features ${features[@]+"${features[@]}"} \
    --target "$1" --crate-type staticlib >&2
  [ -f "$(lib_path "$1")" ] || die "$(lib_path "$1") was not built"
  if [ ${#features[@]} -gt 0 ]; then log_options "$1"; fi
  log "$1: $(du -h "$(lib_path "$1")" | cut -f1 | tr -d ' ')"
}

# Combines the per-architecture libraries of one platform variant into $1/libjarvis_core_ffi.a.
make_slice() {
  local dir="$1"; shift
  local libs=() t
  for t in "$@"; do
    build_lib "$t"
    libs+=("$(lib_path "$t")")
  done
  mkdir -p "$dir"
  if [ "${#libs[@]}" -gt 1 ]; then
    lipo -create "${libs[@]}" -output "$dir/libjarvis_core_ffi.a"
  else
    cp "${libs[0]}" "$dir/libjarvis_core_ffi.a"
  fi
}
# Writes what `nm` lists into $work/symbols.txt. Its exit status says nothing: some members of
# Rust's own library hold bitcode of a newer LLVM than Xcode's, and for them it ends with an error
# after it has listed all the others.
symbols() {
  xcrun nm "$@" > "$work/symbols.txt" 2> "$work/nm-errors.txt" || true
  [ -s "$work/symbols.txt" ] || die "nm lists no symbols: $(tail -n 1 "$work/nm-errors.txt")"
}
# Fails when the phone's library lacks what makes it fast or gives memory back: it would work,
# only slowly, or until some model too many was opened, so nothing else would notice.
check_phone_library() {
  local found
  # Not with --macho: that took nine minutes for this library on an Intel Mac instead of seconds.
  found="$(xcrun llvm-objdump -d --mattr=+dotprod,+i8mm --no-show-raw-insn "$1" \
    | awk '$2 ~ /^sdot/ { sdot++ } $2 ~ /^smmla/ { smmla++ } END { print sdot + 0, smmla + 0 }')"
  log "sdot and smmla instructions in the phone's library: $found"
  case "$found" in
    0\ * | *\ 0) die "the phone's library was built without them (wanted: $phone_arch)" ;;
  esac
  # Accelerate's name for it carries a suffix (new interface, 64-bit sizes).
  symbols -u "$1"
  grep -q cblas_sgemm "$work/symbols.txt" || die "the phone's library does not call Accelerate (cblas_sgemm)"
  # Only llama.cpp's ggml.c calls it, and only as jarvis.cmake corrects it.
  grep -q _vm_deallocate "$work/symbols.txt" ||
    die "the phone's library frees a model's memory in a way iOS 27 goes on counting (no vm_deallocate)"
  symbols "$1"
  if grep -q ggml_backend_metal "$work/symbols.txt"; then
    die "the phone's library has llama.cpp's Metal code: iOS refuses GPU work in the background"
  fi
}
# Logs what CMake decided for target $1: the first thing to look at when a check fails.
log_options() {
  local cache
  for cache in "$target_dir/$1"/release/build/llama-cpp-sys-2*/out/build/CMakeCache.txt \
    "$target_dir/$1"/release/build/llama-cpp-sys-2*/*/out/build/CMakeCache.txt; do
    [ -f "$cache" ] || continue
    log "$1: $(grep -E '^(GGML_(BLAS|BLAS_VENDOR|ACCELERATE|METAL|CPU_KLEIDIAI|CPU_ARM_ARCH)|JARVIS_VM_ALLOCATE|CMAKE_PROJECT_INCLUDE|BLAS_Accelerate_LIBRARY):' "$cache" | sed 's/:[A-Z]*=/=/' | tr '\n' ' ')"
  done
}
for slice in "${slices[@]}"; do
  case "$slice" in
    ios-arm64)
      make_slice "$work/ios-arm64" aarch64-apple-ios
      if [ "$llm" = 1 ]; then check_phone_library "$work/ios-arm64/libjarvis_core_ffi.a"; fi
      ;;
    ios-sim) make_slice "$work/ios-sim" "${sim_targets[@]}" ;;
    macos) make_slice "$work/macos" "${mac_targets[@]}" ;;
  esac
done

# 2. Bindings, generated from the first library (the device's) with the host-built generator. The
#    metadata UniFFI needs survives LTO in the static library (checked on Linux); do NOT
#    strip symbols from the libraries before this step. The output is identical for all
#    targets (checked on Linux: byte-identical Swift for ios and ios-sim).
log "building uniffi-bindgen-swift"
bindgen="$target_dir/debug/uniffi-bindgen-swift"
rm -f "$bindgen" # an old one never passes for the one built now
cargo build -p jarvis-ffi --bin uniffi-bindgen-swift >&2
[ -x "$bindgen" ] || die "$bindgen was not built"
# The header and a plain (non-framework) module map sit at the root of Headers/, which is
# where SwiftPM looks for a binary target's module map. (`--xcframework` would emit
# `framework module`, wrong for library slices.)
headers="$work/include"
mkdir -p "$headers"
lib0="$work/${slices[0]}/libjarvis_core_ffi.a"
"$bindgen" "$lib0" "$work/swift" --swift-sources >&2
"$bindgen" "$lib0" "$headers" --headers >&2
"$bindgen" "$lib0" "$headers" --modulemap \
  --module-name JarvisCoreFFI --modulemap-filename module.modulemap >&2
for f in "$work/swift/JarvisCore.swift" "$headers/JarvisCoreFFI.h" "$headers/module.modulemap"; do
  [ -s "$f" ] || die "bindings step did not produce $f"
done

# 3. The xcframework: one -library/-headers pair per platform variant.
rm -rf "$out/JarvisCore.xcframework"
libraries=()
for slice in "${slices[@]}"; do
  libraries+=(-library "$work/$slice/libjarvis_core_ffi.a" -headers "$headers")
done
xcodebuild -create-xcframework ${libraries[@]+"${libraries[@]}"} -output "$out/JarvisCore.xcframework" >&2
cp "$work/swift/JarvisCore.swift" "$out/JarvisCore.swift"

log "slices in $out/JarvisCore.xcframework:"
find "$out/JarvisCore.xcframework" -mindepth 1 -maxdepth 2 | sort >&2
log "$out/JarvisCore.xcframework"
log "$out/JarvisCore.swift"
