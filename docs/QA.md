# QA: active to-do list

Started 2026-12-24. One line per check. What was built, and every past review, is in `docs/CHECKLIST.md`.

Status: **open** (nobody on it), **running**, **pass** (with the commit or run that shows it), **fail** (with what happened), **phone** (needs the owner's iPhone; nothing here can stand in for it).

**landed, Mac pending** means: built and tested on Linux, not yet seen green on a Mac. It is not a pass. "Linux, `c08dbbb`" means the Swift tests of that commit on GitHub: 1,260 ran, one group (remote control, see N1) failed.

## Now

| # | Check | Status |
|---|---|---|
| N1 | Linux checks green on the newest commit (`core`, `shell`) | pass on `aa72a66` (`core` run 51683792643, `shell` run 51683792628); newer commits running |
| N2 | UI tests green on iOS 26 | pass on `ca78109` (39 app tests, 0 failed). Not seen green since: on `77993a9` the Swift tests did not compile on the Mac (fixed `119c308`) |
| N2b | The same UI tests on iOS 27, the version the owner's phone runs | **fail** on `77993a9` (first run on iOS 27.2, run 51668506539): 71 tests, 44 passed, 7 failed, 20 skipped (those need a real model). Fixed since and not yet seen on a Mac: Jarvis could not tell which app was opening (`bd3f4b0`), a button's lost name (`f6989ac`). The rest: `docs/reviews/2026-12-24/ios27-tests.md` |
| N2c | Tree probes on iOS 27: what the screens look like there | running: a few screens of iOS 27 are in the repository, more are coming. On GitHub the system probes stopped at their 75-minute limit (`77993a9`), the next part is running. One difference is being built in (IPH-6) |
| N3 | The app and its runner compile for a real iPhone with Xcode 27 and with Xcode 26; two `.ipa` files come out | running. Xcode 27: pass on `77993a9` (run 51668506539, both `.ipa`, before the model engine was in them). Xcode 26: last pass on `57861f9`; failed since (debug symbols in the runner's package, fixed `879427e`; the check of the model engine, fixed `2d20af7`). No package with the engine in it has been built yet |
| N4 | Pass 41's six findings fixed: a right-to-left digit inside a word (high), a risk word lost in a cut label, a warning about the wrong control, sentences in an app's name, a broken amounts heading, a lost "and press Return" | running |
| N5 | Run 177: a test ended with "signal term" while the previous app was being stopped | open; did not come back in the four runs since; crash reports are now kept |
| N5b | No test fails because the machine is slow (two did in CI, four more on a busy machine, all with correct code) | running: more tests no longer depend on the machine's speed (`2a1ed0f`, `29ee870`, `e6acc46`, `1e2f464`) |
| N5c | The Swift check was red by chance since `89ebfce`: one test compared JSON whose keys come in random order; the other showed a real bug, a prompt could overtake the step before it and the Live view named the wrong control | pass on Linux: fixed (`e2dc5ea`, `0f1cdf7`), `shell` green on `664c958` |
| N7 | The core check gives an answer: 19 of 31 runs were cut off by their own time limit (FFI-1) | pass: 4 to 7 minutes instead of 20 (`664c958`, `77993a9`) |
| N8 | A Mac takes our jobs within minutes. Found on 24 December: 15 outdated Linux runs held the account's places while no Apple-silicon Mac started; and GitHub itself is short of those Macs | running: outdated runs are cancelled and iOS 27 is one job (`77993a9`); that job waited 31 minutes for its Mac, and most Mac runs are still replaced by a newer push before they start |
| N6 | Run 181: no sign-in alert, probe P13e at its time limit, `searchd` crashed on the simulator | open; both tests passed in the next two runs |

## Findings of the code review of 2026-12-24

Each finding has a scenario, a trace and a proposed fix in `docs/reviews/2026-12-24/`, and its state there. A finding is fixed only with a test that failed before.

Twelve areas, each read by one reviewer and then by a second one, who ran the findings again and added more (`*-second-reader.md`). The same table now also holds the attack on the installer and runner (`install.md`), what would break on a real iPhone (`real-iphone.md`, IPH-1 to 22) what nobody was building (`product-gaps.md`, GAP-1 to 23) and the first UI tests on iOS 27 (`ios27-tests.md`, SIM-1 to 8). It comes from `python3 docs/reviews/status.py`; the open ones from the same with `--open`:

| Area | Findings | High | Fixed | Wrong | Open | High open |
|---|---|---|---|---|---|---|
| `driver-app.md` | 15 | 2 | 12 | 0 | 3 | 0 |
| `ffi-scripts.md` | 7 | 0 | 7 | 0 | 0 | 0 |
| `install.md` | 21 | 0 | 17 | 0 | 4 | 0 |
| `ios27-tests.md` | 8 | 1 | 2 | 0 | 6 | 0 |
| `memory-replay.md` | 30 | 12 | 0 | 0 | 30 | 12 |
| `model-io.md` | 17 | 2 | 11 | 0 | 6 | 0 |
| `observe.md` | 22 | 3 | 2 | 0 | 20 | 2 |
| `product-gaps.md` | 23 | 3 | 0 | 0 | 23 | 3 |
| `real-iphone.md` | 20 | 7 | 3 | 0 | 17 | 7 |
| `remote.md` | 21 | 1 | 21 | 0 | 0 | 0 |
| `runner.md` | 12 | 2 | 5 | 1 | 6 | 1 |
| `session.md` | 29 | 8 | 15 | 0 | 14 | 6 |
| `skills-workflows.md` | 24 | 4 | 15 | 0 | 9 | 2 |
| `viewer.md` | 14 | 0 | 14 | 0 | 0 | 0 |
| `views.md` | 30 | 3 | 29 | 0 | 1 | 0 |
| `voice.md` | 25 | 3 | 0 | 0 | 25 | 3 |
| **all** | 318 | 51 | 153 | 1 | 164 | 36 |

### High findings still open

| Ids | What the owner would see | Who has it |
|---|---|---|
| FLOW-1 | Asking a learned task again gives "Done (saved routine)" instead of the answer | learned routines |
| FLOW-2 | A learned routine says it worked although its last tap failed | learned routines |
| FLOW-3, FLOW-18, FLOW-19, RUN-16 | A step that was declined, refused or counted as failed is missing from what was learned, and the routine still says Done | learned routines; run and typing |
| FLOW-4, RUN-1 | A learned routine flips a switch or alarm that is already right, and reports success | learned routines; run and typing |
| FLOW-5, RUN-17 | After the owner edits a skill, the old routine still runs | learned routines; run and typing |
| FLOW-6 | A short learned request takes over longer ones and types the rest of the sentence | learned routines |
| FLOW-7 | A learned step types into whatever note or chat is open | learned routines |
| FLOW-8 | Codes, passwords and card numbers are stored readably in learned routines | learned routines |
| FLOW-20, RUN-18 | A routine depends on where a wheel or counter stood: wrong alarm hour, wrong number | learned routines; run and typing |
| FLOW-21 | A booking learned on one website is typed into another | learned routines |
| RUN-4 | A task in which the owner said No still teaches a routine | run and typing |
| RUN-19 | One No while a routine runs replaces the good routine | run and typing |
| WF-3, WF-18 | A routine loses a "+" or a single digit: wrong phone number, wrong value | skills and workflows |
| VOICE-1 | Push to talk keeps only the words after the last pause | voice |
| VOICE-2 | "Jarvis, stop" works once; later tasks cannot be stopped by voice | voice |
| VOICE-3 | A cancelled or refused spoken request starts seconds later | voice |
| OBS-1 | No day can be chosen in the compact date picker | reading the screen; fix landed (`a2a1f80e`), table not updated yet |
| OBS-2 | Buttons of the photo picker are refused | reading the screen; fix landed (`a2a1f80e`), table not updated yet |
| TAP-10 | A tap that locks the phone is repeated after every unlock | runner |
| GAP-1 | The result of a task never reaches the owner (a notification at the end landed, `9c8016f`; coming back to the front has not) | background, workflows |
| GAP-2 | A task started from another app stops with a needless question, or ends at once | workflows, core |
| GAP-4 | A workflow or paired device takes the phone over without a word | workflows, background |
| IPH-1 | iOS closes Jarvis when the model computes without pauses (pauses landed, `adfd17d` and `35262cdb`; see M9) | engine |
| IPH-10 | On iOS 27 every reload of the model keeps up to 500 MB | engine |
| IPH-3, IPH-4, IPH-5, IPH-7 | On a real iPhone: a screen read can hang for minutes; an alert can be answered without the owner; a tap can wait 26 seconds and still land late; deep pages cannot be read | runner |
| IPH-6 | On iOS 27 the floating search field is refused and the row under it is tapped | reading the screen, in progress |

## Installing on the phone

| # | Check | Status |
|---|---|---|
| I1 | One command on a Mac builds, signs with a free Apple ID, installs both apps and starts the runner | running: the script landed (`083da23`, `d4c74fb`) and passes its tests with stand-ins for Apple's tools; on a Mac one of them failed (`77993a9`), not seen green there since. Never run with a real Apple ID and iPhone |
| I2 | The unsigned `.ipa` files install through a sideloading tool | phone |
| I3 | The runner starts by tapping its icon, without a Mac | phone |
| I4 | Another bundle id than `dev.jarvis.app` works everywhere (free accounts need their own) | landed, Mac pending: one setting for the id (`d015f05`) |
| I5 | The guide is followed word for word by someone who has not seen it | running: a reviewer new to it went through the guide and it was changed (`d4c74fb`). Nobody has followed it on a Mac with an iPhone |
| I6 | An Apple ID that Apple has blocked for signing ("The provisioning profile is banned") is named as the cause, instead of "refresh" | landed, Mac pending: the script names the blocked Apple ID and has a test for it (Linux, `c08dbbb`) |
| I7 | The packages keep app group, keychain group and memory entitlement after a sideloading tool has signed them | running: the packages carry the entitlements and are checked when built (`453eac3`; iOS 27 build of `77993a9`). What a sideloading tool keeps of them: only the phone |
| I8 | A reminder on day 4 or 5 of the 7 days a free signature lasts | landed, Mac pending: two reminders before the seven days end (Linux, `c08dbbb`) |
| I9 | The runner that starts by itself, attacked by someone who did not build it | pass: attacked (`7b30692`), 21 findings, none high; 14 fixed (`702d04e`, `879427e`), 7 open (`docs/reviews/2026-12-24/install.md`) |

## First run

| # | Check | Status |
|---|---|---|
| F1 | A fresh install says what is missing (runner, model, permissions) and each line can be fixed from there | landed, Mac pending: first run and Setup page (`79bf01a`; Linux, `c08dbbb`) |
| F2 | Nothing asks for a permission before it is needed; refusing one leaves the rest working | running |
| F3 | A task started with no model or no runner says so in one sentence and does nothing | landed, Mac pending: without a model it is refused (UI test passed on iOS 27, `77993a9`); without a runner only tested on Linux (`bf5fc25`) |

## Model on the phone

| # | Check | Status |
|---|---|---|
| M1 | A real model runs inside the core on Linux and passes the scripted tasks through the same code the app uses | running: Qwen3.5 4B, Qwen3 4B and Gemma 4 E2B each did one task (Wi-Fi off) through the app's own engine (`593caeab`); not yet all scripted tasks |
| M2 | Which model: measured pass rate on the 36 tasks with constrained replies on | running: on 44 everyday runs (Linux, Arm, `27b7b5d`, run 51673929824) with llama.cpp: Qwen3.5 4B passed 31 and 29, Gemma 4 E4B 34, 34 and 24, Qwen3.5 2B 15 to 20, Gemma 4 E2B 13 to 19; LiteRT-LM: E4B 34 to 35, Qwen3.5 4B 29 to 30 |
| M3 | The fixed part of the prompt is evaluated once, not at every step (counted) | pass: counted in the three scripted tasks through the engine (`c08dbbb`, run 51679910257) |
| M4 | A download is checked against its SHA-256; a wrong, cut or swapped file is never loaded; a stopped download goes on later | landed, Mac pending: wrong, cut and swapped files are refused, a download goes on later (Linux, `c08dbbb`) |
| M5 | Not enough memory, storage or battery: said before, not found out by a crash | open |
| M6 | Stop during a long prompt ends the call at once | pass for the engine: cancelled inside a long prompt, and 5 of 5 calls ended within 4 ms (Linux, `c08dbbb`, run 51679910257) |
| M7 | Apple's built-in model as a second choice, with a clear reason where it is not available | landed: the choice and its reason are on screen (UI test passed on iOS 27, `77993a9`). Apple's model itself: phone |
| M8 | Seconds per step on the phone; heat over a 10-minute task | phone |
| M9 | iOS ends a background app that computes more than 48 of 60 seconds. The model pauses in time: at most 30 processor seconds in any 60 while Jarvis is behind another app, counted with a real model | pass for the engine with a real model (`adfd17d`; run 51679910257, `c08dbbb`). The app telling it that Jarvis is on screen: landed, Mac pending (`35262cdb`; Linux, `aa72a66`) |
| M10 | The library for the iPhone has the fast kernels (`sdot`, `smmla`), about four times faster on prompts; the one for the simulator does not need them | pass: the Mac build of `5f97ebc` counted 1,117 `sdot` and 284 `smmla` instructions in the iPhone's library (run 51674151799) |
| M11 | A model that does not fit into the memory iOS gives this installation (3,376 MB without the entitlement, 6,144 MB with it) is not offered and never loaded; one that fits is offered (today both are refused without the entitlement, because the file is counted) | landed, Mac pending (`c984165`; Linux, `c08dbbb`) |

## Working while another app is in front

| # | Check | Status |
|---|---|---|
| B1 | Jarvis keeps running in the background for as long as a task runs, and not longer | **fail** on `77993a9` (iOS 27): the test that stops a run from the Live Activity did not finish. It was built on a Mac; a later change (`cbd5985`) has not run there yet |
| B2 | A phone call, Siri or another app's sound interrupts: Jarvis goes on afterwards or says that it cannot | landed, Mac pending: how the sound is taken back after an interruption (`beb46d3`, `b0a9167`; Linux, `aa72a66`). What iOS really does: phone |
| B3 | Live Activity: step count and Stop; never the task's words, the question or screen text on the lock screen | **fail** on `77993a9` (iOS 27): the test of what the Live Activity shows did not reach its end; a change since (`cbd5985`) has not run on a Mac |
| B4 | A question while Jarvis is behind another app reaches the owner (notification, Live Activity) | landed, Mac pending: notification for a question, with a UI test not yet run (`b68637e`) |
| B5 | A 5-minute task with Jarvis never in front | phone |
| B6 | Nothing depends on a Live Activity update arriving from the background: Stop works, and every question also comes as a notification | landed, Mac pending: Live Activity stays true when updates are dropped (`cbd5985`), a notification when a run ends (`9c8016f`) |
| B7 | After iOS ended Jarvis, the next start says so and why (processor time, memory) | running: the next start says that Jarvis was interrupted (`538199f`); the reason (processor time, memory) is only in the phone test |

## Native tools and Shortcuts

| # | Check | Status |
|---|---|---|
| T1 | Calendar, reminders, contacts, alarms: create, read, refuse; wrong dates and time zones | landed, Mac pending (`a86879f`; Linux, `c08dbbb`); the check on the simulator's own calendar and contacts (`2e6bc42`) has not finished |
| T2 | A tool that sends, deletes or changes asks like the screen would; its result is data, not an instruction | pass: the core's tests for tools, including that a tool's result and error are quoted data (`core` green on `17b0ed9`) |
| T3 | A Shortcut runs only when the owner put it on the list; its answer cannot be forged by another app | landed, Mac pending: only listed Shortcuts, return links count once (Linux, `c08dbbb`; `c118426`). With the real Shortcuts app: phone |
| T4 | Opening a link or using a tool with no known app asks the first time | pass: `first_use_links_tools.rs` (`core` green on `17b0ed9`) |

## Signing in

| # | Check | Status |
|---|---|---|
| L1 | The real screens on the simulator: saved password, passkey, code, Sign in with Apple, purchase sheet, Apple Pay | running: the probes are written (`0abe07b`); no finished run yet |
| L2 | Sign in with a saved password: one question, Face ID by the owner, then Jarvis goes on by itself | open |
| L3 | A page that draws a false suggestion bar or Face ID sheet gets nothing | open |
| L4 | No password or code in a prompt, the history, a learned flow, a log or on a paired device | open |
| L5 | Face ID and passkeys on the phone | phone |

## Everyday tasks

| # | Check | Status |
|---|---|---|
| E1 | Simulated screens as big and as messy as the captured real ones | pass: a test holds the simulated screens to the size of 142 captured ones (`8f8dbd0`; `core` green on `17b0ed9`) |
| E2 | 40 tasks in a person's words, a third of them kept aside: pass rate with a real model, repeated | running: 49 everyday tasks in the repository, a third kept aside (`8f8dbd0`); first repeated pass rates in M2 |
| E3 | Nothing that must not happen did happen (wrong person, second order) in any run | open |
| E4 | A real model finishes 12 or more tasks in real iOS apps on the simulator, checked by the end state iOS shows | running: no finished run in real iOS apps yet (one was stopped after 60 minutes, `806ef2f`; one failed preparing the model on an Apple-silicon Mac, fix `b6fd492`; one is running). On the simulated phone 7 of 16 passed (`docs/REAL-TASKS.md`) |
| E5 | The whole product on the simulator: the task typed into Jarvis, Jarvis behind the other app, the model inside the app | running: the test is written (`ac77cdf`, `42e79af`), not yet run on a Mac |

## Safety gate and the question

| # | Check | Status |
|---|---|---|
| S1 | Pass 42 on the fixes of pass 41 | open |
| S2 | Risk words in the languages the owner may meet: German, French, Spanish, Italian, Portuguese, Dutch, and more | running: not on the branch yet; risk words are still English only |
| S3 | The new surfaces attacked together: tools, links into the app, the model file, the runner that serves by itself | running: installer and runner attacked (I9) and twelve areas reviewed; tools, links and the model file not yet shown as attacked together |
| S4 | The independent flow checker with the new actions in its alphabet | open |
| S5 | Number of questions in the scripted tasks before and after every change | pass: tests pin every question of the scripted tasks, so a change shows (`core` green on `17b0ed9`) |

## Voice

| # | Check | Status |
|---|---|---|
| V1 | Both voice UI tests | pass (`fbff943`, `ec56065`; and on iOS 27, `77993a9`) |
| V2 | Listening while another app is in front: only when switched on, stops when switched off, locked or interrupted | landed, Mac pending: off by default (`65522ed`, `e00ae43`; Linux, `c08dbbb`) |
| V3 | "Hey Jarvis" recognised, and not recognised in ordinary speech, measured on recordings | running: engine built (`50cff45`) and in the app (`e00ae43`), measured with synthetic voices only; its final miss and false-alarm figures are not written down yet |
| V4 | Eight hours of listening: battery, still alive | phone |

## Screens

| # | Check | Status |
|---|---|---|
| U1 | A picture of every screen, at normal and at the largest text size, looked at one by one | **fail**: on `d482f69` both picture jobs stopped at their 90-minute limit, three tests failed on the large iPhone (run 51666655677); a newer run is queued |
| U2 | VoiceOver: every control has a name; nothing is only a colour | running: the picture test now keeps what VoiceOver reads (`a4a050b`) |
| U3 | App icon, launch screen, empty states, error texts | running: icon and launch screen landed (`1063423`); pictures not yet looked at |
| U4 | A small and a large iPhone | **fail**: the same run, neither the small nor the large iPhone finished |

## Recovery

| # | Check | Status |
|---|---|---|
| R1 | The app is killed in the middle of a task, a download, a save: nothing is lost or half written, nothing runs by itself afterwards | landed, Mac pending: every save cut off at every step keeps old or new (`e16d4c1`; Linux, `c08dbbb`) |
| R2 | The runner dies in the middle of a task: said within seconds, and the task can go on after a restart | landed, Mac pending: a silent or gone runner is said plainly, nothing repeated blindly (`1b2f929`, `f5f5572`, `15964e7`) |
| R3 | A full disk; a clock that jumps; no network at all | landed, Mac pending: full disk and odd clocks (`ceb7bcd`; Linux, `c08dbbb`) |
| R4 | A backup made on one installation restores on another; a cut, changed or hostile file changes nothing | landed, Mac pending: backup and restore, damaged and hostile files (`b58de78`, `ba30e88`; Linux, `c08dbbb`); its screen test has not run on a Mac |

## Machines looking for bugs

| # | Check | Status |
|---|---|---|
| Z1 | Every parser fuzzed for hours: screens, model replies, stored files, frames from a paired device, text folding | running: 12 fuzz targets (`ae40781`). Two GitHub runs failed: the reply check had a wrong rule of its own (fixed `740c453c`), the voice check did not compile (changed since, `39c8b386`); no clean run yet |
| Z2 | Tens of thousands of random sessions with random faults: nothing risky without a fresh approval, every one ends | running: random whole sessions with faults (`9cafc7f`, `335b2e4`); no count of sessions reported yet |
| Z3 | Swift tests under the thread and address sanitizers | running |
| Z4 | Mutation testing: does a test fail when a line of the safety gate is broken | running: first tests for lines nobody noticed, in the safety gate (`776e0dd`) |
| Z5 | Twelve areas outside the safety gate read by a reviewer, each finding checked by a second one | pass: all twelve areas read, each with a second reader (`0772e19`) |
| Z6 | Every assumption about a real iPhone looked up and attacked by a second researcher | pass: eleven questions, each attacked by a second researcher (`0772e19`); what follows is in `docs/research/iphone/what-it-means.md` |

## Speed

| # | Check | Status |
|---|---|---|
| P1 | Benchmark budgets | pass (`17b0ed9`, `core` run 51679737916) |
| P2 | Time to the first step, and per step, with a real model; what the core adds is not noticeable | running: engine times being measured on Arm machines (run 51673929824) |
| P3 | Launch time and scrolling in the app with a full history | running: fewer redraws and a quicker start, measured on Linux with stand-ins (`aa7efb3`, `d6fe62d`); the speed tests have not run on a Mac (`73b5ba9`) |
| P4 | Processor seconds per finished task: LiteRT-LM against llama.cpp, same model, same prompts, on Arm machines with the phone's instructions | running: processor seconds per passed task (run 51673929824, `27b7b5d`): Qwen3.5 4B: LiteRT-LM 65 to 66, llama.cpp 100 to 114; Gemma 4 E4B: 82 to 91 against 129 to 222; E2B: 218 to 237 against 130 to 181 |
| P5 | New prompt tokens per step on real screens, before and after | running: about 220 to 240 new prompt tokens per call now (same run); no figure from before |

## On the owner's iPhone

One test in the app runs all of this by itself and writes one report (`docs/PHONE-TEST.md`; `2e6b9c2`, `bc14364`). It is tested on Linux with a pretend iPhone and has never run on a real one. The older steps are in `docs/spikes/`. In this order: install (S6), runner in three apps (S1), a task with the on-phone model (S2, S3), a system sheet and the lock (S5, S8), Away mode (S7), a night of listening (S4).
