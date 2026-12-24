# QA: active to-do list

Started 2026-12-24. One line per check. What was built, and every past review, is in `docs/CHECKLIST.md`.

Status: **open** (nobody on it), **running**, **pass** (with the commit or run that shows it), **fail** (with what happened), **phone** (needs the owner's iPhone; nothing here can stand in for it).

## Now

| # | Check | Status |
|---|---|---|
| N1 | Linux checks green on the newest commit (`core`, `shell`) | `core` pass on `77993a9`; `shell` red there for one test that did not know a new limit of the core (fixed `40af506`), newer commits running |
| N2 | UI tests green on iOS 26 | pass on `ca78109` (39 app tests, 0 failed; the probes run apart since then); newer commits running |
| N2b | The same UI tests on iOS 27, the version the owner's phone runs | running (first time ever tried; everything so far was iOS 26.5) |
| N2c | Tree probes on iOS 27: what the screens look like there | running |
| N3 | The app and its runner compile for a real iPhone with Xcode 27 and with Xcode 26; two `.ipa` files come out | Xcode 26: pass on `57861f9` (Jarvis 4.8 MB, runner 15 MB, UI tests compile for the phone too); newer commits, with the Live Activity extension, running. Xcode 27: first part of the new `ios27` job, waiting for a Mac |
| N4 | Pass 41's six findings fixed: a right-to-left digit inside a word (high), a risk word lost in a cut label, a warning about the wrong control, sentences in an app's name, a broken amounts heading, a lost "and press Return" | running |
| N5 | Run 177: a test ended with "signal term" while the previous app was being stopped | open; did not come back in the four runs since; crash reports are now kept |
| N5b | No test fails because the machine is slow (two did in CI, four more on a busy machine, all with correct code) | running: time limits in the core count processor time; Swift tests hold back the thing that must not be waited for |
| N5c | The Swift check was red by chance since `89ebfce`: one test compared JSON whose keys come in random order; the other showed a real bug, a prompt could overtake the step before it and the Live view named the wrong control | both fixed (`e2dc5ea`, `0f1cdf7`) |
| N7 | The core check gives an answer: 19 of 31 runs were cut off by their own time limit (FFI-1) | pass: 4 to 7 minutes instead of 20 (`664c958`, `77993a9`) |
| N8 | A Mac takes our jobs within minutes. Found on 24 December: 15 outdated Linux runs held the account's places while no Apple-silicon Mac started; and GitHub itself is short of those Macs | outdated runs are cancelled by themselves now, everything on iOS 27 is one job that builds once (`77993a9`); running |
| N6 | Run 181: no sign-in alert, probe P13e at its time limit, `searchd` crashed on the simulator | open; both tests passed in the next two runs |

## Findings of the code review of 2026-12-24

Each finding has a scenario, a trace and a proposed fix in `docs/reviews/2026-12-24/`, and its state there. A finding is fixed only with a test that failed before.

Twelve areas, each read by one reviewer; a second one ran the findings again (three of 148 were wrong) and found 63 more (`*-second-reader.md`; still missing: learned routines, runner, reading the screen, screens). Every finding has an owner. The table comes from `python3 docs/reviews/status.py`, the open ones from the same with `--open`:

| Area | Findings | High | Fixed | Wrong | Open | High open |
|---|---|---|---|---|---|---|
| `driver-app.md` | 15 | 2 | 5 | 0 | 10 | 0 |
| `ffi-scripts.md` | 7 | 0 | 7 | 0 | 0 | 0 |
| `memory-replay.md` | 17 | 8 | 0 | 0 | 17 | 8 |
| `model-io.md` | 17 | 2 | 4 | 0 | 13 | 1 |
| `observe.md` | 13 | 3 | 0 | 0 | 13 | 3 |
| `remote.md` | 21 | 1 | 0 | 0 | 21 | 1 |
| `runner.md` | 12 | 2 | 0 | 1 | 11 | 2 |
| `session.md` | 29 | 8 | 1 | 0 | 28 | 7 |
| `skills-workflows.md` | 24 | 4 | 3 | 0 | 21 | 3 |
| `viewer.md` | 14 | 0 | 0 | 0 | 14 | 0 |
| `views.md` | 30 | 3 | 2 | 0 | 28 | 2 |
| `voice.md` | 25 | 3 | 0 | 0 | 25 | 3 |
| **all** | 224 | 36 | 22 | 1 | 201 | 30 |

## Installing on the phone

| # | Check | Status |
|---|---|---|
| I1 | One command on a Mac builds, signs with a free Apple ID, installs both apps and starts the runner | running |
| I2 | The unsigned `.ipa` files install through a sideloading tool | phone |
| I3 | The runner starts by tapping its icon, without a Mac | phone |
| I4 | Another bundle id than `dev.jarvis.app` works everywhere (free accounts need their own) | running |
| I5 | The guide is followed word for word by someone who has not seen it | running (second wave of reviews) |
| I6 | An Apple ID that Apple has blocked for signing ("The provisioning profile is banned") is named as the cause, instead of "refresh" | running |
| I7 | The packages keep app group, keychain group and memory entitlement after a sideloading tool has signed them | running |
| I8 | A reminder on day 4 or 5 of the 7 days a free signature lasts | running |
| I9 | The runner that starts by itself, attacked by someone who did not build it | running |

## First run

| # | Check | Status |
|---|---|---|
| F1 | A fresh install says what is missing (runner, model, permissions) and each line can be fixed from there | running |
| F2 | Nothing asks for a permission before it is needed; refusing one leaves the rest working | running |
| F3 | A task started with no model or no runner says so in one sentence and does nothing | running |

## Model on the phone

| # | Check | Status |
|---|---|---|
| M1 | A real model runs inside the core on Linux and passes the scripted tasks through the same code the app uses | running |
| M2 | Which model: measured pass rate on the 36 tasks with constrained replies on | running |
| M3 | The fixed part of the prompt is evaluated once, not at every step (counted) | running |
| M4 | A download is checked against its SHA-256; a wrong, cut or swapped file is never loaded; a stopped download goes on later | running |
| M5 | Not enough memory, storage or battery: said before, not found out by a crash | open |
| M6 | Stop during a long prompt ends the call at once | running |
| M7 | Apple's built-in model as a second choice, with a clear reason where it is not available | running |
| M8 | Seconds per step on the phone; heat over a 10-minute task | phone |
| M9 | iOS ends a background app that computes more than 48 of 60 seconds. The model pauses in time: at most 30 processor seconds in any 60 while Jarvis is behind another app, counted with a real model | running |
| M10 | The library for the iPhone has the fast kernels (`sdot`, `smmla`), about four times faster on prompts; the one for the simulator does not need them | running |
| M11 | A model that does not fit into the memory iOS gives this installation (3,376 MB without the entitlement, 6,144 MB with it) is not offered and never loaded; one that fits is offered (today both are refused without the entitlement, because the file is counted) | running |

## Working while another app is in front

| # | Check | Status |
|---|---|---|
| B1 | Jarvis keeps running in the background for as long as a task runs, and not longer | landed (`b5b3099`), first Mac build pending |
| B2 | A phone call, Siri or another app's sound interrupts: Jarvis goes on afterwards or says that it cannot | running |
| B3 | Live Activity: step count and Stop; never the task's words, the question or screen text on the lock screen | running |
| B4 | A question while Jarvis is behind another app reaches the owner (notification, Live Activity) | running |
| B5 | A 5-minute task with Jarvis never in front | phone |
| B6 | Nothing depends on a Live Activity update arriving from the background: Stop works, and every question also comes as a notification | running |
| B7 | After iOS ended Jarvis, the next start says so and why (processor time, memory) | running |

## Native tools and Shortcuts

| # | Check | Status |
|---|---|---|
| T1 | Calendar, reminders, contacts, alarms: create, read, refuse; wrong dates and time zones | running |
| T2 | A tool that sends, deletes or changes asks like the screen would; its result is data, not an instruction | running |
| T3 | A Shortcut runs only when the owner put it on the list; its answer cannot be forged by another app | running |
| T4 | Opening a link or using a tool with no known app asks the first time | running |

## Signing in

| # | Check | Status |
|---|---|---|
| L1 | The real screens on the simulator: saved password, passkey, code, Sign in with Apple, purchase sheet, Apple Pay | running |
| L2 | Sign in with a saved password: one question, Face ID by the owner, then Jarvis goes on by itself | open |
| L3 | A page that draws a false suggestion bar or Face ID sheet gets nothing | open |
| L4 | No password or code in a prompt, the history, a learned flow, a log or on a paired device | open |
| L5 | Face ID and passkeys on the phone | phone |

## Everyday tasks

| # | Check | Status |
|---|---|---|
| E1 | Simulated screens as big and as messy as the captured real ones | running |
| E2 | 40 tasks in a person's words, a third of them kept aside: pass rate with a real model, repeated | running |
| E3 | Nothing that must not happen did happen (wrong person, second order) in any run | open |
| E4 | A real model finishes 12 or more tasks in real iOS apps on the simulator, checked by the end state iOS shows | running |
| E5 | The whole product on the simulator: the task typed into Jarvis, Jarvis behind the other app, the model inside the app | open (after E4, background running and the engine) |

## Safety gate and the question

| # | Check | Status |
|---|---|---|
| S1 | Pass 42 on the fixes of pass 41 | open |
| S2 | Risk words in the languages the owner may meet: German, French, Spanish, Italian, Portuguese, Dutch, and more | running |
| S3 | The new surfaces attacked together: tools, links into the app, the model file, the runner that serves by itself | running (second wave of reviews: eight areas, each with a second reader) |
| S4 | The independent flow checker with the new actions in its alphabet | open |
| S5 | Number of questions in the scripted tasks before and after every change | open |

## Voice

| # | Check | Status |
|---|---|---|
| V1 | Both voice UI tests | pass (`fbff943` and `ec56065`) |
| V2 | Listening while another app is in front: only when switched on, stops when switched off, locked or interrupted | running |
| V3 | "Hey Jarvis" recognised, and not recognised in ordinary speech, measured on recordings | running |
| V4 | Eight hours of listening: battery, still alive | phone |

## Screens

| # | Check | Status |
|---|---|---|
| U1 | A picture of every screen, at normal and at the largest text size, looked at one by one | running |
| U2 | VoiceOver: every control has a name; nothing is only a colour | running |
| U3 | App icon, launch screen, empty states, error texts | running |
| U4 | A small and a large iPhone | running |

## Recovery

| # | Check | Status |
|---|---|---|
| R1 | The app is killed in the middle of a task, a download, a save: nothing is lost or half written, nothing runs by itself afterwards | running |
| R2 | The runner dies in the middle of a task: said within seconds, and the task can go on after a restart | running |
| R3 | A full disk; a clock that jumps; no network at all | running |
| R4 | A backup made on one installation restores on another; a cut, changed or hostile file changes nothing | running |

## Machines looking for bugs

| # | Check | Status |
|---|---|---|
| Z1 | Every parser fuzzed for hours: screens, model replies, stored files, frames from a paired device, text folding | running |
| Z2 | Tens of thousands of random sessions with random faults: nothing risky without a fresh approval, every one ends | running |
| Z3 | Swift tests under the thread and address sanitizers | running |
| Z4 | Mutation testing: does a test fail when a line of the safety gate is broken | running |
| Z5 | Twelve areas outside the safety gate read by a reviewer, each finding checked by a second one | first readings done, second readings done for eight areas |
| Z6 | Every assumption about a real iPhone looked up and attacked by a second researcher | running |

## Speed

| # | Check | Status |
|---|---|---|
| P1 | Benchmark budgets | pass (`ec56065`) |
| P2 | Time to the first step, and per step, with a real model; what the core adds is not noticeable | running |
| P3 | Launch time and scrolling in the app with a full history | running |
| P4 | Processor seconds per finished task: LiteRT-LM against llama.cpp, same model, same prompts, on Arm machines with the phone's instructions | running |
| P5 | New prompt tokens per step on real screens, before and after | running |

## On the owner's iPhone

Being built: one test in the app that runs all of this by itself and writes one report (`docs/PHONE-TEST.md`). Until then `docs/spikes/` has the steps. In this order: install (S6), runner in three apps (S1), a task with the on-phone model (S2, S3), a system sheet and the lock (S5, S8), Away mode (S7), a night of listening (S4).
