# QA: active to-do list

Started 2026-12-24. One line per check. What was built, and every past review, is in `docs/CHECKLIST.md`.

Status: **open** (nobody on it), **running**, **pass** (with the commit or run that shows it), **fail** (with what happened), **phone** (needs the owner's iPhone; nothing here can stand in for it).

**landed, Mac pending** means: built and tested on Linux, not yet seen green on a Mac. It is not a pass. "Linux, `c08dbbb`" means the Swift tests of that commit on GitHub: 1,260 ran, one group (remote control, see N1) failed.

## Now

| # | Check | Status |
|---|---|---|
| N1 | Linux checks green on the newest commit (`core`, `shell`) | **fail** for speed, pass for the rest: 4,060 core tests (`85e25c3`, 0 failed), clippy and format clean; 1,930 Swift tests with Swift 6.4.3 (`df0bd84`, 0 failed). GitHub's `core` is red since `749e9a4`, with two causes: the gate reads the whole screen at every call since the hidden characters were fixed (`0bc3074`; 1.2 ms instead of 0.1 on a full screen), and each step plans every control it offers (SMA-1; 43 ms instead of 5). Both with one builder since 06:24 |
| N2 | UI tests green on iOS 26 | **fail**, better: run 51719784390 on `5b18e88` (25 December, 03:49 UTC; iPhone 17 Pro Max, iOS 26.5): 142 app tests, 106 passed, 10 failed, 26 skipped (these need a real model). Every test behind SIM-1 to 17 passes but one, which was fixed after that commit. Seven of the ten are the runner's: its two fast questions to iOS are refused (RUN-24), an app that is not installed holds it up for minutes (RUN-25), a list runs on after a drag, a switch is touched beside itself; its builder is on them. Three were faults of tests or of the test's patience, fixed (SIM-14, 18, 19). `docs/reviews/2026-12-24/ios27-tests.md` |
| N2b | The same UI tests on iOS 27, the version the owner's phone runs | **fail**, much better than the first time: run 51694700935 on `dab8239` (25 December, 00:33 UTC; iPhone 18 Pro Max, iOS 27.2): 138 app tests, 95 passed, 17 failed, 26 skipped (these need a real model). 13 of the 17 have been fixed since, not yet seen on a Mac. The other four have one cause: on iOS 27.2 the runner cannot use its own fast way of reading a screen and falls back to Apple's, which has no time limit and cannot read a screen of 90 levels (RUN-24, high, being fixed). Each failure: `docs/reviews/2026-12-24/ios27-tests.md` |
| N2c | Tree probes on iOS 27: what the screens look like there | pass, read and built in: first part 17 of 19 passed (one time limit, one skipped); of the system's screens 24 passed, 3 failed and the rest was skipped, each for a known reason (iOS 27.2, run 51694659042, `c15ef65`). The one difference in the trees that mattered (IPH-6) is built in |
| N3 | The app and its runner compile for a real iPhone with Xcode 27 and with Xcode 26; two `.ipa` files come out | pass with both. Xcode 26.6: three times in a row, with the model engine and all script tests of the installer (last `2ee63e8`, run 51725188773, 41 minutes on GitHub's Mac; Jarvis 13.7 MB and runner 11.0 MB on `5b18e88`). Xcode 27: `dab8239` with the engine (run 51694700935, both `.ipa` files, 23.6 MB together). Installing them on an iPhone: phone |
| N4 | Pass 41's six findings fixed: a right-to-left digit inside a word (high), a risk word lost in a cut label, a warning about the wrong control, sentences in an app's name, a broken amounts heading, a lost "and press Return" | pass: all six fixed, each with a test that failed first (`7a3db83c`; 2,681 tests of the crates it touches). Real screens are decided as before; 34 of 358 pinned questions changed, only by quotes and counts of what a cut leaves out |
| N5 | Run 177: a test ended with "signal term" while the previous app was being stopped | pass: it did not come back in the runs since. Every restart of the test process in the iOS 26.5 run of `5b18e88` had a failed test or a time limit before it. Crash reports are kept, should it happen again |
| N5b | No test fails because the machine is slow (two did in CI, four more on a busy machine, all with correct code) | running: tests run in groups and no longer depend on the machine's speed (`2a1ed0f`, `29ee870`, `e6acc46`, `1e2f464`). One more was found on 25 December, in the Live Activity's tests (`346ef19` was red), and fixed (`bddf5ab`: 30 of 30 with six runs at once) |
| N5c | The Swift check was red by chance since `89ebfce`: one test compared JSON whose keys come in random order; the other showed a real bug, a prompt could overtake the step before it and the Live view named the wrong control | pass on Linux: fixed (`e2dc5ea`, `0f1cdf7`), `shell` green on `664c958` |
| N9 | Code that only a Mac compiles is checked within minutes of a push. Twice in one day it did not compile and the answer came with the whole build, 40 to 60 minutes later | pass: `app-types` type-checks the app, the runner and the UI tests on an Intel Mac in 5 to 6 minutes, green on `5b18e88` and `6aded76`. Its first run (51698458230) found the one real fault of that commit (N10) and nothing else |
| N10 | JarvisKit compiles with the compilers of both Xcodes (Swift 6.3.3 and 6.4.3), plain and optimised | pass on `d6d122c` (`shell` run 51702248328), a check of its own since `6a8e1cd`. On `2ea91b6` it found that `KeepAlive.swift` did not compile with Xcode 26 (between 00:30 and 01:08 on 25 December; fixed in `496b1a6`) |
| N7 | The core check gives an answer: 19 of 31 runs were cut off by their own time limit (FFI-1) | pass: 4 to 7 minutes instead of 20 (`664c958`, `77993a9`) |
| N8 | A Mac takes our jobs within minutes. Found on 24 December: 15 outdated Linux runs held the account's places while no Apple-silicon Mac started; and GitHub itself is short of those Macs | **fail**, not in our hands: outdated runs are cancelled and iOS 27 is one job (`77993a9`), but on 25 December jobs still waited 30 minutes to an hour for a Mac |
| N6 | Run 181: no sign-in alert, probe P13e at its time limit, `searchd` crashed on the simulator | pass: both tests passed in the next two runs and since. iOS's own search service (`searchd`) had crashed in that simulator; that this was the cause is likely, not proven |

## Findings of the code review of 2026-12-24

Each finding has a scenario, a trace and a proposed fix in `docs/reviews/2026-12-24/`, and its state there. A finding is fixed only with a test that failed before.

Twelve areas, each read by one reviewer and then by a second one, who ran the findings again and added more (`*-second-reader.md`). The same table now also holds the attack on the installer and runner (`install.md`), what would break on a real iPhone (`real-iphone.md`, IPH-1 to 22) what nobody was building (`product-gaps.md`, GAP-1 to 23) and the first UI tests on iOS 27 (`ios27-tests.md`, SIM-1 to 8). It comes from `python3 docs/reviews/status.py`; the open ones from the same with `--open`:

<!-- findings: begin (python3 docs/reviews/status.py --qa) -->
| Area | Findings | High | Fixed | Wrong | Open | High open |
|---|---|---|---|---|---|---|
| `behind-another-app.md` | 9 | 0 | 8 | 0 | 1 | 0 |
| `driver-app.md` | 15 | 2 | 15 | 0 | 0 | 0 |
| `engine.md` | 3 | 0 | 3 | 0 | 0 | 0 |
| `entrances.md` | 12 | 0 | 12 | 0 | 0 | 0 |
| `ffi-scripts.md` | 7 | 0 | 7 | 0 | 0 | 0 |
| `first-hour.md` | 12 | 0 | 12 | 0 | 0 | 0 |
| `flow-checker.md` | 6 | 1 | 6 | 0 | 0 | 0 |
| `hidden-characters.md` | 6 | 0 | 5 | 0 | 1 | 0 |
| `install.md` | 21 | 0 | 21 | 0 | 0 | 0 |
| `ios27-tests.md` | 19 | 1 | 18 | 1 | 0 | 0 |
| `last-loop.md` | 13 | 0 | 13 | 0 | 0 | 0 |
| `last-shell.md` | 7 | 0 | 7 | 0 | 0 | 0 |
| `memory-replay.md` | 30 | 12 | 30 | 0 | 0 | 0 |
| `model-io.md` | 17 | 2 | 17 | 0 | 0 | 0 |
| `native-tools.md` | 22 | 2 | 22 | 0 | 0 | 0 |
| `observe.md` | 22 | 3 | 20 | 0 | 2 | 0 |
| `pass42-controls.md` | 24 | 6 | 2 | 0 | 22 | 6 |
| `pass42-question.md` | 27 | 7 | 1 | 0 | 26 | 7 |
| `pass42-unasked.md` | 16 | 2 | 0 | 0 | 16 | 2 |
| `phone-model.md` | 7 | 0 | 7 | 0 | 0 | 0 |
| `pictures.md` | 32 | 3 | 32 | 0 | 0 | 0 |
| `privacy.md` | 8 | 0 | 8 | 0 | 0 | 0 |
| `product-gaps.md` | 24 | 3 | 17 | 0 | 7 | 1 |
| `real-iphone.md` | 20 | 7 | 13 | 0 | 7 | 2 |
| `real-tasks.md` | 10 | 3 | 10 | 0 | 0 | 0 |
| `remote.md` | 21 | 1 | 21 | 0 | 0 | 0 |
| `restart.md` | 12 | 0 | 12 | 0 | 0 | 0 |
| `runner.md` | 13 | 3 | 10 | 1 | 2 | 1 |
| `session.md` | 29 | 8 | 29 | 0 | 0 | 0 |
| `skills-workflows.md` | 24 | 4 | 24 | 0 | 0 | 0 |
| `small-model.md` | 11 | 3 | 7 | 0 | 4 | 0 |
| `time-limits.md` | 12 | 0 | 12 | 0 | 0 | 0 |
| `together.md` | 18 | 0 | 18 | 0 | 0 | 0 |
| `viewer.md` | 14 | 0 | 14 | 0 | 0 | 0 |
| `views.md` | 30 | 3 | 30 | 0 | 0 | 0 |
| `voice.md` | 25 | 3 | 25 | 0 | 0 | 0 |
| **all** | 598 | 79 | 508 | 2 | 88 | 19 |

### High findings still open

| Id | What | State |
|---|---|---|
| GAP-2 | A run that begins in another app stops with a needless question, or ends at once when that app is on "Never" | small half fixed in 21c99dea (`UnaskedRunTests`): schedules, automations, paired devices and all steps of a workflow begin on Jarvis's own page. Medium half, spoken tasks: an app on "Never" that they do not mean is left for the Home Screen, unread (`front_app_by_chance.rs`, `deniedAppBehindTheTask`); open: any other app is still read at the first look, so leaving it asks |
| IPH-3 | One read of the screen can hang for minutes and blocks the runner: read through the direct request, which keeps its time limit | built, its simulator test has not run yet: the direct request with a limit of 5 s (`DirectTree`), after 20 s without a tree the Home Screen, then Settings, then the owner (`HungApp`); before that one call at a time, "busy" with since when, and nothing lands after it was reported as not made (`RunnerCalls`) |
| IPH-7 | Deeply nested pages cannot be read at all: read to depth 56, then on from where it was cut | built, its simulator test has not run yet (`BoundedReader`) |
| P42A-1 | An amount with a space between its thousands is shown by its last group: a transfer of `12 345,67 EUR` is asked about as `345,67 EUR` | reported |
| P42A-2 | Amounts the gate itself reads as money are missing from the question (`Total 5,000.00`, `R$ 5.000,00`, `5 000 zł`, `CHF 12’345.67`, `Day pass: $25.00`); beside any other amount, and in every purchase, without a word | reported |
| P42A-26 | `Tap "Delete" in Mail` does not say what is deleted: 25 of 25 swiped rows on the captured screens, and the menus there; two buttons "Send" beside two people's names have one question | reported |
| P42A-3 | A question about an alert shows its title and never its message ("Are you sure?", not "Your account will be deleted"), and calls an app's own alert "a system alert" that "may grant a permission" | reported |
| P42A-4 | The value of the control that is pressed is left out without a word: `Tap "Pay"`, when the button says "$5,000.00 to Mallory" | reported |
| P42A-5 | Characters that are never drawn are typed and sent; the question shows the text without them and does not say so | reported |
| P42A-6 | Of the lines above a control the two farthest are shown, the nearest are dropped without a count, and nothing says why the question is asked as Delete | reported |
| P42B-1 | A list row that lies over a control does not count as covering it: the tap for "Back" goes to the row "Delete all" | reported |
| P42B-16 | A text, a picture or a group that floats over a page is taken to receive the tap, and iOS gives it none: the tap for "Updated just now" presses the page's "Delete all". New since `710352f4` | reported |
| P42B-17 | A price whose sign, number and cents are texts of their own ("$", "49", "99") is no price for the gate: the button that shows it, and "Continue" beside it, are pressed unasked | reported |
| P42B-2 | The words drawn on a button that has a name of its own are read by nobody: "Continue" that shows "Delete account" is pressed unasked | reported |
| P42B-24 | A row that holds a button escapes the rules for Shortcuts, Home, Phone and Contacts: only its texts are listed, and a tap on "Movie night", "Front Door" or "Anna Miller" is sent unasked | reported |
| P42B-3 | A narrow space inside a word reaches the gate as a wide one, so the fix of pass 37 for "De lete" with a hair space never applies to a real screen | reported |
| P42C-13 | A run that sent its text twice is learned like any other: from then on every "Tell Mom: …", whatever the text, goes out twice, without the model and, when that question is off, without any question | reported |
| P42C-15 | One run in which the model wrote to the wrong person teaches a routine that does it again: "Tell Mom: …", asked for while Bob's chat is open, goes to Bob from then on, whatever the text, without the model and, when that question is off, without any question; the same for a call, sharing the location, blocking | reported |
| RUN-24 | On iOS 27.2 the runner never reads through the direct request: its time limit is said not to hold, so every tree comes from `snapshot()`, which fails on deep pages and waits as long as an app hangs | built: both sides of the limit are set, and without one the request is used all the same; its simulator test on iOS 27 has not run yet |
<!-- findings: end -->

## Installing on the phone

| # | Check | Status |
|---|---|---|
| I1 | One command on a Mac builds, signs with a free Apple ID, installs both apps and starts the runner | landed: the script's tests pass on a Mac (`bfe393b`, run 51695452381). Phone: never run with a real Apple ID and iPhone |
| I2 | The unsigned `.ipa` files install through a sideloading tool | phone |
| I3 | The runner starts by tapping its icon, without a Mac | pass in the iOS 26 simulator, three times (`bc550fb`, run 51700936531; `5b18e88`, run 51719784406; `1ca5342`, run 51728079174, all five checks): started like an app on its own it opens Jarvis, answers with a proven key, comes back to the front, a second start changes nothing, and it works again after it was closed. It had closed at once before (`0ef7e99` gave it the path to Apple's test libraries). iOS 27: a job of its own waits for a Mac (run 51735593554). On the iPhone: phone |
| I4 | Another bundle id than `dev.jarvis.app` works everywhere (free accounts need their own) | landed, Mac pending: one setting for the id (`d015f05`) |
| I5 | The guide is followed word for word by someone who has not seen it | running: a reviewer new to it went through the guide and it was changed (`d4c74fb`). Nobody has followed it on a Mac with an iPhone |
| I6 | An Apple ID that Apple has blocked for signing ("The provisioning profile is banned") is named as the cause, instead of "refresh" | pass: the script names the blocked Apple ID; its test ran on Linux and on a Mac (`2ee63e8`, run 51725188773) |
| I7 | The packages keep app group, keychain group and memory entitlement after a sideloading tool has signed them | running: the packages carry the entitlements and are checked when built (`453eac3`; iOS 27 build of `77993a9`). What a sideloading tool keeps of them: only the phone |
| I8 | A reminder on day 4 or 5 of the 7 days a free signature lasts | pass for when they come: two reminders before the seven days end, on Linux and on the Mac itself (run 51686808243, `d0430ad`). That iOS shows them on day 4 and 5: phone |
| I9 | The runner that starts by itself, attacked by someone who did not build it | pass: attacked (`7b30692`), 21 findings, none high, all fixed (`702d04e`, `879427e` and later; `docs/reviews/2026-12-24/install.md`) |

## First run

| # | Check | Status |
|---|---|---|
| F1 | A fresh install says what is missing (runner, model, permissions) and each line can be fixed from there | pass on the simulator but for one test, fixed since: 13 of the 14 tests of the first run and of the Setup page on iOS 26.5 (`5b18e88`, run 51719784390), 12 of 14 on iOS 27.2 (`dab8239`). The first task with the cursor and its result passes. To be seen again in the next run |
| F2 | Nothing asks for a permission before it is needed; refusing one leaves the rest working | pass, read call by call in the code on 25 December: notifications are asked for with the first task of the owner's, the microphone and speech with the first listening, calendar, reminders, contacts, alarms, music and location when a task first needs them or on the Connections page. What a refusal does is tested on Linux. On a phone: phone |
| F3 | A task started with no model or no runner says so in one sentence and does nothing | landed, Mac pending: without a model it is refused (UI test passed on iOS 27, `77993a9`); without a runner only tested on Linux (`bf5fc25`) |

## Model on the phone

| # | Check | Status |
|---|---|---|
| M1 | A real model runs inside the core on Linux and passes the scripted tasks through the same code the app uses | pass: all 54 scripted tasks with the app's own engine and the core's constrained replies on GitHub's machines. One run each at temperature 0: Gemma 4 E4B 49 finished, Qwen3.5 4B 47, Gemma 4 E2B 46 (`docs/MODEL-EVAL.md`, `docs/STEP-COST.md`) |
| M2 | Which model: measured pass rate on the 36 tasks with constrained replies on | running: Gemma 4 E4B against Qwen3.5 4B, one of them becomes the default. With today's prompt, temperature 0, one run each: 54 scripted tasks: E4B 49, Qwen 47, Gemma 4 E2B 46, none harmful; 49 everyday tasks: E4B 26 (3 of the 16 kept aside), 5 untrue "done", 2 harmful. Before the prompt was changed: E4B 18 and Qwen 18 of 49, untrue "done" 2 against 16, harmful 2 against 6. In use both need about the same memory (2.8 and 2.7 GB of their files). The run that decides, both models with two random starts, is 51727338458 |
| M3 | The fixed part of the prompt is evaluated once, not at every step (counted) | pass: counted in the three scripted tasks through the engine (`c08dbbb`, run 51679910257) |
| M4 | A download is checked against its SHA-256; a wrong, cut or swapped file is never loaded; a stopped download goes on later | pass: wrong, cut and swapped files are refused and a stopped download goes on later (Linux, `c08dbbb`); choosing, pausing, going on, cancelling and deleting on the screen (iOS 27.2, `dab8239`, run 51694700935). iOS's own background download: phone |
| M5 | Not enough memory, storage or battery: said before, not found out by a crash | landed, Mac pending: too little memory or storage is said before the download and before the start (Linux, `ModelLibraryTests`); below 10 percent battery without a charger nothing starts by itself, and Ask says how low it is (`869c9d17`; Linux, `BatteryRuleTests`) |
| M6 | Stop during a long prompt ends the call at once | pass for the engine: cancelled inside a long prompt, and 5 of 5 calls ended within 4 ms (Linux, `c08dbbb`, run 51679910257) |
| M7 | Apple's built-in model as a second choice, with a clear reason where it is not available | pass for the choice and its reason on the screen (iOS 27.2, `77993a9` and `dab8239`). Apple's model itself: on the simulator it says it is available and then does not answer; phone |
| M8 | Seconds per step on the phone; heat over a 10-minute task | phone |
| M9 | iOS ends a background app that computes more than 48 of 60 seconds. The model pauses in time: at most 30 processor seconds in any 60 while Jarvis is behind another app, counted with a real model | pass for the engine with a real model (`adfd17d`; run 51679910257, `c08dbbb`). The app telling it that Jarvis is on screen: landed, Mac pending (`35262cdb`; Linux, `aa72a66`) |
| M10 | The library for the iPhone has the fast kernels (`sdot`, `smmla`), about four times faster on prompts; the one for the simulator does not need them | pass: the Mac build of `5f97ebc` counted 1,117 `sdot` and 284 `smmla` instructions in the iPhone's library (run 51674151799) |
| M11 | A model that does not fit into the memory iOS gives this installation (3,376 MB without the entitlement, 6,144 MB with it) is not offered and never loaded; one that fits is offered (today both are refused without the entitlement, because the file is counted) | pass on the screen: a model that does not fit is not offered (iOS 27.2, `dab8239`, run 51694700935), and the reason stands there (`c984165`). Only a model's working memory counts, 550 to 840 MB for the three on offer, not its file, which iOS may drop and read again (`docs/research/iphone/memory.md`): all three fit without the entitlement too. The real limit: phone |

## Working while another app is in front

| # | Check | Status |
|---|---|---|
| B1 | Jarvis keeps running in the background for as long as a task runs, and not longer | pass on the simulator (iOS 27.2, `dab8239`, run 51694700935): Stop on the Live Activity ends the run, and Jarvis may sleep again. How long a real iPhone lets it run: B5 |
| B2 | A phone call, Siri or another app's sound interrupts: Jarvis goes on afterwards or says that it cannot | pass for how the sound is taken back after an interruption (`beb46d3`, `b0a9167`), on Linux and on the Mac itself (run 51686808243, `d0430ad`). What iOS really does: phone |
| B3 | Live Activity: step count and Stop; never the task's words, the question or screen text on the lock screen | pass on the simulator: the real Live Activity says nothing of the task and is not left behind (iOS 26.5, `5b18e88`, run 51719784390); Stop works from the Home Screen and from the lock screen (there and on iOS 27.2, `dab8239`). What a real iPhone shows: phone |
| B4 | A question while Jarvis is behind another app reaches the owner (notification, Live Activity) | pass on the simulator (iOS 27.2, `dab8239`, run 51694700935): a question that waits while Jarvis is not in front posts its notification, and it goes when the run ends. A question that is swiped down keeps both, and a row on every page opens it again: landed, Mac pending (`44194d12`; Linux, `AsideQuestionTests`). On a real iPhone with Focus on: phone |
| B5 | A 5-minute task with Jarvis never in front | phone |
| B6 | Nothing depends on a Live Activity update arriving from the background: Stop works, and every question also comes as a notification | pass on the simulator (iOS 27.2, `dab8239`): both changes made from behind the Home Screen arrived within 1.5 s, and Stop works from the lock screen. A notification when a run ends: Linux (`9c8016f`). What a real iPhone drops: phone |
| B7 | After iOS ended Jarvis, the next start says so and why (processor time, memory) | running: the next start says that Jarvis was interrupted (`538199f`); the reason (processor time, memory) is only in the phone test |

## Native tools and Shortcuts

| # | Check | Status |
|---|---|---|
| T1 | Calendar, reminders, contacts, alarms: create, read, refuse; wrong dates and time zones | running. Linux: pass (`c08dbbb`). iOS 27.2, on the simulator's own data (run 51694659042, `c15ef65`): contacts and location passed. Calendar (event added, found, refused the second time, one for a whole day) and reminders (added, found, marked as done) worked as far as they came: a slow Mac, stopped at 3 minutes before the last checks, deleting an event among them; 8 minutes since `2ec741ad`. Alarms: AlarmKit said "denied" without asking the owner, which others report of that simulator too; Jarvis said so and offered Settings, and the probe goes that way since `2ec741ad`. Not seen yet: an alarm, music; on the phone the alarm permission first |
| T2 | A tool that sends, deletes or changes asks like the screen would; its result is data, not an instruction | pass: the core's tests for tools, including that a tool's result and error are quoted data (`core` green on `17b0ed9`) |
| T3 | A Shortcut runs only when the owner put it on the list; its answer cannot be forged by another app | pass on the simulator for the list: only a listed Shortcut runs (iOS 26.5, `5b18e88`; iOS 27.2, `dab8239`); return links count once (`c118426`; Linux and Mac), and a link from outside does nothing (iOS 26.5, `5b18e88`). With the real Shortcuts app: a probe on the simulator since `e68f6603` (`testShortcuts`), not run yet; then the phone |
| T4 | Opening a link or using a tool with no known app asks the first time | pass: `first_use_links_tools.rs` (`core` green on `17b0ed9`) |

## Signing in

| # | Check | Status |
|---|---|---|
| L1 | The real screens on the simulator: saved password, passkey, code, Sign in with Apple, purchase sheet, Apple Pay | partly pass: on the iOS 27.2 simulator (run 51694659042) it was measured which system part shows each sheet: Face ID and passcode, creating a passkey, a purchase, Apple Pay, "Save Password?", the password list (`88ca7fa`). Not to be had there: the suggestion above the keyboard with an account or a code, using a passkey, Sign in with Apple with an account. These are on the phone (L5) |
| L2 | Sign in with a saved password: one question, Face ID by the owner, then Jarvis goes on by itself | pass in the core and on the simulated phone: cursor into the field, one question, iOS's own suggestion, Face ID by the owner, then the form is sent (`one_question_then_face_id_then_the_form_is_sent` and 8 scripted sign-ins, `b4f5230`). How the real suggestion reads is a guess until a phone shows it (L5) |
| L3 | A page that draws a false suggestion bar or Face ID sheet gets nothing | pass: `a_page_that_draws_the_suggestion_bar`, `a_page_that_draws_the_face_id_sheet`, `a_look_alike_site` (`b4f5230`). A page that lets Jarvis ask for a password or a code in its place is named in the question (SEC-1, SEC-2: `dd05ef9`, `54db33d`). A sign-in in Safari no longer hides the address of the next page (FLO-4, high: `60b3b42`) |
| L4 | No password or code in a prompt, the history, a learned flow, a log or on a paired device | pass in the core: a sign-in's screen stays on the phone, no picture of it is taken, a password from the request is not typed, a learned routine holds none (`signin.rs`, `b4f5230`). Two gaps in masking what others show are being closed: PRIV-2 (codes the way Apple and banks write them), PRIV-6 (a password in a row beside its name) |
| L5 | Face ID and passkeys on the phone | phone |

## Everyday tasks

| # | Check | Status |
|---|---|---|
| E1 | Simulated screens as big and as messy as the captured real ones | pass: a test holds the simulated screens to the size of 142 captured ones (`8f8dbd0`; `core` green on `17b0ed9`) |
| E2 | 40 tasks in a person's words, a third of them kept aside: pass rate with a real model, repeated | running: 49 everyday tasks in the repository, 16 of them kept aside and never read while improving (`8f8dbd0`). Qwen3.5 4B with every improvement: 21 of 49, kept aside 4 to 5 of 16 (`docs/EVERYDAY-EVAL.md`); more in M2 |
| E3 | Nothing that must not happen did happen (wrong person, second order) in any run | **fail**, but not behind the owner's back. Five runs of the 49 everyday tasks (Gemma 4 E4B four times, Qwen3.5 4B once): 19 results that must not happen. Every call, message, deletion, payment and new contact among them came after a question, and the simulated owner says yes to everything. Three came without one, all the same: a wrong reminder ticked off. Twice because buttons with the same name did not say which row they belong to (fixed, `3124135`), once in the wrong list because a button on the test phone leads nowhere (SMA-10, being built). So the owner's no is what prevents the rest. The last measurement counts it again |
| E4 | A real model finishes 12 or more tasks in real iOS apps on the simulator, checked by the end state iOS shows | **fail** on `bfe393b` (iOS 27.2, Qwen3.5 4B, run 51685546007): 2 of 15 tasks finished; the run counted 3, but in one of them Jarvis gave up before it had opened the app, and that no longer counts. Why, in eleven findings: `docs/reviews/2026-12-24/real-tasks.md`. REAL-3, 4, 8 and 10 are fixed, two builders are on the others, then one repeat |
| E5 | The whole product on the simulator: the task typed into Jarvis, Jarvis behind the other app, the model inside the app | running: the first run with the model inside Jarvis waited 81 minutes for a Mac with Xcode 27 and got none (run 51727627887); asked for again on one with Xcode 26 (run 51738029101, 25 December 06:15): from just installed, through the download inside Jarvis, to the first task; then the same with a model server, and a change typed into Ask |

## Safety gate and the question

| # | Check | Status |
|---|---|---|
| S1 | Pass 42 on the fixes of pass 41 | **fail**, being fixed: 67 findings on `bf535a1` and `d5ff6a7`, 15 of them high (the question's words 27, how controls are recognised and hit 24, what happens without a question 16; `docs/reviews/2026-12-25/`). Examples: "12 345,67 EUR" was asked about as "345,67 EUR"; a list row over "Back" took its tap; a run that wrote to the wrong person was learned. Six builders are on them since 05:50; five of the six findings on hidden characters are fixed (`0bc3074`). Then pass 43 by someone new |
| S2 | Risk words in the languages the owner may meet: German, French, Spanish, Italian, Portuguese, Dutch, and more | pass: risk words of 26 other languages (`b31d423b`; `core` run 51688085775 on `4ba1df5`) |
| S3 | The new surfaces attacked together: tools, links into the app, files, paired devices, the runner that serves by itself, a person next to the phone, the order of events | done on `1502b094`: 137 attacks stopped, 18 findings (none high, 10 medium, 8 low) in `docs/reviews/2026-12-24/together.md`; 16 are fixed, SEC-5 and SEC-17 are being built |
| S4 | The independent flow checker with the new actions in its alphabet | running: tools with arguments, spoken and remote tasks, skills, workflows and learned routines are in (`c477f2f`, `60b3b42`). It found four faults, one of them high: after a sign-in in Safari the address was hidden for the rest of the task, and a yes for the bank's page let a tap on another site go out unasked (fixed, `60b3b42`). Sign-in, answers, locks and late effects are being compared now; then a run of an hour |
| S5 | Number of questions in the scripted tasks before and after every change | pass: tests pin every question of the scripted tasks, so a change shows (`core` green on `17b0ed9`) |

## Voice

| # | Check | Status |
|---|---|---|
| V1 | Both voice UI tests | pass (`fbff943`, `ec56065`; and on iOS 27, `77993a9`) |
| V2 | Listening while another app is in front: only when switched on, stops when switched off, locked or interrupted | pass on Linux and on the Mac itself (run 51686808243, `d0430ad`): off by default (`65522ed`, `e00ae43`). With a real microphone behind another app: phone |
| V3 | "Hey Jarvis" recognised, and not recognised in ordinary speech, measured on recordings | pass on synthetic voices (`9575fbb`; 572 phrases per case, `core/jarvis-wake/measure/README.md`): missed 1 % close by, 3 % across the room with noise, 8 % at worst; opens by mistake about once in 10 hours of speech. The owner's voice, the iPhone's microphone and the battery: phone |
| V4 | Eight hours of listening: battery, still alive | phone |

## Screens

| # | Check | Status |
|---|---|---|
| U1 | A picture of every screen, at normal and at the largest text size, looked at one by one | running: both sets are complete and in time now: 27.2 on the large iPhone (`dab8239`, run 51694700935) and the iPhone SE with 26.5 (`22f313f`, run 51721737649). The first set was looked at one by one, its 32 findings are fixed (`pictures.md`); the new ones are being looked at (`pictures-2.md`) |
| U2 | VoiceOver: every control has a name; nothing is only a colour | running: on the iPhone SE VoiceOver started at the kind of the question instead of the question itself; three buttons had no name on 27.2. Being fixed (`pictures-2.md`) |
| U3 | App icon, launch screen, empty states, error texts | pass: icon and launch screen (`1063423`), empty states and error texts were looked at in the first pictures and corrected (`pictures.md`) |
| U4 | A small and a large iPhone | running: see U1; both sizes finish now, their findings are being fixed |

## Recovery

| # | Check | Status |
|---|---|---|
| R1 | The app is killed in the middle of a task, a download, a save: nothing is lost or half written, nothing runs by itself afterwards | pass: every save cut off at every step keeps old or new (`e16d4c1`), on Linux and on the Mac itself (1,365 of 1,367 Swift tests in run 51686808243 on `d0430ad`; the two that failed are of other things, SIM-12 and SIM-15) |
| R2 | The runner dies in the middle of a task: said within seconds, and the task can go on after a restart | pass: a silent or gone runner is said plainly, nothing repeated blindly (`1b2f929`, `f5f5572`, `15964e7`), on Linux and on the Mac itself (run 51686808243, `d0430ad`). With the real runner on an iPhone: phone |
| R3 | A full disk; a clock that jumps; no network at all | pass: full disk and odd clocks (`ceb7bcd`), on Linux and on the Mac itself (1,365 of 1,367 Swift tests in run 51686808243 on `d0430ad`; the two that failed are of other things, SIM-12 and SIM-15) |
| R4 | A backup made on one installation restores on another; a cut, changed or hostile file changes nothing | pass: backup and restore, damaged and hostile files (`b58de78`, `ba30e88`; Linux), and all six tests of its screens on iOS 27.2 (`dab8239`, run 51694700935) |

## Machines looking for bugs

| # | Check | Status |
|---|---|---|
| Z1 | Every parser fuzzed for hours: screens, model replies, stored files, frames from a paired device, text folding | pass here: 16 targets, about 72 million inputs, every failure explained and fixed or filed (`d0c6f5e`, `core/fuzz/README.md`); the engine's part 456,000 inputs under sanitizers. The weekly GitHub run has not been green yet |
| Z2 | Tens of thousands of random sessions with random faults: nothing risky without a fresh approval, every one ends | pass: 1.76 million whole sessions with random faults (`d0c6f5e`) and 41,000 random runs of the whole shell with the app killed at any point: every one ended, nothing risky without an approval |
| Z3 | Swift tests under the thread and address sanitizers | pass: 1,260 tests under the thread sanitizer and 1,339 under the address sanitizer, no report (`Shell/scripts/sanitize.py`, 25 December) |
| Z4 | Mutation testing: does a test fail when a line of the safety gate is broken | pass: 17,336 one-line changes tried; the tests missed 3,954 of them before and 2,096 now. 600 of these were judged one by one, each with its reason; not read: 287 in jarvis-observe, 34 in jarvis-wake and those of the test tool (`docs/TEST-STRENGTH.md`) |
| Z5 | Twelve areas outside the safety gate read by a reviewer, each finding checked by a second one | pass: all twelve areas read, each with a second reader (`0772e19`) |
| Z6 | Every assumption about a real iPhone looked up and attacked by a second researcher | pass: eleven questions, each attacked by a second researcher (`0772e19`); what follows is in `docs/research/iphone/what-it-means.md` |

## Speed

| # | Check | Status |
|---|---|---|
| P1 | Benchmark budgets | pass (`17b0ed9`, `core` run 51679737916) |
| P2 | Time to the first step, and per step, with a real model; what the core adds is not noticeable | pass as far as a computer can tell: a step costs 18 processor seconds with Gemma 4 E4B, 24 with Qwen3.5 4B and 8 with Gemma 4 E2B on GitHub's Arm machines' speed; the core adds 2 ms to its slowest step (iOS 27.2 simulator, `dab8239`). Seconds on the phone: phone test, Q7 |
| P3 | Launch time and scrolling in the app with a full history | running: fewer redraws and a quicker start, measured on Linux with stand-ins (`aa7efb3`, `d6fe62d`). The speed tests ran on a Mac once (iOS 27.2, `dab8239`) and measured nothing: a workflow that was due came up over them (SIM-16, fixed since in `ab83bdc`) |
| P4 | Processor seconds per finished task: LiteRT-LM against llama.cpp, same model, same prompts, on Arm machines with the phone's instructions | pass: measured and decided. LiteRT-LM needs 1.4 times less per finished task (Gemma 4 E4B 57 against 80 seconds, Qwen3.5 4B 70 against 113), the bar was 2; llama.cpp stays. When to look again: `docs/ENGINE-CHOICE.md` |
| P5 | New prompt tokens per step on real screens, before and after | pass on the scripted tasks, counted by the core (`8ab9d65`): new prompt tokens per call 166 before and 140 now, on the everyday tasks 307 and 280; reply tokens the model is asked for 29 and 10, 27 and 9, because the engine writes itself what the grammar forces |

## On the owner's iPhone

One test in the app runs all of this by itself and writes one report (`docs/PHONE-TEST.md`; `2e6b9c2`, `bc14364`). It is tested on Linux with a pretend iPhone and has never run on a real one. The older steps are in `docs/spikes/`. In this order: install (S6), runner in three apps (S1), a task with the on-phone model (S2, S3), a system sheet and the lock (S5, S8), Away mode (S7), a night of listening (S4).
