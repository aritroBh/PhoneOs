# Jarvis on a real iPhone: what the research means for the design

**Basis.** All eleven results are the versions corrected by a second person; none is a first version. The code and `docs/PLAN.md` are read as of commit 617b6ab (24 December 2026, 22:27 UTC). The branch moves fast: three items were fixed while I wrote, so check "open" again before you act. Nothing has run on a phone. No iPhone build has finished green yet, so it is not proven that Accelerate links there.

**Strength.** A = documented by Apple. S = reported by several people. O = one report. I = inference, mine or the researchers'. E = estimate. "Own code" = read in the repository.

**Do these first.** They need no phone:
1. A limiter for processor time in the engine. There is none (1.1).
2. Three changes in the runner: switch off XCTest's own answers to alerts, switch off its idle wait, read the tree with a time and depth limit (1.3 to 1.5, 1.7).
3. The search bar of iOS 27 in `hit.rs` (1.6).
4. In the engine: prompt pieces of 512 tokens, and llama.cpp's fix for memory that iOS 27 keeps counting (1.10).

## 1. What would break Jarvis on a real iPhone

Ranked by how surely it happens in the first days and how much it stops.

**1.1 iOS ends Jarvis when the model computes without pauses.** Part: engine, background running. Open.
- S: a background app is killed at 48 CPU-seconds within 60 seconds, on iOS 13 to 27.2.1: “48 seconds cpu time over 59 seconds (81% cpu average)” ([argo 3204](https://github.com/milad-alizadeh/argo-universal/pull/3204), iPhone 16 Pro). Playing audio is no shield: “48 seconds cpu time over 48 seconds (99% cpu average)” ([AudioBooth 440](https://github.com/AudioBooth/AudioBooth/issues/440)).
- S: it happened to three apps on this iPhone model ([xdripswift 799](https://github.com/JohanDegraeve/xdripswift/issues/799) on iOS 27; [MoMo](https://github.com/Miri-Labs/MoMo-Agent/blob/main/docs/implementation/asr-zh-en-evaluation-report-20261030.md) and [NovelSpeaker](https://github.com/limura/NovelSpeaker/blob/HEAD/NovelSpeaker/VoicevoxPrefetchThrottle.swift) on iOS 26), to two similar phone agents ([iphone-use-app](https://github.com/EliotAndres/iphone-use-app), [nanoMuse](https://github.com/nano-muse/nanoMuse/blob/HEAD/android/docs/ish-bg-cpu-governor-design.md)) and to llama.cpp itself ([alpharium](https://github.com/mrtint/alpharium/blob/HEAD/specs/090-ios-bg-auto-write/quickstart.md)).
- A: Apple documents the monitor but no current numbers: “iOS employs a CPU Monitor that watches background apps for excessive CPU usage and terminates them if they fall outside of certain limits” ([Energy guide](https://developer.apple.com/library/archive/documentation/Performance/Conceptual/EnergyGuide-iOS/WorkLessInTheBackground.html)).
- E: a typical 4B step keeps a thread busy for about 5 of 8 seconds, or 35 to 40 CPU-seconds a minute. A few long screens in a row cross the line. If iOS adds all threads together, two threads cross it in the first minute.
- Change: build the limiter of section 2. Own code: nothing reads thread time or heat, and the engine interface has no call for a budget.

**1.2 The runner does not start, or does not come back after a restart.** Part: installation, runner. Built, never tried.
- S: others start theirs by its icon with a free Apple ID: “Tap iCTRLUITests-Runner on the Home Screen” ([iCTRL](https://github.com/OpenMinis/iCTRL/blob/main/README.md), [iCTRL 18](https://github.com/OpenMinis/iCTRL/issues/18)). It needs Developer Mode, the switch Enable UI Automation ([device-mcp](https://github.com/tobiasstrebitzer/device-mcp)), Apple's developer disk image and the passcode.
- S: the form of the disk image decides whether it survives a restart. The older form does not; the newer one (iOS 26.4 on) stays until the next iOS update ([pymobiledevice3](https://github.com/doronz88/pymobiledevice3/blob/master/pymobiledevice3/services/cryptexd.py), [StikDebug](https://github.com/StikDebug/StikDebug/releases/tag/3.1.11)). After an iOS update the public copy can be missing for up to about a week ([StikDebug 464](https://github.com/StikDebug/StikDebug/issues/464)).
- S: a runner stuck in front (“Failed to background test runner within 30.0s”, code 10300) was seen with the Xcode 27 image on iOS 26; on real iPhones with iOS 27.0 to 27.3 starts passed, with one undiagnosed failure ([appium 22636](https://github.com/appium/appium/issues/22636), [driver 2985](https://github.com/appium/appium-xcuitest-driver/issues/2985)). So the risk is small on this phone.
- Change (installation): make Enable UI Automation and closing iPhone Mirroring steps of the first start. `docs/INSTALL.md` has them only in the table of messages (line 79). iPhone Mirroring takes over the passcode question ([iphone-cua](https://github.com/JoshD94/iphone-cua)).
- Change (plan): S1 steps 0 to 3 come before any other work on the phone. If the icon start fails, the next route is 5.1.

**1.3 A read hangs and blocks the runner.** Part: runner. The late commands are fixed, the hanging read is open.
- S: “XCTest main-thread work cannot be cancelled” ([agent-device 4826](https://github.com/callstack/agent-device/issues/4826)). One read took 92 s despite a limit of 10 s ([mobilecli 655](https://github.com/mobile-next/mobilecli/pull/655)). On some feeds “the entire agent stops answering” ([WebDriverAgent 1210](https://github.com/appium/WebDriverAgent/issues/1210)).
- Built today (TAP-8, da2b4cd, not yet run on a Mac): a command that waited behind a hung app is dropped once Jarvis has given up, and a command without an answer counts as unknown, not as failed. That matters because “retrying an already-landed tap fires it twice.” ([LoopCtrl](https://github.com/Souitou-iop/LoopCtrl/blob/main/LoopCtrlUITests/LoopCtrlUITests.swift)). Still open, own code: a tap that is already inside XCTest's idle wait lands late (1.5), and until a hung read ends the runner refuses new connections (TAP-2).
- Change: read through the private direct request. It kept its limit (5.007 s for 5 s, simulator: [iphone-use](https://github.com/leeguooooo/iphone-use/blob/main/docs/qa/2026-11-30-ax-timeout.md)); the public call that Jarvis uses ignores such a limit.

**1.4 XCTest answers alerts by itself.** Part: runner. Open. This is a safety fault, not only a reliability one.
- A: “On iOS XCTest handles interrupting elements if they have a cancel button or a default button.” ([WWDC20 10220](https://developer.apple.com/videos/play/wwdc2020/10220/)). I: an alert that appears between Jarvis's check and the touch can be answered without the owner.
- Change: set `doesNotHandleUIInterruptions` on every application object, as [WebDriverAgent](https://github.com/appium/WebDriverAgent/blob/master/WebDriverAgentLib/Categories/XCUIApplication%2BFBUIInterruptions.m) does.

**1.5 Waiting for "idle" can cost 26 s per tap.** Part: runner. Open.
- S: a tap with the keyboard up took 26 s, and 1.4 s without the wait ([iphone-control, case 61](https://github.com/Derrors/iphone-control/blob/main/docs/dev/regression-cases.md)); 7.6 s against 0.28 s in [LoopCtrl](https://github.com/Souitou-iop/LoopCtrl/blob/main/LoopCtrlUITests/ActionHandler.swift). After 16 s the runner gives up on such a tap, but it still lands.
- Change: switch the wait off once the test has begun and use an own check for a still screen (section 2).

**1.6 On iOS 27 the rule for covered controls is wrong on screens with a floating search field.** Part: core safety. Open.
- S: “iOS 27 wraps the floating search bar in a container that size.” ([phonedriver D188](https://github.com/hridaya423/phonedriver/blob/main/docs/decisions.md)). `hit.rs` 333 says a full-screen toolbar is no bar. On a recorded iOS 27 Settings screen the core then refuses the search field and allows two rows under the bar (the researcher's own run; the file has not changed since).
- S: taps up to 58 pt above the field and 34 pt beside or below it go to the bar ([case 152](https://github.com/Derrors/iphone-control/blob/main/docs/dev/regression-cases.md)), and “the app never receives the tap” ([agent-device 5829](https://github.com/callstack/agent-device/issues/5829)).
- Change: in a full-screen toolbar take the search field as the bar, plus 60 pt above and 34 pt at the sides and below. Give every other floating bar 32 pt. Use the [recorded trees](https://github.com/Derrors/iphone-control/tree/main/crates/ictl-ui/tests/fixtures) as tests. The first task of the phone test, Dark Mode in Settings, meets this screen.

**1.7 Deeply nested pages cannot be read at all.** Part: runner. Open.
- S, this iPhone model with iOS 27.2.1: “fails every snapshot tier with kAXErrorIllegalArgument” ([agent-device 5093](https://github.com/callstack/agent-device/pull/5093)); “past 62 the snapshot itself fails” ([core-mobile 4121](https://github.com/ava-labs/core-mobile/issues/4121)). Own code: the runner asks for the whole tree in one call.
- Change: direct request with depth 56, then further reads from the elements where it was cut.

**1.8 Typed text arrives incomplete and is reported as typed.** Part: runner. Partly built: the core reads the field back and corrects once.
- O, iOS 27.0, 16 of 16 tries: “delivers only the first 3–4 characters and then stops, while the call still returns success” ([Apple forum 849249](https://developer.apple.com/forums/thread/849249)). The reporter blames the disk image on the phone.
- O: sending the first character alone worked 40 of 40 times ([mason 107](https://github.com/EdgeApp/mason/pull/107)). S: every typing call hides the keyboard for about a second on iOS 27 ([appium 23140](https://github.com/appium/appium/issues/23140)).
- Change: first character alone, wait until the field shows it, then the rest. If text is still missing, clear the field and tap the visible keys. The present correction types the same way again.

**1.9 The silent sound stops, and iOS suspends Jarvis about 5 seconds later.** Part: background running. Partly built.
- S: “Audio continues for about 5 more seconds, then the app is suspended.” ([Apple forum 838683](https://developer.apple.com/forums/thread/838683)). Causes: accepted calls, alarms and timers ([musetric 1452](https://github.com/musetric/musetric/issues/1452)), Siri until its answer closes ([forum 826824](https://developer.apple.com/forums/thread/826824)), a missed call in another app ([poki 165](https://github.com/JosssphZhou/poki/issues/165)), headphones or CarPlay coming and going ([LoopFollow 745](https://github.com/loopandlearn/LoopFollow/pull/745)).
- Built: a new try every 2 s, the wish that ringing calls do not interrupt, a notification. Missing: section 2, table "Interruptions".

**1.10 Memory of an unloaded model stays counted on iOS 27.** Part: engine. Open. New finding.
- O, fixed by llama.cpp on 2 November 2026: “On iOS 27, after a model is freed, `phys_footprint` still includes the memory that ggml has just freed.” ([llama.cpp 31437](https://github.com/ggml-org/llama.cpp/pull/31437)). One unload and reload left about 525 MB too much, four up to 1,035 MB; a small test without llama.cpp showed the same ([llama.cpp 30556](https://github.com/ggml-org/llama.cpp/issues/30556)).
- Own code: the engine pins `llama-cpp-sys-2 =0.1.161`, which still has the old code. Version 0.1.162 has the fix but is not on crates.io, only on the [binding's main branch](https://raw.githubusercontent.com/utilityai/llama-cpp-rs/main/llama-cpp-sys-2/Cargo.toml). Since today Jarvis gives the model back whenever it rests behind another app with nothing to do, so almost every task is one more load.
- Built: before a load Jarvis asks iOS how much is left and tells the owner to close and reopen it if that is too little. So this ends in a refusal, not in a crash (I).
- Change: pin the binding to a commit of its repository, or patch the two `TARGET_OS_OSX` checks in `ggml.c` to `defined(__APPLE__)`. After each unload compare the footprint with the one before loading and log the difference.

**1.11 Apple blocks the Apple ID, or the tool refuses the runner.** Part: installation. Built.
- S: since about 22 July 2026 installs fail with 0xe8008024: “It follows the Apple ID, not the app, the certificate, the computer or the sideloading tool: it has affected Xcode too.” ([Sidelight](https://github.com/second-light/Sidelight/blob/main/docs/troubleshooting.md), [iloader 653](https://github.com/nab138/iloader/issues/653)). SideStore 0.7.0 refuses every test runner ([iCTRL 16](https://github.com/OpenMinis/iCTRL/issues/16), [iCTRL 19](https://github.com/OpenMinis/iCTRL/issues/19)).
- Built: the guide asks for a second Apple ID and names iloader. Another Apple ID means an empty Jarvis (I); the backup that landed today covers that. When Jarvis no longer opens it is too late to make one, so suggest it with the reminder on day 5.

**1.12 The runner is wrong about which app is in front.** Part: runner. Open.
- S: “it can keep saying 'foreground' for seconds after the home screen is up” ([LoopCtrl](https://github.com/Souitou-iop/LoopCtrl/blob/main/LoopCtrlUITests/ActionHandler.swift)). Own code: the runner believes the state of the last launched app before other signs.
- Change: ask iOS what lies at the point of the tap, directly before the event. That took 25 ms against 943 ms for the tap ([agent-device ADR 39](https://github.com/callstack/agent-device/blob/main/docs/adr/0039-pre-dispatch-admission.md)).

**1.13 The Live Activity stands still while Jarvis works.** Part: background running, plan. Open in the code.
- S: “liveactivitiesd refused 67 of 67 background updates” ([lyricar](https://github.com/jcandrade25/lyricar/blob/HEAD/docs/superpowers/specs/2026-12-06-live-activity-background-location-design.md), iOS 27.2.1; also [dingloop 2](https://github.com/gotgam100/dingloop/pull/2), [subwave 2404](https://github.com/perminder-klair/subwave/issues/2404)). The app gets no error. A background task around the update does not help (I, from Apple's iOS 26.1 code).
- Change: show only the running clock and Stop; send every question as a notification.

**1.14 "Hey Jarvis" hears nothing behind other apps.** Part: wake word, voice. Open; today it listens in front only, by design.
- A: “There's a privacy block in place that prevents recording sessions from activating in the background.” ([forum 816408](https://developer.apple.com/forums/thread/816408)). The silent sound does not change that ([Komz 85](https://github.com/Synapsr/Komz/pull/85)). S: some iPhones record only zeros at night ([forum 859006](https://developer.apple.com/forums/thread/859006), [SnoreTimeline](https://snoretimeline.com/support/troubleshooting)).
- Own code: `Microphone.stop()` stops the audio engine, so it cannot start again behind another app. The session does not mix. The recogniser is the old one, for which I found no report from the background.
- Change: start in front, keep the engine running and remove only the tap between two listens (8 of 8, iPhone 17 Pro: [M1K3 909](https://github.com/Round-Tower/M1K3/pull/909)); add `mixWithOthers`; use `SpeechTranscriber`; more than 2 s of exact zeros mean deaf: rebuild once, then tell the owner.

**1.15 The model turns ten times slower when memory is short.** Part: engine.
- O, iPhone 17 Pro: “the first/last 24 tokens averaged 215/2117 ms per token” ([BigMoeOnEdge 304](https://github.com/Helldez/BigMoeOnEdge/issues/304)). iOS had dropped mapped pages and read them again from flash. With about 1 GB of own memory the speed stayed.
- Change: keep Jarvis's own part near 1 GB; log page-ins and tokens per second at every step.

**1.16 The model fails the task.** Part: plan.
- Not found: any agent that runs its own model on an iPhone behind another app. On Android a 3B model finished 49.33 % of the tasks ([arXiv 2612.26032](https://arxiv.org/abs/2612.26032)). A 4B model with app actions reached 47.5 %, a 27B model that taps 42.1 % ([arXiv 2612.06285](https://arxiv.org/html/2612.06285)).
- Own runs with free replies (`docs/MODEL-EVAL.md`): Qwen3.5-4B 14 of 17, Gemma 4 E2B 0 of 17.
- Change: native tools and learned routines before taps. Do not choose E2B for its speed before the runs with constrained replies.

**1.17 Apple's own model stops answering behind another app.** Part: app model screen. The screen already says so.
- A: “excessive requests to the model made in the background might be throttled or canceled” ([forum 833642](https://developer.apple.com/forums/thread/833642)). Blocked after 7 calls ([emuqu 95](https://github.com/chrissharp80/emuqu/pull/95)) or about 12, and then “Only a fresh process resets it.” ([dictus 315](https://github.com/getdictus/dictus-ios/issues/315)); 14 passed on iOS 27.0.1 ([dictus 627](https://github.com/getdictus/dictus-ios/issues/627)).
- Change: decide one thing. `docs/PLAN.md` 235 wants llama.cpp to be able to answer every step; `docs/ARCHITECTURE.md` says nothing takes over.

**1.18 Some apps show almost nothing to the tree.** Part: runner. Open.
- S: 3 to 8 % of the content for one Chinese app's hot list, about 97 % for X ([iphone-use](https://github.com/CHU1PC/iphone-use)); for western apps I found no numbers.
- Change: text recognition on the picture when the tree is thin, before any image model. It takes about 0.26 s plus 0.1 s for the picture, 0.7 s for the whole call ([LoopCtrl](https://github.com/Souitou-iop/LoopCtrl/blob/main/docs/research/control-speed-accuracy.md)). Run one at a time: two at once blocked their runner.

**1.19 Heat.** Part: engine, background running. Open.
- O, A18 Pro on the charger with the CPU 65 % busy: state "serious" after about 5 minutes, replies 9 % slower after 10 minutes and 21 to 25 % after 14 to 16 ([Pic2PDF](https://github.com/younes-laaroussi/Pic2PDF/tree/main/research/data/fixed64/raw)). I, from Apple's policy files: at the two highest heat levels iOS withdraws the audio hold too.
- Change: read `thermalState`; numbers in section 2.

**1.20 The iPhone locks itself while the model thinks.** Part: runner. Open.
- S: “reading the screen is not a touch” ([phonedriver D56](https://github.com/hridaya423/phonedriver/blob/main/docs/decisions.md)). Pressing Shift every 10 s kept a phone with a 30 s auto-lock open.
- Change: the runner sends that key press during a task.

**1.21 iOS ends the runner for the same reason as Jarvis.** Part: runner. Open (INST-18).
- S: “48 seconds cpu time over 51 seconds (93% cpu average)” ([iphone-control 55](https://github.com/Derrors/iphone-control/pull/55)), caused by re-encoding screenshots. Own code: a full screenshot at every look (`XCUITestPhoneRunner.swift` 410).
- Change: a picture only when someone asked for it, as JPEG. The runner keeps to 30 CPU-seconds a minute too.

**1.22 HomeKit and Health tools would be missing in builds signed by iloader.** Part: tools. No such tool exists yet.
- O: “the free signers only turn on App Groups and Inter-App Audio.” ([DawnageDash 4](https://github.com/amxl07/DawnageDash/pull/4)). Builds signed by Xcode have them.
- Change: offer these tools only when the signature carries the right.

**Solved while the research ran:**
- The model list counted the whole file against the 3,376 MB and so refused both models; it no longer does (c984165). Its new numbers, 500 and 1,100 MB, were measured on Linux with pieces of 128 and without Accelerate. With pieces of 512 expect about 950 and 1,550 MB (E): measure again then, both still fit.
- Accelerate is on and Metal is out of the build (3acc48f; the binding does the opposite by default: [build.rs](https://github.com/utilityai/llama-cpp-rs/blob/main/llama-cpp-sys-2/build.rs)).
- A runner that lost its permission no longer shows "Connected" (c4a4a6d; the fault: “it keeps reporting ready even when every UI action fails Code=41”, [iphone-use](https://github.com/leeguooooo/iphone-use/blob/main/crates/server/src/runner.rs)).
- Nothing is drawn in the background (aa7efb3).

## 2. Rules for the engine and for staying alive

### Processor time

| Rule | Number | Source |
|---|---|---|
| Limit to assume | 48 CPU-seconds of one thread in any 60 s | S, 1.1 |
| Budget while another app is in front | 30 CPU-seconds in any 60 s; never above 36 | S: with 30 in 60, 25 kills in 8 nights became “0 in about 22 h” ([noop 2952](https://github.com/ryanbr/noop/pull/2952), iOS 27.0.1). An app paced to 60 % survived, at 75 % it was killed ([kuraa](https://github.com/theopen-institute/kuraa/blob/HEAD/docs/decisions/0812-kokoro-on-an-iphone.md), iOS 27) |
| What to count | The sum of all threads until the phone test says "per thread"; then the busiest thread | A: “A thread in the process used too much CPU over a short period of time.” ([EXC_RESOURCE](https://developer.apple.com/documentation/xcode/exc_resource)); Apple's kernel source: “if any one thread in the task” ([task_policy.c](https://github.com/apple-oss-distributions/xnu/blob/xnu-12377.121.6/osfmk/kern/task_policy.c)). The iOS 27 kernel is not published |
| Microphone open | also at most 7 CPU-seconds in any 15 s | S: the limit was 9 in 15 up to iOS 17 ([firebase 6424](https://github.com/firebase/firebase-ios-sdk/issues/6424)); newer kills while recording show 48 in 60 ([opengeni 6821](https://github.com/Cloudgeni-ai/opengeni/pull/6821)) |
| When to measure | before every prompt piece and every reply token: each thread's time (`task_threads`, `THREAD_EXTENDED_INFO`) and `getrusage` | I |
| How to wait | with a GCD timer, not `Task.sleep` | O: “a 10s bound measured firing at ~42s on device” ([OpenMinis](https://github.com/OpenMinis/OpenMinis/blob/HEAD/src/ios/Agent/BrowserUse/BrowserUseManager.swift)) |
| Read the real limit at start | `proc_get_cpumon_params`; budget = 60 % of percent × seconds; refused: assume 80 % of 60 s | I, private call: [libproc_internal.h](https://github.com/apple-oss-distributions/xnu/blob/xnu-12377.121.6/libsyscall/wrappers/libproc/libproc_internal.h) |
| After a kill for CPU | halve the budget and tell the owner | I. iOS 27 counts such ends: [highCPUTerminationCount](https://developer.apple.com/documentation/metrickit/backgroundterminationmetric) |
| No exemption for | playing audio, charging, low priority, sideloading | S: “an app in the background that takes over 80% of one core over 60 s is killed, playing audio or not” (kuraa, above); [reynard 539](https://github.com/minh-ton/reynard-browser/issues/539) |
| Test only without Xcode | the debugger lifts the limit | A: “part of what LLDB does is disable most of the normal watchdog systems” ([forum 675166](https://developer.apple.com/forums/thread/675166)) |

### Threads and prompt pieces

| Rule | Number | Source |
|---|---|---|
| Threads | 2; 4 only if the limit counts per thread and they bring 1.4 times the speed | O: 2 threads gave 79 to 92 % of the best reply speed, 4 were fastest, 6 slower ([arXiv 2505.06461](https://arxiv.org/abs/2505.06461), iPhone 15 Pro) |
| Fresh thread for every call | built (`calls.rs`); attach no lasting thread pool. A margin, not a permission to go over the budget | llama.cpp then says “Threadpool is not specified. Will create a disposable threadpool” ([ggml-cpu.c](https://github.com/ggml-org/llama.cpp/blob/master/ggml/src/ggml-cpu/ggml-cpu.c)) |
| Accelerate's own threads | `BLASSetThreading(BLAS_THREADING_SINGLE_THREADED)` at the start of every call; measure both ways | I: llama.cpp passes its thread number to other libraries, not to Accelerate ([ggml-blas.cpp](https://github.com/ggml-org/llama.cpp/blob/master/ggml/src/ggml-blas/ggml-blas.cpp)). A: “This setting is per thread” ([Apple](https://developer.apple.com/documentation/accelerate/blassetthreading(_:))) |
| Prompt piece | 512 tokens; 256 with the microphone open; today 128 (`llama/mod.rs` 38) | I from ggml-blas.cpp: every piece converts all weights again, so 1,500 new tokens cost 12 conversions instead of 3. The published speeds used 512. The reason given for 128, a quick Stop, does not need it: a cancelled call waits for one matrix product, well under 0.1 s at 512 tokens with a 4B (E) |
| Smallest piece for Accelerate | 32 tokens | “const int64_t min_batch = 32” (same file) |
| Scores | only for the last token (built, `n_outputs_max = 1`) | I: for 32 tokens or more Accelerate would convert the output matrix too, 1.5 to 2.5 GB (calculated) |
| Step size | at most 1,000 new prompt tokens, 40 to 100 reply tokens | I. Own replay: median 242 new tokens (highest 1,098), replies 23 to 30 |
| Time limit of a step | 60 s for a 4B, 30 s for 2B and smaller; today 180 s | I |

### Memory

| Rule | Number | Source |
|---|---|---|
| iOS ends the app at | 3,376 MB; 6,144 MB with the entitlement; the same in front and behind | S ([bitwarden 1998](https://github.com/bitwarden/ios/issues/1998), [callstack ai 331](https://github.com/callstackincubator/ai/pull/331)). A: “The footprint limit is the same in the foreground and the background.” ([WWDC20 10078](https://nonstrict.eu/wwdcindex/wwdc2020/10078/)) |
| Jarvis's own counted memory | about 1 GB, never above 2,700 MB. Built: four fifths of the limit less 150 MB, so about 2,560 MB; with the entitlement that rule allows about 4,770 MB, too much | O (1.15); 2,700 is 80 % (I). A 17 Pro ended an app that held 4.6 GB under a 6 GB limit ([BigMoeOnEdge 312](https://github.com/Helldez/BigMoeOnEdge/pull/312)) |
| The model file | mapped, not copied, no `mlock`, one model at a time (built) | A: “Clean memory doesn't really count.” ([WWDC18 416](https://nonstrict.eu/wwdcindex/wwdc2018/416/)); S: “Repack with mmap doubles ram usage on arm” ([llama.cpp 19578](https://github.com/ggml-org/llama.cpp/issues/19578)) |
| Fit test before a model is offered | in front: load, evaluate one full piece, stay under 80 % of the limit | I |
| On a memory warning | drop pictures and caches, start no load; giving the model back helps little until 1.10 is fixed | I |
| Before a run | touch the whole file once in front; after the camera or a game the first token takes 2.5 to 5 s longer (E) | I from BigMoeOnEdge 304 |
| At the end of a run | give the model back first, then stop the sound | I |
| Log at every step | footprint, limit, page-ins, tokens per second | I |

### Heat

| State | What Jarvis does | Source |
|---|---|---|
| nominal, fair | 30 CPU-seconds a minute; plan with 75 % of the cool speed | O, 1.19 |
| serious | 20 CPU-seconds a minute | I |
| critical | save, bring Jarvis to the front, stop | I: iOS may withdraw the audio hold |

### Interruptions

Three rules hold for all of them. Start the sound in front and open the other app only after `play()` returned true; A: “ONLY activate your audio session in the foreground.” ([forum 826462](https://developer.apple.com/forums/thread/826462)). Behind another app never call `setActive(false)` and never choose a category that does not mix; A: only a mixing session may start there ([cannotInterruptOthers](https://developer.apple.com/documentation/coreaudiotypes/avaudiosession/errorcode/cannotinterruptothers)). Hold one background task for the whole run: by Apple's code its 30 s start when the sound is lost (I; an Apple engineer said otherwise in 2024: [forum 764762](https://developer.apple.com/forums/thread/764762)). Until the phone shows it, renew it every 10 s: end, then begin. Today `KeepAlive.swift` gives it back after 5 s.

| Event | What iOS does | What Jarvis does |
|---|---|---|
| Interruption begins | about 5 s until suspension (S, 1.9); a restart within about 1.5 s can be refused ([forum 739647](https://developer.apple.com/forums/thread/739647)) | save, pause the model, first try after 2 s, then every 2 s, each time with a new player |
| Interruption ends | the notice may never come. A: “There is no guarantee that a begin interruption will have a corresponding end interruption.” ([Apple](https://developer.apple.com/library/archive/documentation/Audio/Conceptual/AudioSessionProgrammingGuide/HandlingAudioInterruptions/HandlingAudioInterruptions.html)) | do not wait for it; if it comes, restart at once |
| Call rings or is declined | nothing, if calls show as a banner. A: “The system only interrupts the audio session if the user accepts the call.” ([Apple](https://developer.apple.com/documentation/avfaudio/avaudiosession/setprefersnointerruptionsfromsystemalerts(_:))) | setup asks the owner for the banner style |
| Alarm or timer | silent as long as the banner shows, 17 to 25 s (S, musetric 1452) | as above; before a step that sets a timer or starts a call: save and expect it |
| Siri | the end comes when Siri's answer closes (S, forum 826824) | keep trying |
| Headphones, Bluetooth, CarPlay | the player stops without notice and `isPlaying` stays true (S, LoopFollow 745) | new player after every route change except a category change; compare `currentTime` twice, 0.3 s apart |
| After a call in the car | restart failed about half the time ([forum 810282](https://developer.apple.com/forums/thread/810282), O) | the runner brings Jarvis to the front |
| Audio service restarts | session and player are void (A: [Apple](https://developer.apple.com/documentation/avfaudio/avaudiosession/mediaserviceswereresetnotification)) | build both again |
| Jarvis silent for 5 s | suspended or ended | the runner touches nothing more and brings Jarvis to the front, but not during a call |
| Jarvis was ended | processor time, memory, a crash, a restart | state is saved before every action; say what happened; look before going on; never repeat the last touch unseen; ask for approvals again |
| Microphone after a call | came back by itself in 3 of 4 calls ([dictus 803](https://github.com/getdictus/dictus-ios/pull/803)) | try after 1, 3, 7, 12 and 20 s, then tell the owner |

### Runner

| Rule | Number | Source |
|---|---|---|
| Reading the tree | 5 s limit, first read after a start 20 s; depth 56, 50 children per element, then 200 | S: 1.3, 1.7; [sim-mirror 126](https://github.com/AndrewKochulab/sim-mirror/pull/126); child numbers I |
| Too deep | on “kAXErrorIllegalArgument” 56, 40, 24, 12 | S, 1.7 |
| No tree for 20 to 30 s | press Home, open Settings from a second thread, then ask the owner to close and open the runner; a restart of the iPhone comes last | S from computers: opening another app freed it 4 of 4 times (WebDriverAgent 1210); nobody has reported doing it from the runner itself |
| Still screen | two pictures 150 ms apart, quiet for 0.6 s, at most 2 s; today a fixed 700 ms | I |
| Touch | hold 0.2 s | S, simulators: “a 0.2s hold registers every time (25/25)” ([XCUITestKit](https://github.com/RISCfuture/XCUITestKit/releases/tag/1.0.0)); the normal tap holds 67 ms |
| First touch in an app that was closed | not before about 2.8 s | O: “At 1.5 seconds after launch, 0 of 3 taps opened the conversation. At 2.8 seconds or later, 12 of 12 did.” ([poki](https://github.com/JosssphZhou/poki/blob/main/docs/verification.md)) |
| Visibility | compute it from the frames, never ask XCTest | S: 25.0 s against 2.4 s for the same screen ([maestro-runner 266](https://github.com/devicelab-dev/maestro-runner/pull/266)) |
| Loops | wait 250 ms after a failure, double up to 5 s | S: a loop “spun XCTest at 100% CPU for 48s until iOS killed the runner” ([iCTRL](https://github.com/OpenMinis/iCTRL/blob/main/iCTRLUITests/ActionHandler.swift)) |

## 3. What a free Apple ID allows

| What | Free Apple ID | Strength and source | For Jarvis |
|---|---|---|---|
| Signing time and places | 7 days; 10 App IDs, 3 devices, 3 apps per iPhone | A: “You can register up to 10 App IDs, which expire after 7 days.” “You can install up to 3 apps per device.” ([Apple](https://developer.apple.com/help/account/basics/about-your-developer-account)) | two places used; a store app takes the third |
| Extensions | cost an App ID, not an app place | S ([AltStore](https://faq.altstore.io/altstore-classic/app-ids)) | the widget extension is fine |
| First start | needs internet | A: “If the device can't successfully make a connection, the app may not launch.” ([Apple](https://developer.apple.com/help/account/provisioning-profiles/provisioning-profile-updates/)) | in the guide already |
| Being blocked | happens since July 2026, without a reason | S, 1.11 | second Apple ID only for signing |
| App groups, background modes, data protection, Keychain sharing, Maps | yes | A ([table](https://developer.apple.com/help/account/reference/supported-capabilities-ios/)) | in use |
| HomeKit, HealthKit | yes in builds signed by Xcode; not with iloader, AltStore, SideStore | A (table), O (1.22) | offer only when the right is there |
| Push, SiriKit, Time Sensitive notifications, Associated Domains, iCloud, Network Extensions and an own VPN, WeatherKit, App Attest, NFC, Sustained Execution, Extended Virtual Addressing | no | A (same table, no tick) | never add these entitlements; signing would fail |
| Widgets, Live Activities without push, controls, App Intents | yes | S: shipped in free-signed apps ([lyricar](https://github.com/jcandrade25/lyricar/blob/HEAD/docs/superpowers/specs/2026-12-06-live-activity-background-location-design.md); control: [t3code-voice 48](https://github.com/thomaseude/t3code-voice/issues/48)) | in use |
| Alarms (AlarmKit) | yes | O: “a free Apple ID is enough” ([alarm](https://github.com/manaspaldhe12/alarm)) | rings in silent mode and Focus (A: [AlarmKit](https://developer.apple.com/documentation/alarmkit/scheduling-an-alarm-with-alarmkit)) |
| Calendar, reminders, contacts, speech, microphone | yes, only iOS's own question | I: no such row in the table | in use |
| Apple's on-device model | yes | O: “In a free-signed AltStore install on iOS 27.2, the model reported” itself available ([CollectionMaxxing](https://github.com/coryfinnegan/CollectionMaxxing/blob/main/docs/12-decision-log.md)) | optional |
| 6,144 instead of 3,376 MB | yes with Xcode, AltStore 2.2 or newer, iloader; lost with SideStore 0.7.0 | S: “A free team can enable it.” ([nxnative 30](https://github.com/seedds/nxnative/issues/30)); [SideStore 1616](https://github.com/SideStore/SideStore/issues/1616) | read the limit at every start |
| XCUITest runner | yes with Xcode, iloader, SideStore Nightly; not with SideStore 0.7.0 | S, 1.11 | iloader or Xcode |
| Continued processing task | yes | S: “signs and runs on a free Personal Team” ([emailzip](https://github.com/leesunjae99/emailzip)) | not needed |
| Graphics chip behind another app | no | O: “a free personal team cannot sign it” ([continued-task](https://raw.githubusercontent.com/mahdidavoodi7/react-native-continued-task/master/README.md)) | no loss: this iPhone is not known to have it |
| Neural Engine behind another app | needs an entitlement (A: [Apple](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.background-tasks.continued-processing.inference)); for free accounts not found | not found | compute on the processor |

## 4. Engine choice

**Yes: llama.cpp on the processor, with Accelerate, is the right engine today.**
- Only the processor works behind another app. The graphics chip is refused: “Insufficient Permission (to submit GPU work from background)” ([llama.cpp 16998](https://github.com/ggml-org/llama.cpp/issues/16998)); A: “that won't help on the iPhone (it's not available there)” ([forum 807957](https://developer.apple.com/forums/thread/807957)). Apple's own model gets blocked (1.17).
- LiteRT-LM is not twice as cheap, which was the bar for building it in. Own replay of 14 recorded steps on Arm servers, 2 threads, without Accelerate ([run 51669198080](https://github.com/aritroBh/PhoneOs/actions/runs/51669198080); it is marked as failed because a third variant, KleidiAI, did not start; both engines below finished all 14 steps):

| Model | CPU-seconds per step, median: LiteRT-LM / llama.cpp | Factor |
|---|---|---|
| Qwen3.5-4B | 22.3 / 32.2 | 1.4 |
| Qwen3.5-2B | 8.2 / 15.7 | 1.9 |
| Gemma 4 E2B | 7.5 / 7.3 | 1.0 |

- On the iPhone Accelerate takes most of the prompt part of that gap away (I).
- LiteRT-LM held 3,057 MB of its own with Qwen3.5-4B in that run, too close to the 3,376 MB at which iOS ends the app (I). The built-in engine holds 414 MiB (`LocalModelCatalog.swift`, Linux). Others needed the memory entitlement or a changed build for LiteRT-LM ([mtfum](https://zenn.dev/mtfum/articles/ios_memory_entitlements?locale=en)). It also gives different replies to the same input on SME2 chips with several threads ([LiteRT-LM 4145](https://github.com/google-ai-edge/LiteRT-LM/issues/4145)).
- Its speed on a 17 Pro processor is good: 532 / 25 tokens per second with E2B ([model card](https://huggingface.co/litert-community/gemma-4-E2B-it-litert-lm)). Keep it as the measured second choice.

**What to switch on**

| Setting | State |
|---|---|
| Accelerate on, Metal off, `op_offload` off, KleidiAI off, dotprod + i8mm + fp16 | built; no finished iPhone build yet |
| Weights mapped, not copied | built |
| System prompt kept between steps | built; it cuts the new tokens per step from 880 to 242 (median, own replay) |
| Replies held to a grammar | built |
| Limiter | open (section 2) |
| Prompt pieces of 512 | open |
| llama.cpp with the fix for iOS 27 | open (1.10) |
| Accelerate held to one thread | open; measure first |

**Seconds per step, all estimates (± 25 %), phone cool, Accelerate, 512-token pieces.** They come from published speeds in front with 4 threads (iPhone 17 Pro Max, [PocketPal](https://pocketpal.dev/leaderboard/results): Gemma 4 E2B 191 / 20 tokens per second, Qwen3.5-4B Q8_0 79 / 5.3), not from Jarvis:

| Model | Typical recorded step (242 new, 24 reply) | 700 new, 40 reply | 1,500 new, 40 reply | Longest recorded (1,098 new) |
|---|---|---|---|---|
| Qwen3.5-4B Q4_K_M | 5 | 11 | 19 | 14 |
| Gemma 4 E2B | 2.5 | 6 | 10 | 7 |
| 1.7B | 2 | 5 | 8 | 6 |
| 4B without Accelerate, for comparison | 15 | 40 | 82 | 60 |

With 30 CPU-seconds a minute and two threads that is about 6 typical 4B steps a minute if iOS counts per thread, about 3 if it counts all threads together. Model: stay with Qwen3.5-4B Q4_K_M; test Qwen3.5-2B and E2B with constrained replies before changing.

## 5. Better ways

**5.1 One app that holds the automation session itself.** S: Poki does it by default: “without being launched as a test host” ([poki](https://github.com/JosssphZhou/poki/blob/main/docs/single-bundle.md), AGPL-3.0, read only), and so do [LoopCtrl](https://github.com/Souitou-iop/LoopCtrl/blob/main/docs/runner-merge-spike.md) (Apache-2.0) and [pi-mobile](https://github.com/geminixiang/pi-mobile/pull/5) (MIT). It saves an app place, the key, the port and the runner's start. Price: a crash of Jarvis ends the automation too, `XCUIApplication` is not available in the direct form, and the passcode is still asked. `docs/JARVIS-RUNNER.md` 4c keeps it as the plan if the runner app fails. I would give it one day now, because 1.2 is the most fragile part of the design.

**5.2 Direct tree request, ready-made touch events and a hit test instead of XCTest's normal calls.** One change that answers 1.3, 1.4, 1.5, 1.7 and 1.12. iCTRL sends its events this way, “~280ms taps” ([iCTRL](https://github.com/OpenMinis/iCTRL/blob/main/README.md)).

**5.3 Actions before taps.** 1.16 shows why. iOS 27 added Shortcuts actions for Messages, Photos and Reminders, and "Get What's On Screen" now returns structured data ([Apple](https://support.apple.com/en-us/149045)). That one can hand a screen to Ask Jarvis without the runner (I).

**5.4 Several steps in one reply, each with the result it expects.** S: five taps “took 438 ms in one tap_points call against about 2.9 s as five tap calls” ([stardive](https://github.com/DanielOu1208/stardive)). The model's turn is the expensive part, so forms and known menus gain most (I).

**5.5 A recording control.** S: a control whose intent is both `AudioRecordingIntent` and `LiveActivityIntent` opens the microphone without opening the app: “One press starts a recording, the next stops and saves it, even when the phone is locked.” ([huske 133](https://github.com/tiagomoraes/huske/pull/133), iOS 27.3; [avibe 4033](https://github.com/avibe-bot/avibe/pull/4033)). It needs a Live Activity and a session that mixes. This is the hands-free entry without an open microphone all day.

**5.6 A muted microphone that stays ready.** O: “10/10 keyboard starts from the background, 47-113 ms from press to first sample, and no orange dot at rest.” ([dictus 799](https://github.com/getdictus/dictus-ios/pull/799)). Good for spoken answers to Jarvis's questions during a task, not for a wake word.

**5.7 The runner holds Jarvis awake.** O: a private request to Apple's test service kept an app running for 5 min 40 s behind another one on an iPhone 17 Pro with iOS 27.3 ([poki RUN.md](https://raw.githubusercontent.com/JosssphZhou/poki/main/experiments/background-ax-probe/RUN.md)). Worth building as the rescue for 1.9.

**5.8 Start the runner in the background through the iPhone's developer service.** S: the most reliable start, also on a locked phone ([iphone-control](https://github.com/Derrors/iphone-control/blob/main/docs/dev/wda-dependency-research.md), section 8). It needs a connection to the phone's own services, so it comes after 5.1.

**5.9 A Shortcut started by Jarvis's own notification.** O, iOS 27: the app “sends a notification to itself that contains the name of the shortcut” ([MacStories](https://www.macstories.net/ios/deflector-turns-ios-27-notification-triggers-into-a-shortcut-launcher/)). The owner switches the automation on once.

**5.10 Let the kernel pause a thread instead of ending the app.** I: `proc_setthread_cpupercent` gives a thread its own limit (private, libproc_internal.h above). Nobody has shown it in an iOS app; try it only after the limiter works.

## 6. Corrections to `docs/PLAN.md`

Line numbers and old wording are those of commit 617b6ab (the file has not changed since 21:45 UTC). "Add" means the old text stays.

| Line | Old text | New text | Source |
|---|---|---|---|
| 18 | «iOS refuses to open it from the background.» | iOS refuses to open it from the background, except through a control whose intent is both `AudioRecordingIntent` and `LiveActivityIntent` (two reports). | 5.5 |
| 21 | «Runner keeps running with display off **[U]**, but cannot enter a passcode.» | Others report that a runner started by its icon goes on with the display off; ours is untested. Jarvis does not enter the passcode, by decision. | S: “screen sleep does not stop the runner” ([iCTRL](https://github.com/OpenMinis/iCTRL/blob/main/README.md)); [poki 940](https://github.com/JosssphZhou/poki/pull/940) |
| 23 | «5 to 11 seconds a step, estimated» | about 5 seconds for a typical step with a 4B model, 11 with 700 and 19 with 1,500 new tokens (estimates) | section 4 |
| 31 | «Worth testing as an extra voice entry (3.3).» | Not for the main build, see 3.3 point 7. | row 210 |
| 54, 55 | «Loopback VPN app + Developer Disk Image mount» / «(lets the phone start its own test session)» | Developer disk image, mounted from a computer / (a loopback VPN only for mounting or renewing on the phone itself) | S: “tunnel is only required for DDI mounting and SideStore installs/refreshes” ([helper](https://github.com/JuniusYou/sidestore-ictrl-win-helper)) |
| 63 | «It serves when its icon is tapped, without a Mac.» | It is built to serve when its icon is tapped, without a Mac. Others do this with a free Apple ID; ours has not run on a phone. | 1.2 |
| 67 | «On iOS 27+ pairing happens on the phone, so no computer at runtime **[U]**. One tap to remount after reboot. Runs with screen off **[U]**.» | On iOS 27 the phone can pair with itself. Remounting after a restart is needed only for the older image form. The runner now lives inside the app itself. | S: [StikDebug pairing](https://github.com/StikDebug/StikDebug/blob/main/PAIRING.md), 1.2, 5.1 |
| 73 | «two projects ship a single app that opens the automation session itself, without a second app, key or port. It would save one of the three app places and the runner's start» | three projects run the automation session inside one app: Poki (AGPL-3.0, read only), LoopCtrl (Apache-2.0), pi-mobile (MIT). It saves an app place, the key, the port and the runner's start. The passcode is still asked, and a crash of Jarvis ends the automation | 5.1 |
| 77 | «iOS asks for the passcode after a restart and when a session starts 8 hours or more after the last entry.» | iOS asks for the passcode when a session starts after a restart, after a new installation, or about 8 hours after the last entry (one phone: never up to 7.7 h, almost always from 8.1 h). Some phones ask at every start. Unlocking the phone does not renew it. | O: [tapwright](https://github.com/BO5AMIS/tapwright/blob/main/tapwright/device.py); S: [iphone-cua](https://github.com/JoshD94/iphone-cua), [agent-device 5432](https://github.com/callstack/agent-device/issues/5432); A: “roughly once per day” ([forum 693273](https://developer.apple.com/forums/thread/693273)) |
| 78 | add | A page nested deeper than 56 to 64 levels cannot be read in one call at all. | 1.7 |
| 80 | «Verify the field value after typing.» | Read the field back (only the first 512 characters come back). If text is missing, clear the field and tap the visible keys; typing again can fail the same way. | 1.8; S: [Appium](https://appium.github.io/appium-xcuitest-driver/11.17/troubleshooting/element-lookup/) |
| 82 | «Holding both volume buttons ends the session: the kill switch that always works.» | Holding both volume buttons ends the session. The runner's process goes on and answers; Jarvis notices at its next look (built). | S: “it keeps reporting ready even when every UI action fails Code=41” ([iphone-use](https://github.com/leeguooooo/iphone-use/blob/main/crates/server/src/runner.rs)) |
| 85 | «No signing, works on any app» | No signing, works on most apps | O: “DingTalk's clock-in refused taps sent through the board” ([esp32-iphone-agent](https://github.com/onehumanbeing/esp32-iphone-agent)) |
| 91 | «visible, hittable elements only» | only elements whose frame is visible (XCTest is never asked for visibility) | section 2, Runner |
| 93 | «screenshot with numbered overlays (set-of-marks), VLM picks a number» | text recognition on the picture first; an image model only when that fails, because reading one picture on the processor took about 24 s on an iPhone 18 Pro | 1.18; O: [edge-compat](https://github.com/john-rocky/edge-compat/blob/main/cards/mage-vl-cowork/CARD.md) |
| 101 | «HomeKit, MusicKit, Photos, HealthKit» | HomeKit and HealthKit (only in builds signed by Xcode), MusicKit, Photos | 1.22 |
| 102 | add | From iOS 27 on a Shortcuts automation can also start on a notification that Jarvis sends itself (one report). | 5.9 |
| 113 | add | Siri, alarms and timers stop it, and on some iPhones it records only silence at night. | S: 1.14, [Nightsnore](https://nightsnore.com/faq) |
| 115 | «Cannot open the microphone behind another app; opens Jarvis.» | An App Intent opens Jarvis. A recording control can open the microphone without opening it, also on the locked phone (two reports). | 5.5 |
| 120 | «It costs about 4 % battery an hour (one report)» | Its battery cost on this iPhone is unknown (4 % an hour was measured on an iPhone 15 with a muted web video) | O: [firefox-ios 36263](https://github.com/mozilla-mobile/firefox-ios/issues/36263) |
| 165 | «Runner stays alive **[U]**; read-only work continues **[U]**.» | Runners started by their icon went on reading with the display off (three projects). Held by Xcode they lost the permission at the lock. | S: iCTRL (row 21), [iphone-control D18](https://github.com/Derrors/iphone-control/blob/main/docs/decisions.md); [device-mcp](https://github.com/tobiasstrebitzer/device-mcp) |
| 172 | add | During a task the runner presses a key without meaning every 10 s, because reading the screen does not count as use. | 1.20 |
| 193 | «No known way.» | One project does it since 9 December 2026: it types a stored passcode through a session that is already open. That answers neither iOS's question at the start of a session nor the first unlock after a restart. Jarvis does not do it, by decision. | O: [poki 940](https://github.com/JosssphZhou/poki/pull/940) |
| 195 | «Both runners claim the server keeps running with the screen off. Unverified for a full passcode lock.» | As in line 165; ours is untested. | row 165 |
| 199 | «The runner needs its disk image mounted again» | The older form of the disk image has to be mounted again, the newer one (iOS 26.4 on) not | 1.2 |
| 200 | «(WDA switched to a HID power press)» | (WDA switched to a HID power press: 0.2 s locks, 0.5 s opened Siri on iOS 27.0) | S: [appium-ios 91](https://github.com/appium/appium-ios/pull/91), [WebDriverAgent 1301](https://github.com/appium/WebDriverAgent/issues/1301) |
| 200 | «synthesized typing drops characters on real devices under Xcode 27 (FB24932647)» | synthesized typing drops characters on real devices with iOS 27; the reporter blames the disk image on the phone, not the Xcode that built the runner (FB24932647) | O: 1.8 |
| 207 | «The evidence says typing it through the runner is unlikely to work, and storing it would weaken the phone. It stays an experiment (spike S8), not a dependency.» | Typing it through the runner works for another project, but storing it would weaken the phone. So it is not built, and step 6 of spike S8 can go. | row 193 |
| 209 | «read the field back and retry once» | read the field back; if text is missing, clear the field and tap the visible keys | 1.8 |
| 210 | «Expose Jarvis actions as `ToolIntent`s plus an app skills bundle and test with the development build: whether a free account qualifies and what it does while locked are unknown.» | Only as a separate build, later. It takes Jarvis's App Shortcuts away from Siri, needs iOS and Xcode 27.3 and does not work in the EU. Whether a free account qualifies is unknown. | A: “Adding any tool intent to your app makes your App Shortcuts unavailable to Siri.” ([Apple](https://developer.apple.com/documentation/appintents/bringing-custom-actions-and-content-to-siri)); “Siri AI is currently unavailable in the EU in iOS, iPadOS, and watchOS.” ([Apple](https://developer.apple.com/news/?id=gdk2umrf)) |
| 214 | add | It also ends when its bar does not rise for about 30 s. | A: “At ~30s, the daemon detects the component has not updated.” ([forum 808756](https://developer.apple.com/forums/thread/808756)) |
| 224 | add | A free Apple ID cannot sign the right to it (one report). | section 3 |
| 225 | «needs an entitlement a free account does not get» | needs an entitlement; whether a free account gets it is documented nowhere | section 3 |
| 227 | «Three reports are from this phone model on iOS 27.» | Three apps were ended on this phone model, one of them on iOS 27 (18 reports), two on iOS 26. | 1.1 |
| 228 | «so a 4-bit model of about 4B fits, and is the ceiling» | so a 4-bit model of about 4B fits as long as the engine does not copy the weights (built that way) | section 2, Memory |
| 234 | «Qwen3.5-4B 79 / 5; plain build» | Qwen3.5-4B (Q8_0 file) 79 / 5, all with 4 threads and the app in front; plain build | PocketPal, section 4 |
| 234 | «A step (700 new, 40 reply tokens) is then about 6 s with E2B and 11 to 17 s with a 4B» | A typical step (242 new, 24 reply tokens in our replay) is then about 2.5 s with E2B and 5 s with a 4B; 700 new tokens 6 and 11 s, 1,500 new tokens 10 and 19 s | section 4 |
| 234 | add after «so it is measured, not built in» | : 1.0 to 1.9 times cheaper on Arm servers, below the bar of two | section 4 |
| 235 | «llama.cpp must be able to answer every step.» | Choose: this sentence, or “Nothing takes over then” in `docs/ARCHITECTURE.md`. | 1.17 |
| 243 | add | Own runs with free replies: E2B 0 of 17 tasks. New row: Qwen3.5-4B, Q4_K_M 2.74 GB, llama.cpp, Apache 2.0, 14 of 17. | `docs/MODEL-EVAL.md` |
| 255 | «in Phase 0 instead of writing this» | Delete the sentence: `ModelProvider` is written. | own code |
| 274 | «SideStore 0.7.0 drops it» | SideStore 0.7.0 drops it; one installation with iloader over the app is reported to bring it back for good (one report for, one against) | O: [SideStore 1616](https://github.com/SideStore/SideStore/issues/1616); against: [local-voice-ai 829](https://github.com/MrP42/local-voice-ai/issues/829) |
| 276 | «Mounted by Xcode or by SideStore. Without a Mac a loopback VPN is needed; LocalDevVPN left the App Store, WireGuard replaces it.» | Mounted by Xcode, or from any computer with pymobiledevice3 (`mounter auto-mount`), without a VPN. Apple must have signed the image for this iOS: the one of Xcode 26.6 was refused on iOS 27.2. | S: [public images](https://github.com/doronz88/DeveloperDiskImage); O: [poki 18](https://github.com/JosssphZhou/poki/issues/18) |
| 278 | «Settings → Privacy & Security» | Settings → Privacy & Security, and Settings → Developer → Enable UI Automation | 1.2 |

Outside sections 2 to 5:

| Line | Change |
|---|---|
| 322 (S1) | «LoopCtrl / iCTRL runner» becomes JarvisRunner |
| 323 (S2) | test option A only: Qwen3.5-4B and Gemma 4 E2B, 30 minutes with the limiter on. Without it the kill for CPU looks like a memory kill |
| 324 (S3) | «without the paid entitlement» becomes "with and without the memory entitlement"; a free account can have it |
| 327 (S6) | «installs through SideStore» becomes "installs with iloader" |
| 348 | «Live Activity with progress and stop» becomes "Live Activity with a running clock and stop" (1.13) |
| 353 | «Vision fallback with set-of-marks» becomes "text recognition when the tree is thin" (1.18) |
| 384 | «CPU thread cap» becomes "processor seconds per thread and minute" |

## 7. Only the phone can tell

Rules for every test: a release build opened from the Home Screen, no Xcode attached, on battery, the exact iOS version written down, a sign of life written every second. A kill for processor time leaves a file with `cpu_resource_fatal` in Settings > Privacy & Security > Analytics & Improvements > Analytics Data. A missing file proves nothing ([instacastplus](https://github.com/ChrisPrefect/instacastplus/blob/HEAD/CLAUDE.md)). Q numbers are those of `docs/PHONE-TEST.md`.

1. **Start the runner by its icon, ten times** (Q1, Q2, S1). Jarvis opens each time: go on. It closes at once: no disk image. It stays in front: code 10300 or the passcode was not entered. Fails with everything set up: do 5.1 before anything else.
2. **Read memory limit and rights** (Q6, Q22). Footprint plus what is left: about 3,376 MB means no entitlement, about 6,144 MB means it is there.
3. **Ask the kernel for the limit** with `proc_get_cpumon_params`: in front, behind, with the microphone open, and in the runner. 80 and 60: the budget stands. Other numbers: budget = 60 % of percent × seconds. Refused: keep 80 and 60.
4. **Control: one thread fully busy behind another app, 90 s** (Q5). Ends at about 48 s: the limit is real and the next test counts. Alive: the set-up lifts the limit, so test 5 proves nothing, and the pauses stay.
5. **Two lasting threads, each busy 60 % of the time, 150 s** (Q4). Ends after about 40 s: all threads are added together. Alive: counted per thread, and the budget goes from 30 for all to 30 per thread.
6. **Engine in front and behind; 1, 2, 4 threads; pieces of 128, 256, 512; Accelerate with one or many threads; then load and unload five times** (Q7, the last part is new). Take the setting with the fewest CPU-seconds per 100 tokens. Behind more than 1.5 times slower than in front: no 4B. Footprint after the fifth unload more than 100 MB above the start: 1.10 is real here.
7. **Silent sound for 30 minutes, then stop the player on purpose** (Q3, Q18, the second part is new). A gap over 5 s in the first part: the sound does not hold Jarvis. After the stop the signs of life end after 5 s: the background task does not help, keep renewing it. After about 30 s: it does. The first successful restart (1, 2, 5 s) sets the waiting time.
8. **Runner** (Q8, Q9, Q10, and new): an alert that appears just before a tap must stay unanswered; a tap that waits for a frozen page must not land after its time-out (tests today's fix); the search field of Settings and the row 40 pt above it; a page 90 levels deep; 40 typed characters, three times; a tap while something moves (over 2 s: the idle wait is still on).
9. **The real model for 30 minutes with the limiter, then the camera and a game** (Q13, Q17). Tokens per second below 75 % of the start, or "serious": 20 CPU-seconds a minute. A tenth of the speed: iOS drops the model's pages, use a smaller one.
10. **A call taken and one declined, a timer, Siri, headphones, during a task.** Does Jarvis go on by itself, and after how many seconds?
11. **One night on the charger** (Q26). Until when the runner answers and still has its permission, battery, and with the microphone on: the minutes of pure zeros.

**Defaults in `docs/PHONE-TEST.md` that were changed for this** (its table and the script that reads the reports):
- Q4 «36 s in any 60 for each of up to four threads» becomes 30, with 36 as the ceiling after test 9 stayed cool.
- Q5 «then the pauses can go» becomes "the pauses stay" (test 4).
- Q6 «nothing above the 2B class» is wrong for mapped weights: a 4B fits into 3,376 MB (section 2, Memory).
- Q8 «type in pieces of ten» becomes "first character alone, then the rest, else tap the keys"; every call hides the keyboard once (1.8).
- Q25 «None needed» becomes "at most 30 s of reading in any 60" (1.21).

## Not found

- A public report about the processor limit on iOS 27.3 or 27.3.1. The researchers read Apple's policy file in the firmware up to 27.3.1: still 80 % over 60 s.
- A controlled test on iOS 26 or 27 of whether threads are counted one by one.
- A published speed of any of these models behind another app on this iPhone, or of Qwen3.5-4B Q4_K_M with Accelerate at all.
- How many threads Accelerate starts on an iPhone and how long they live.
- The memory limit of a test runner, and any support by Apple for running one without Xcode.
- The battery cost of silent sound alone, or of a wake word on this iPhone.
- Whether a free Apple ID can sign the entitlement for the Neural Engine.

## What I checked myself

Opened again, and they hold: argo 3204, Apple's capability table, llama.cpp 31437 and 30556 with the source of the pinned binding, Apple's `task_policy.c`, `ggml-blas.cpp`, tapwright, pymobiledevice3, poki 940, PocketPal's raw table, the iCTRL and device-mcp guides, and cases 61 and 152 of iphone-control. The numbers of the engine table come from the run's own log, read today. Everything else rests on the two researchers. Several Apple forum pages were readable to them only as search excerpts.

I changed no file of the repository. I ran one `git fetch` in the shared checkout to see the newest commit; it moved only the remote-tracking reference.
