# The runner that starts by itself, the install script, the package check: attack, 2026-12-24

One attacker went through the landing of the install work (`32ecb51..46bd7fe`) and everything after it up to `7af018f`. **No high finding**: no way for a stranger to read the screen, send a command or get something approved. Tests of the attack: `Shell/Tests/JarvisKitTests/RunnerHostBreakItTests.swift`, `Shell/scripts/tests/test_breakit_*.py`; one named below is a known issue or an expected failure until its fix takes the wrapper off.

| Id | Severity | Finding | State |
|---|---|---|---|
| INST-1 | medium | The key that opens the runner for good is written into XCTest's records on the Mac, and perhaps into the iPhone's log | fixed: the key in a start of Jarvis is good for one handshake and ten minutes; the lasting key comes out of that handshake and leaves neither app (`docs/JARVIS-RUNNER.md`, 4b) |
| INST-2 | medium | A run by Xcode keeps every text Jarvis types and every address it opens in a log the owner is asked to send | fixed in 702d04e |
| INST-3 | medium | Another app can get Jarvis started again, with whatever runs in it | fixed: a program without the key keeps nobody out, Jarvis looks until it has found the runner (with the other runner chosen too), a crowded port restarts nothing |
| INST-4 | medium | The script installs on somebody else's iPhone | fixed in 702d04e |
| INST-5 | medium | A command to paste holds the iPhone's name unquoted, so a phone's name can run on the Mac | fixed in 702d04e |
| INST-6 | medium | Logs the owner is asked to send hold their Apple ID | fixed in 702d04e |
| INST-7 | medium | "The runner is running and has opened Jarvis" when it has not | fixed in 702d04e |
| INST-8 | medium | A stranger's store app with the id from the source would be handed the runner's key | fixed: a signed runner under that id names no app, and the script does not install under it |
| INST-9 | medium | No iPhone build could end green: the check refuses the runner's package because of its debug symbols | fixed in 879427e |
| INST-10 | low | The guide has no line for five messages, and blames the wrong cause for one | fixed: a line for every title |
| INST-11 | low | A runner whose one connection is taken is shown as "Not running" | fixed: Jarvis gets through; when it does not, "Kept busy" |
| INST-12 | low | Two iPhones with one name cannot be told apart | fixed in 702d04e |
| INST-13 | low | A changed `Config/Local.xcconfig` is not built | fixed in 702d04e |
| INST-14 | low | Sources from a .zip inside another git folder are never built again | fixed in 702d04e |
| INST-15 | low | A settings file in another encoding ends the script with a bare Python line | fixed in 702d04e |
| INST-16 | low | Control characters go from a log to the terminal | fixed in 702d04e |
| INST-17 | low | The package check accepts packages that cannot start | fixed in 702d04e |
| INST-18 | low | A full screenshot at every look, thrown away when nobody asked | fixed: no picture unless somebody asked for one |
| INST-19 | low | The simulator check of a runner without Xcode can pass although Jarvis was started again | fixed: the check waits for the runner's screen, then watches both apps for 12 s |
| INST-20 | low | "Not recognised" does not say that the runner's Open Jarvis button gives the key | fixed in c4a4a6d and d4c74fb |
| INST-21 | low | The new script tests did not run in CI | fixed in 879427e |

**INST-1.** `XCUITestJarvisOpener.swift:19-20`, `RunnerHost.swift:230-245`, `install-on-iphone.sh:432-440`. XCTest writes down each launch with its environment; the result bundle stays in `Shell/build/iphone/DerivedData/Logs/Test`. Whoever has it and a program on the phone reads the screen and taps while that run lives, and can play the runner to Jarvis afterwards (the key is not "worth nothing", as `docs/JARVIS-RUNNER.md:131` says). The search named in S1 and in the phone test finds nothing because the bundle's data is compressed. Fix: the key in a launch environment works once; both ends derive the lasting one from the first authenticated handshake, and Jarvis keeps both until the first answered request. On the Mac also a result bundle in a private folder that a trap removes. Tests: `RunnerHostBreakItTests.recordedLaunchOpensNothing`, `recordedLaunchFoolsNobody`; `test_breakit_install.LeftOnTheMac.test_the_runners_key_is_not_kept`.

**INST-2.** `install-on-iphone.sh:439`, `XCUITestPhoneRunner.swift:849, 863, 894`: `Type '…' into Application '…'`, `Opening default application for URL …`. Password fields say `<redacted>`, everything else is plain. Fix: only known lines go into the log (`JarvisRunner:`, `Test Case`, `Test Suite`, `** `, `xcodebuild: error:`), and the private result bundle of INST-1. Test: `LeftOnTheMac.test_what_jarvis_typed_and_opened_is_not_kept`.

**INST-3.** `RunnerHost.swift:238-250`, `RunnerReadiness.swift:126`, `AppModel.swift:1529`. (a) An app starts the runner through a URL scheme of the signing tool and takes the one connection first: Jarvis is refused for 8 s and started again. (b) The same at the owner's touch on Open Jarvis. (c) One refused look is enough while something runs, because all later looks are skipped. (d) With the text runner chosen Jarvis never looks. The task is cut off and an open question disappears; no action is gained. Fix: skip only after a look that succeeded; one look with either runner kind when a key is stored; no relaunch when the server turned a connection away as busy. Tests: `startWhileAStrangerHoldsTheConnection`, `openWhileAStrangerHoldsTheConnection`, `oneMissedLook`.

