# Bridge between Rust and Swift, scripts: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| FFI-1 | medium | The core job is cut off by its own 20-minute limit: 19 of the last 31 runs that were not superseded ended as "cancelled", and in 16 of them the Swift smoke test never finished | fixed in `664c958` |
| FFI-2 | medium | `--out DIR` deletes everything that is already in DIR (device-build.sh and sim-qa.sh); gen-swift.sh deletes every .swift and .h file in its output folder | device-build.sh fixed (test: `Shell/scripts/tests/test_device_build.py`); sim-qa.sh and gen-swift.sh reported |
| FFI-3 | low | gen-swift.sh stops at once under the bash 3.2 that macOS ships, so the required smoke test cannot run on a Mac | reported |
| FFI-4 | low | bootstrap.sh leaves the library of the other mode in place: the README's Mac commands test an old Rust core, or on a fresh clone lead back to the script that was just run | reported |
| FFI-5 | low | With the target directory set in cargo's configuration, the static half of the smoke test passes against an old library | reported |

## FFI-1. The core job is cut off by its own 20-minute limit: 19 of the last 31 runs that were not superseded ended as "cancelled", and in 16 of them the Swift smoke test never finished

`.github/workflows/core.yml:22`, medium

**Scenario.** 1. 73bfcb5 is pushed (core run #333, 2026-12-24). The job restores the cache from 20:09:56 to 20:11:01.
2. The step Test runs from 20:11:24 to 20:26:15 (14 min 51 s) and passes.
3. Performance budgets runs from 20:26:33 to 20:29:18 and passes.
4. The Swift smoke test starts at 20:29:18, compiles, and is cut off at 20:29:54, before its first check.
Second example, run #335 (32ecb51): Test 20:25:47 to 20:40:44, budgets started 20:41:03 and cut off 20:43:37, smoke test skipped.

**What happens.** The run gets the annotation "The job has exceeded the maximum execution time of 20m0s" and the conclusion `cancelled`. That is the same word a superseded run gets, and no step is marked as failed. A regression in the performance budgets, in the exported Swift API or in the release library is therefore not reported for that commit. The step that saves the cache is skipped as well, so after a change of Cargo.lock the next run starts cold again.

Counts from the GitHub API on 2026-12-24, 20:50 UTC, for runs #291 to #337 (since 27 November): 10 success, 2 failure, 19 cut off at 20 minutes, 16 cancelled earlier because a newer push replaced them. Of the 19: budgets cut and smoke test skipped in 9, smoke test cut in 7, everything passed and only the cache step cut in 3. The successful runs needed 14.5 to 19.4 minutes, so the limit has no reserve.

**What should happen.** Every pushed commit gets success or failure from all steps. core.yml:10-11 says so ("every pushed commit gets its own answer"), and CONTRIBUTING.md tells people to read `.conclusion`. The smoke test matters most here: it is the only CI step that runs the exported API from Swift against the release build (LTO, panic=unwind) with the deliberate panics.

**Proposed fix.** core.yml:22: raise `timeout-minutes` to about 45. Alternative: move "Performance budgets" and "Swift smoke test" into a second job with its own limit.

**Test.** A small check with `gh api repos/<owner>/<repo>/actions/workflows/core.yml/runs`: no finished run may be `cancelled` with a duration of 20 minutes or more. It finds 19 today.

**Trace.** core.yml:22 sets the limit for the whole job. Steps in order: Test :44-45, budgets :50-59 (up to three attempts), smoke test :60-67; all share the one limit.

Cut runs, read step by step from the API:
- budgets cut, smoke skipped: #335 32ecb51, #322 ae681b1, #319 a9f6038, #318 db809fb, #316 e18c482, #315 a9bb7f5, #313 728bcb7, #311 7eafcef, #309 e709399
- smoke test cut: #333 73bfcb5, #332 a376d7a, #326 4bfd0aa, #306 384eb5c, #304 037f216, #300 559d5ab, #291 1844de3
- only the cache step cut: #301 ffa1c8b, #297 df0dbba, #296 3fddbd6

The annotation text was read on several of them (#332, #326, #322, #301 and #335). The limit is still 20 on the branch at 94efd61, and nothing in docs/ or CONTRIBUTING.md mentions it.

## FFI-2. `--out DIR` deletes everything that is already in DIR (device-build.sh and sim-qa.sh); gen-swift.sh deletes every .swift and .h file in its output folder

`Shell/scripts/device-build.sh:42`, medium

**Scenario.** 1. On the Mac, ~/Downloads holds thesis.txt and photos/a.jpg.
2. The owner wants the two .ipa files there and follows the help text ("--out DIR  where the .ipa files and logs go"): `Shell/scripts/device-build.sh --out ~/Downloads`.
3. The script runs `rm -rf ~/Downloads`, creates the folder again and only then starts the build.

The same happens with `Shell/scripts/sim-qa.sh --out ~/Desktop` ("artifact directory"). `core/jarvis-ffi/scripts/gen-swift.sh ~/MyApp/Sources` removes MyApp.swift and Bridge.h from that folder.

**What happens.** The whole folder is gone, not moved to the Trash, even when the build then fails. There is no question, no check, and no word about it in the help text.

**What should happen.** A script that is told where to put its results replaces only its own files. build-xcframework.sh:132 already does it that way: it removes only `JarvisCore.xcframework` from its output folder.

**Proposed fix.** device-build.sh:42: replace `rm -rf "$out"` with `rm -f "$out/Jarvis-unsigned.ipa" "$out/JarvisRunner-unsigned.ipa" "$out/jarvis.log" "$out/runner.log"`.
sim-qa.sh:72: delete the folder only when it is the default or was made by an earlier run (for example, it contains a marker file the script writes); otherwise refuse a folder that is not empty.
gen-swift.sh:50: `rm -f` only JarvisCore.swift, JarvisCoreFFI.h and JarvisCoreFFI.modulemap.

**Test.** With stubs for uname, xcodebuild, xcodegen and xcrun: put a file into DIR, run each script with `--out DIR` (gen-swift.sh with DIR as its argument), and assert that the file is still there. It fails for all three today.

**Trace.** device-build.sh:28 `out="$2"`, :42 `rm -rf "$out"`, :43 `mkdir -p`, first build at :74. sim-qa.sh:45 `qa="$2"`, :72 `rm -rf "$qa"`. gen-swift.sh:17 `out="${1:-...}"`, :50 `rm -f "$out"/*.swift "$out"/*.h "$out"/*.modulemap`. No condition stands between the argument and the deletion.

Run in a scratch copy with the unchanged scripts and stubbed Apple tools:
- device-build.sh, before: thesis.txt, photos/a.jpg; after: only jarvis.log, exit 2 (the stub build failed)
- sim-qa.sh, before: tax.pdf; after: nothing, exit 2
- gen-swift.sh, before: Bridge.h, MyApp.swift; after: only the three generated files, exit 0

On the branch at 94efd61 the lines are still there (device-build.sh:48, sim-qa.sh:99, gen-swift.sh:50). CI passes only folders of its own, so it never shows this.

## FFI-3. gen-swift.sh stops at once under the bash 3.2 that macOS ships, so the required smoke test cannot run on a Mac

`core/jarvis-ffi/scripts/gen-swift.sh:40`, low

**Scenario.** 1. A Mac without a newer bash: `/usr/bin/env bash` is 3.2.57.
2. Run the gate that CONTRIBUTING.md lists: `JARVIS_SMOKE_STATIC=1 jarvis-ffi/scripts/swift-smoke.sh`.
3. swift-smoke.sh:32 calls gen-swift.sh with the default debug profile, which leaves `profile_flag` empty.

**What happens.** `gen-swift.sh: line 40: profile_flag[@]: unbound variable`, exit 1. Nothing is built or tested. Under `set -u`, bash 3.2 treats expanding an empty array as an error.

**What should happen.** The script runs; swift-smoke.sh:4 says "Works on Linux and macOS".

**Proposed fix.** gen-swift.sh:40: `cargo build -p jarvis-ffi --lib --bin uniffi-bindgen ${profile_flag[@]+"${profile_flag[@]}"} ${feature_flag[@]+"${feature_flag[@]}"} >&2`. bootstrap.sh:100 already uses this form, and sim-qa.sh:19-20 explains it.

**Test.** Run gen-swift.sh under bash 3.2 with a stub cargo (on the Mac runner: `/bin/bash core/jarvis-ffi/scripts/gen-swift.sh`) and assert that cargo is reached.

**Trace.** gen-swift.sh:12 `set -euo pipefail`, :22 `debug) profile_flag=()`, :26 `feature_flag=()`, :40 plain `"${profile_flag[@]}" "${feature_flag[@]}"`.

Built bash 3.2.57 in scratch and ran the unchanged scripts:
- gen-swift.sh alone, and as swift-smoke.sh calls it with JARVIS_FFI_FEATURES=panic-hooks: the message above, exit 1
- the whole swift-smoke.sh with 3.2 as `env bash`: the same, exit 1
- bash 5.2.21: passes
- 3.2 with the fixed line: passes

No Mac job in .github/workflows runs this script, so CI does not show it.

## FFI-4. bootstrap.sh leaves the library of the other mode in place: the README's Mac commands test an old Rust core, or on a fresh clone lead back to the script that was just run

`Shell/scripts/bootstrap.sh:57`, low

**Scenario.** Old library, on a Mac:
1. `JARVIS_LINK=host scripts/bootstrap.sh` builds the host library from core revision 1.
2. The behaviour of the core changes, but no exported signature does (revision 2).
3. The README's Mac section (Shell/README.md:105-106): `scripts/bootstrap.sh`, then `JARVIS_LINK=host swift test`.

Fresh clone: only step 3.

Other direction: after an xcframework build, run `JARVIS_LINK=host scripts/bootstrap.sh` at a newer revision, then build the app from Xcode or with `device-build.sh --skip-bootstrap`.

**What happens.** Old library: bootstrap.sh exits 0 and installs the revision 2 bindings, but Generated/lib/libjarvis_core_ffi.a is still revision 1, and `swift test` links that one. The tests answer for code that is no longer there. UniFFI's checksums stop this only when a signature changed.

Fresh clone: Generated/lib does not exist, so Package.swift chooses the stand-in with `#error("... run Shell/scripts/bootstrap.sh")`, the script that has just succeeded.

Other direction: the old xcframework stays beside newer bindings, and the app is built with it.

**What should happen.** After either mode, no library of another build is left that Package.swift or the app project would link. The README's commands work on a fresh clone.

**Proposed fix.** bootstrap.sh, after line 74: `rm -rf "$gen/JarvisCoreFFI" "$gen/lib"`. After line 119: `rm -rf "$shell/Frameworks/JarvisCoreFFI.xcframework"`. Package.swift and device-build.sh:39-40 then say that the library is missing instead of linking an old one.

Shell/README.md:106 and :118-119: use `swift test` without JARVIS_LINK. The text "The xcframework has iOS slices only" is out of date; the build has a macOS slice.

**Test.** With stubs for uname and cargo and a stub build-xcframework.sh that write the core revision into their output: run both modes one after the other at different revisions, and assert that every library left behind has the revision of JarvisCore.swift.

**Trace.** bootstrap.sh:57-74 (xcframework mode) writes only Frameworks/ and JarvisCore.swift; :75-119 (host mode) writes only Generated/ and JarvisCore.swift. Package.swift:30 selects by JARVIS_LINK, :38-44 checks only that the files exist, :56-66 links Generated/lib. build-xcframework.sh:16-17, 107 and 136 build the macOS slice.

Stub run with the unchanged bootstrap.sh:
- fresh clone, README command: exit 0, host library missing
- host mode at rev1, then the README command at rev2: exit 0, host library rev1, xcframework rev2, JarvisCore.swift rev2
- host mode at rev3: exit 0, host library rev3, xcframework rev2, JarvisCore.swift rev3

With the two added lines the stale library is gone in each case. Not run on a real Mac; the README marks that section as untested. CI is not affected, because ios.yml runs bootstrap.sh and host-test.sh without JARVIS_LINK.

## FFI-5. With the target directory set in cargo's configuration, the static half of the smoke test passes against an old library

`core/jarvis-ffi/scripts/swift-smoke.sh:77`, low

**Scenario.** 1. `~/.cargo/config.toml` contains `[build] target-dir = "/fast/target"` (or CARGO_BUILD_TARGET_DIR is set). CARGO_TARGET_DIR is not set.
2. core/target is left over from the time before that setting.
3. The core changes, and `JARVIS_SMOKE_STATIC=1 jarvis-ffi/scripts/swift-smoke.sh` is run.

**What happens.** The dynamic half tests the new library. The static half builds the new library into /fast/target, but then copies core/target/release/libjarvis_core_ffi.a, generates bindings from it, and passes: exit 0 for old code. Without a left-over core/target it stops with "cp: cannot stat", exit 1.

**What should happen.** The static half tests the library that was built a moment earlier.

**Proposed fix.** swift-smoke.sh:77: when CARGO_TARGET_DIR is not set, take the directory from `cargo metadata --format-version 1 --no-deps`, as gen-swift.sh:42-44, bootstrap.sh:82-87 and build-xcframework.sh:66-71 do.

**Test.** With stub cargo and swiftc, a configured target directory and an old core/target: assert that the static half reports the new core revision. It reports the old one today.

**Trace.** swift-smoke.sh:73-75 builds with cargo, which follows its own configuration. :77 `target="${CARGO_TARGET_DIR:-$core/target}"` does not. :78 copies the library from there, :79 takes the bindgen from there, and :80-91 generates, links and runs with them.

Stub run in scratch:
- left-over core/target: dynamic half "core rev NEW", static half "smoke ran against: core rev OLD -> PASS", exit 0
- no core/target: dynamic half passes, then the `cp` error, exit 1

CI does not set a target directory, so it is not affected.

## Suspicions that turned out to be handled

- Conversions: all fields and variants compared, by reading and by script; none is swapped or lost.
- Every variant of the core's voice events, hub effects, client messages, viewer requests, viewer updates and replay actions exists on the FFI side.
- A runner text event turns into a plain one only in the direction that the tests use (convert.rs:1148).
- Defaults of the exported records: maxLockedWaitMs and maxPlanAgeMs equal the core's; byPhone, selfContained, exact, remote permissions, watchScreen, agentBundleIds and driveOwnApp default to the strict side; phoneOnly has no default.
- The permissive defaults (treeCut, deviceLocked, the origin flags of a task) are filled explicitly at the one Swift place that builds each record.
- Panics: every exported call that does work runs inside the guard, the release profile unwinds, and a panicking object is poisoned or restored.
- Locks: there are no callback interfaces, and the lock order is the same everywhere (run, workflows, skills; viewer, hub).
- Hub effects are not dropped: renaming ticks after the change and returns both sets of effects, and closing a connection ticks first.
- JarvisWorkflowRun.finish() before a start returns cancelled, Cancel is accepted in every state, and the clock only moves forward.
- NaN and infinite scrub positions and clocks are handled in the replay code.
- Trees deeper than the limit are cut and flagged; locked and hidden screens are dropped before any text for a device is built.
- Home Screen widget text in the text sent to devices (convert.rs:2865) is already covered by VIEW-2 in docs/reviews/2026-12-24/viewer.md.
- last_observation_issue is never cleared by a clean screen, but SessionDriver shows a note only when the text changes.
- Runner channel: `expect` is dropped only for launch, open URL and wait, which have none in the core.
- Switching cargo features between bootstrap and the smoke test does not leave a stale library: cargo links the right one into place each time (tested).
- swift build does not notice a new static library alone, but bootstrap.sh rewrites JarvisCore.swift every time, and that relinks (tested).
- The Linux jobs only warn when Swift is missing, but Swift is on the runner and the logs show the tests and the smoke test running (166 passed, twice, on 625c66f).
- The smoke test program exits 1 when any check fails, and pipelines into tail fail under pipefail.
- host-test.sh and sim-qa.sh return the exit code of the test run; a failed export does not hide it, and artifacts are uploaded with `if: always()`.
- ios.yml shards: all named probe classes exist, and a renamed class would run in the app shard instead of nowhere.
- ios.yml and ios-build.yml: the finished runs stay below their job limits.
- ios-build.yml has no check whether the run will do anything before it cancels an older one; that matters only for a private repository, and this one is public.
- Path filters: no core test reads files outside core/, and no Swift test reads files outside Shell/.
- The simulator eval and the benchmark exit non-zero on a failure, and the budgets step fails after three failed attempts.
- The core cache cannot hide a change: a fresh checkout gives the sources new times, so the workspace crates are rebuilt.
