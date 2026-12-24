# Bridge and scripts: second reader, 2026-12-24

Somebody who did not write `ffi-scripts.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `ffi-scripts.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| FFI-6 | low | SwiftPM goes on reporting "bindings are missing" after bootstrap.sh has succeeded | fixed in `8f18463` |
| FFI-7 | low | bootstrap.sh and gen-swift.sh take an old library for a new one when cargo builds for a default target | fixed in `8f18463` |

**FFI-6.** Shell/Package.swift:38-44 and :68-72 (low): SwiftPM goes on reporting "bindings are missing" after bootstrap.sh has succeeded. It caches the evaluated manifest by its text and the environment, not by the files the manifest looks at. Run with the real Package.swift, Swift 6.2 on Linux and a small stand-in library: (1) on a new checkout, scripts/host-test.sh or swift build gives the error "run Shell/scripts/bootstrap.sh"; (2) bootstrap.sh is run and succeeds; (3) the same command in the same shell gives the same error, exit 1. Deleting .build does not help, and in a mini package neither did swift package clean, swift package reset or touching the manifest. swift package purge-cache helps, and so does any changed environment variable. CI is not affected, because it runs bootstrap first on a fresh machine. Fix, tested: in the else branch call fatalError("JarvisCore bindings are missing: run Shell/scripts/bootstrap.sh, then build again.") instead of adding the stand-in target. SwiftPM shows that text and does not cache a failed evaluation, so the same command builds after bootstrap. Sources/JarvisCoreMissing and Shell/README.md:80-82 change with it. Not checked in Xcode.

**FFI-7.** Shell/scripts/bootstrap.sh:95 and :103, core/jarvis-ffi/scripts/gen-swift.sh:47 (low): "the file exists" is taken for "it was just built". Scenario, run with real cargo, a tiny crate and the unchanged scripts: core/target holds an earlier build, and cargo's configuration names a default build target ([build] target in ~/.cargo/config.toml, or CARGO_BUILD_TARGET). cargo then writes to target/<triple>/, the scripts find the old files in target/<profile>/ and exit 0. bootstrap.sh installed the library and bindings of core 002 although the core was at 003; gen-swift.sh produced the bindings of 003 at 004. The Swift tests then answer for old code. build-xcframework.sh:116 has the same check for the generator (by reading only). Fix, tested in bootstrap.sh and gen-swift.sh: rm -f the expected output before each cargo call. The script then stops with "was not built", exit 1, and when nothing has changed cargo puts the file back without compiling, exit 0.

## The findings in `ffi-scripts.md`

**FFI-1. The core job is cut off by its own 20-minute limit: 19 of the last 31 runs that were not superseded ended as "cancelled", and in 16 of them the Swift smoke test never finished** confirmed, medium.

Recounted from the GitHub API, step by step. Runs #291 to #337 give the reported numbers: 10 success, 2 failure, 19 cut off (9 in the budgets, 7 in the smoke test, 3 only in the cache step), 16 superseded. Of the next nine runs (#338 to #346), five more were cut. I read the annotation "exceeded the maximum execution time of 20m0s" on #333, #335, #344 and #301.