**INST-4.** `lib/iphone.py:56-64` ignores `transportType`; `install-on-iphone.sh:160-190`. A partner's paired iPhone on the Wi-Fi is taken while the owner's new one hangs on the cable, not trusted yet; `--refresh` does the same while the owner's phone is away. Fix: without `--device`, an unpaired phone on the cable stops with the Trust text; a phone on the Wi-Fi is taken only if its UDID is the remembered one, which `--refresh` and `--start` use too. Tests: `TheRightPhone` (two).

**INST-5.** `install-on-iphone.sh:181-182`. Fix: print the UDID, or `$(printf '%q' …)`. Test: `WhatItSays.test_the_command_for_pairing_is_safe_to_paste_whatever_the_phone_is_called`.

**INST-6.** `install-on-iphone.sh:72, 299`, `docs/INSTALL.md:74`, `docs/spikes/S6-build.md:43`: `Signing Identity: "Apple Development: <e-mail address> (…)"`, and the Mac's account name in every path. Fix: replace e-mail addresses and `$HOME` in the log. Test: `LeftOnTheMac.test_the_log_the_owner_is_asked_to_send_does_not_name_them`.

**INST-7.** `install-on-iphone.sh:425-430, 457, 473`: when the first process list cannot be read, a Jarvis that ran before counts as new. Fix: a first list that failed is unknown, not empty. Test: `WhatItSays.test_a_jarvis_that_ran_before_is_not_taken_for_a_new_one`.

**INST-8.** `docs/JARVIS-RUNNER.md:128`, `JarvisBundleIds.swift:83-92`, `Config/Jarvis.xcconfig` (`dev.jarvis.app`). Needs a signing tool that leaves the ids alone, which neither way of the guide uses. Fix: a runner with a team in its profile that runs under the id from the source names no app (`unknownInstallation`); correct the sentence. Test: `publicId`.

**INST-9.** `device-build.sh` (`pack`). Xcode 26.6 writes a `.dSYM` beside the test bundle whatever `DEBUG_INFORMATION_FORMAT` says (run 51668506525; everything had compiled). The symbols are taken out now, and a package that is refused is no longer uploaded under the name the guide sends the owner to. Test: `test_breakit_device_build.py`.

**INST-10.** `docs/INSTALL.md:64-72`: "Jarvis did not open", "The runner cannot listen", "The runner could not start", "Not answering", "Has a problem". Test: `guideNamesEveryTitle`.

**INST-11.** `JarvisRunnerClient.swift:357`, `RunnerReadiness.swift:75`. Fix: accepted and then closed is a state of its own ("busy"). Test: `takenIsNotAbsent`.

**INST-12.** `install-on-iphone.sh:190`. Fix: name and UDID. Test: `TheRightPhone.test_two_phones_with_one_name_can_be_told_apart`.

**INST-13.** `install-on-iphone.sh:305-316`: git ignores the file. Fix: its checksum belongs to the fingerprint. Test: `WhatItBuilds.test_a_changed_setting_of_the_owners_is_built`.

**INST-14.** `install-on-iphone.sh:307`. Fix: `git rev-parse --show-toplevel` must be this repository. Test: `WhatItBuilds.test_newer_sources_in_a_folder_that_git_ignores_are_built`.

**INST-15.** `install-on-iphone.sh:209-210`, `iphone.py:192-212`. Fix: `|| stop …`. Test: `WhatItSays.test_a_settings_file_it_cannot_read_is_said_like_everything_else`.

**INST-16.** `install-on-iphone.sh:296-299`. Fix: `tr -d '\000-\010\013-\037\177'`. Test: `WhatItSays.test_a_log_cannot_drive_the_terminal`.

**INST-17.** `check-packages.py:216-255`: Apple's libraries in the test bundle's own folder, a library that is nowhere, a missing search path, a `MinimumOSVersion` above iOS 26. Not wrong with today's packages; real with the first dynamic library of ours. Fix: check every `@rpath` name against the package and Apple's list. Tests: `CannotStart` (five).

**INST-18.** `XCUITestPhoneRunner.swift:395`: costs processor time, and iOS ends a runner over 80 % for a minute. Fix: `includeScreenshot || onObservation != nil`.

**INST-19.** `runner-alone-sim.sh:93-98`. Fix: wait for one more line, compare after 10 s.

**INST-20.** `RunnerReadiness.swift:55`, `docs/INSTALL.md:71`.

**INST-21.** `shell.yml` runs every file of `Shell/scripts/tests` now.

## Held

- Bytes from a web page or an app at the port before Jarvis, in any order; a stranger on the port at the start or after the system closed it; either side starting again; an old environment coming back; a run by Xcode in between.
- Eight unusable environment values. The key is in no state, event or error of ours.
- The runner swapped in the middle of a task: the other one is never asked. A command that waited behind a look until its driver gave up is not sent later.
- More than 500 near misses of the bundle ids name no app.
- Hostile folder, phone, argument, settings and Xcode text is never run, also under bash 3.2.57. 400 damaged programs always get an answer from the package check.

## Only the iPhone can answer

1. Does a runner started alone write its launch environment or typed text into the iPhone's log? (Simulator first: `xcrun simctl spawn booted log show --info --debug --last 10m | grep -c JARVIS_RUNNER_KEY` after `runner-alone-sim.sh`.)
2. Does the passcode question still come, and count, when it is slower than the 2 s after which the runner leaves the front?
3. Do the three switches stop every recording? Watch the storage for a day.
4. Is the port closed to the Wi-Fi? Is a second listener refused, also seconds after a runner was killed?
5. Can another app start the runner through a URL scheme of the signing tool?
6. Does a store app get a launch environment?
7. Lock, night, app switcher; both Keychains under a free signature.