For the budgets it is worse than reported. A regression only shows after three failed attempts of 105 to 134 s each. In the ten cut runs I measured, the step began between minute 16.8 and 19.4. Where an attempt completed (#338, #333, #332, #326), three would have ended at about minute 24, so a real regression would read `cancelled`. None of the 17 cut logs I read contains a failed attempt, so I found no sign of a regression hidden so far.

Two corrections:
- The next run does not start cold: restore-keys (core.yml:39) brings back an older cache.
- The exported Swift API is still tested against the release library: shell.yml does that in 3 to 7 minutes for the same commits. What is lost is the budgets and the deliberate-panic checks.

Nothing reaches the owner directly. It is medium because the main check gave no answer for most commits, under the same word as a superseded run.

Fix: Already fixed on the branch, so raising the limit to 45 is not needed. 664c958 splits the job into `test` and `release` (20 minutes each), runs the tests lightly optimised and uses a small cache. The first four runs that finished (#358, #364, #365, #366) succeeded, with 5.5 to 8 minutes per job.

The expectation "every pushed commit gets its own answer" no longer applies there: f47d435 deliberately runs one at a time and replaces waiting runs, and CONTRIBUTING.md:50 on the branch says so.

**FFI-2. `--out DIR` deletes everything that is already in DIR (device-build.sh and sim-qa.sh); gen-swift.sh deletes every .swift and .h file in its output folder** confirmed, medium.

Ran the unchanged scripts with my own stubs for the Apple tools:
- device-build.sh --out on a folder with thesis.txt and photos/a.jpg: both gone, only jarvis.log left, exit 2 because the stub build failed.
- sim-qa.sh --out: folder empty, exit 1.
- gen-swift.sh DIR: MyApp.swift and Bridge.h gone, exit 0.

Nothing stands between the argument and the deletion, and the help text does not mention it. The loss cannot be undone, but it needs someone who passes a folder that already has content. The defaults are safe.

I listed every deletion in all scripts, here and on the branch. The others hit only files or folders the script made itself, so there is no further relative. Not run on a real Mac.

Fix: device-build.sh is fixed on the branch (e5584d6 removes only its own .ipa files and logs). Two places are still open there.

sim-qa.sh (line 72 here, 99 on the branch): a list of names is not enough, because the script writes general names (attachments, diagnostics, summary.md). Put this before the deletion:
`if [ "$qa" != "$shell/build/qa" ] && [ -e "$qa" ] && [ ! -e "$qa/.made-by-sim-qa" ] && [ -n "$(ls -A "$qa")" ]; then die "$qa holds files this script did not make; name a new or an empty folder"; fi`
and after mkdir: `: > "$qa/.made-by-sim-qa"`.
Tested under bash 3.2.57: a folder with other files is refused and kept; a new folder, an empty one, an earlier result folder and the default folder work as before. No caller fills the folder first (ios27.yml:100, 120, 158; real-model-qa.sh:172, 246). Results made before the fix in other folders carry no marker, so the script refuses those until they are deleted by hand.

gen-swift.sh:50: `rm -f "$out/JarvisCore.swift" "$out/JarvisCoreFFI.h" "$out/JarvisCoreFFI.modulemap"`. Tested: the foreign files stay and the three generated files are written.

**FFI-3. gen-swift.sh stops at once under the bash 3.2 that macOS ships, so the required smoke test cannot run on a Mac** confirmed, low.

Ran the unchanged scripts under a real bash 3.2.57: `line 40: profile_flag[@]: unbound variable`, exit 1 before cargo is reached. This happens both for gen-swift.sh alone and as swift-smoke.sh calls it. bash 5.2.21 passes, and so does 3.2 with the release profile plus a feature, because then neither array is empty.

It affects a Mac without a newer bash first in PATH. The script stops loudly, so nothing wrong is reported as good. No other script expands a possibly empty array this way. Whether the rest of the smoke test runs on a real Mac is not tested.

Fix: As proposed, in gen-swift.sh:40: `cargo build -p jarvis-ffi --lib --bin uniffi-bindgen ${profile_flag[@]+"${profile_flag[@]}"} ${feature_flag[@]+"${feature_flag[@]}"} >&2`. With it, the whole swift-smoke.sh passes both halves under bash 3.2.57 with stubbed cargo and swiftc. Still open on the branch.

**FFI-4. bootstrap.sh leaves the library of the other mode in place: the README's Mac commands test an old Rust core, or on a fresh clone lead back to the script that was just run** confirmed, low.

Ran the unchanged bootstrap.sh with stubs that write the core revision into their output:
- Fresh clone, README command: exit 0, no host library.
- Host mode at rev1, then the README command at rev2: host library rev1, xcframework and bindings rev2.
- xcframework at rev1, then host mode at rev2: xcframework rev1, host library and bindings rev2.

Package.swift:38-44 checks only that the files exist, so nothing notices the mismatch. It takes JARVIS_LINK=host on a Mac to get there. The normal ways to build the app rebuild the xcframework, and CI runs host-test.sh on Macs without JARVIS_LINK. The README's Mac section is simply out of date. Not run on a real Mac.

Fix: The two proposed lines work; tested, the old library is gone in both directions. After bootstrap.sh:74: `rm -rf "$gen/JarvisCoreFFI" "$gen/lib"`. After :119: `rm -rf "$shell/Frameworks/JarvisCoreFFI.xcframework"`. Correct Shell/README.md:106 and :118-119 as well (`swift test` without JARVIS_LINK; the xcframework has a macOS slice).

Fix the manifest cache (first entry under missed) in the same change. These lines make "library missing" a more common state, and SwiftPM can go on reporting it after the right command was run.

**FFI-5. With the target directory set in cargo's configuration, the static half of the smoke test passes against an old library** confirmed, low.

Real cargo follows the setting: with CARGO_BUILD_TARGET_DIR set, `cargo metadata` prints the configured folder. I then ran the unchanged swift-smoke.sh with stubbed cargo and swiftc:
- With a left-over core/target: the dynamic half tests the new library, the static half reports "core rev OLD", PASS, exit 0.
- Without a left-over folder: `cp: cannot stat`, exit 1.
- Nothing configured, as in CI: both halves test the new library.

Fix: swift-smoke.sh:77: take `target` from `cargo metadata --format-version 1 --no-deps`, which also reports CARGO_TARGET_DIR. Tested: both halves then test the new library.

Also set it before the build and run `rm -f "$target/release/libjarvis_core_ffi.a"` before `cargo rustc`, so that a left-over file never passes for a fresh build. I tested that second part in bootstrap.sh and gen-swift.sh, not in this script. Still open on the branch.
