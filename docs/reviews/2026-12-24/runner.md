# Runner: coordinates, typing, connection: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| TAP-1 | high | A command that was carried out is reported as refused when the phone locks right after it, so it runs a second time | fixed in `c2e3c3a` |
| TAP-2 | medium | After Stop, or any abandoned call, Jarvis's runner stays busy until the old call ends: new connections are refused and the next task fails | fixed in `c2e3c3a` |
| TAP-3 | medium | A long text is reported as failed while the phone is still typing it, and its Return is never pressed | fixed in `9c4b2ca`: a text goes out in pieces of at most 150 characters; not tried on a phone |
| TAP-4 | medium | On a turned phone the picture sent to the vision model lies on its side while the tree and the taps are landscape | wrong today: no picture reaches a model in this app (second reader). Built for the day one does: the runner turns the picture upright; `TouchTests.testPictures` passed on iOS 26.5 (run 51719784390) |
| TAP-5 | medium | The text runner keeps the screen size of its first screenshot after the phone is turned: half the screen is invisible and scrolling misses | fixed: the size comes with every tree, and LoopCtrl forgets its own when the phone was turned |
| TAP-6 | medium | A refusal of the text runner that only mentions a lock is taken for a locked phone: Jarvis presses Home about a hundred times until the time limit and asks the owner to unlock an unlocked phone | fixed in `c2e3c3a` |
| TAP-7 | low | "Show the real screen when Jarvis asks" never shows a screenshot with Jarvis's own runner, because its observations never say the phone is unlocked | fixed: every look says the lock state (`TouchTests.testPictures`, iOS 26.5, run 51719784390). The core asks for a picture only for a model that reads them, and none does, so the switch is hidden until then |
| TAP-8 | low | Typing can still start after the runner has already answered that it failed, or after Stop | fixed: a permit is taken directly before every event and given up when the command's time is over or its client is gone; whoever comes first decides (the runner's part is Mac code) |
| TAP-9 | low | The parts of one look are read one after the other and never compared: a denied app's screen can go to the model under another app's name | built: the text runner reads the tree of the app it named; Jarvis's own runner compares the app before and after a picture and looks again when it changed (its simulator test has not run yet) |
| RUN-24 | high | On iOS 26.5 and 27.2 the runner never reads through the direct request: its time limit is said not to hold, so every tree comes from `snapshot()`, which fails on deep pages and waits as long as an app hangs | built: both sides of the limit are set, and without one the request is used all the same; its simulator tests have not run yet |
| RUN-25 | high | Opening an app that is not installed holds the runner for more than three minutes, and every other request waits | built: XCTest's waits end with iOS's answer that the app is not there; its simulator test has not run yet |

## TAP-1. A command that was carried out is reported as refused when the phone locks right after it, so it runs a second time

`Shell/Sources/JarvisKit/Runner/PhoneRunner.swift:391`, high

**Scenario.** 1. A saved routine has one step: tap "Add a glass"; the app shows 3 glasses. 2. The tap lands: 4 glasses. `tap()` returns only when the app is idle again. 3. In that moment the owner presses the side button. 4. The lock reading after the command says locked, so `RunnerResult(ok: true)` is replaced by `.deviceLocked("the phone locked as ... ran; it may not have taken effect")`. 5. The owner unlocks.

**What happens.** The core reads DeviceLocked as "refused, nothing happened". It gives the step back and the routine sends the same tap again without asking: 5 glasses. In the same way a switch is turned back, or "Next", "Like" or "Add to cart" counts twice. For a step the model chose, the history says `not done: the phone locked first`, although it was done. After a sent message, model and owner are told it was not sent, and the owner is asked to approve it again. For `type ... submit`, the message says Return was not pressed although it was.

**What should happen.** What docs/ARCHITECTURE.md says for a result that a lock made unknown (line 109): "the action ran but its result is unknown: the model is told ("check the screen"), the step is not learned". The routine ends, the model looks at the screen and goes on from there. Nothing is sent twice.

**Proposed fix.** PhoneRunner.swift:391, keep a result that was carried out: `guard lockedAfter == .locked, !ok, failure != .deviceLocked else { return self }`. The next look or the next command then meets the lock, and the core already handles that correctly (RESULT_LOCK_UNVERIFIED or RESULT_LOCK_UNKNOWN). Two places describe today's behaviour as intended and need the same change: the test `lockedAfter` in LockSignalsTests.swift:259-266 and Shell/README.md:509-512.

**Test.** `RunnerResult(ok: true, error: nil).checkedAfterCommand(.tap(x: 1, y: 2), lockedAfter: .locked)` must stay ok (today `.deviceLocked`). Plus one SessionDriver test: a saved one-tap routine and a runner that carries the tap out, then reports locked, then unlocked. It must receive exactly one tap (today two).

**Trace.** Path: XCUITestPhoneRunner.swift:787 (`execute` has run) -> :795 `checkedAfterCommand(command, lockedAfter: lockedAfterCommand())` (:237-249). The default text runner takes the same way: PhoneRunner.swift:430-432 -> :390-394. Then SessionDriver.swift:328 -> core/jarvis-agent/src/session.rs:1232 `is_device_locked` -> `interrupt`, :1587-1590, with the comment "The runner refused the action's first command: nothing happened." -> `set_aside` :2126-2136 (step and repeat count given back) -> the routine's position has not moved, so the same tap is proposed again. core/jarvis-proto/src/runner.rs defines DeviceLocked as "the command was refused and not carried out". No guard stops it. Not in Known gaps.

Run in a scratch copy of the core ((scratch copy)): `TAP carried out, glasses=4 / the phone locks; the shell answers RunnerResult { ok: false, ..., failure: DeviceLocked } / await unlock / observe / TAP carried out, glasses=5 / finished Success`. With the result left ok (the fix), the counter stays 4 and the model reads `done, but the phone locked before the result could be checked; check the screen`. The Swift side was traced by reading, not run.

## TAP-2. After Stop, or any abandoned call, Jarvis's runner stays busy until the old call ends: new connections are refused and the next task fails

`Shell/Sources/JarvisKit/Runner/JarvisRunner/RunnerServer.swift:174`, medium

**Scenario.** Case 1. t=0: the task waits (`wait`, 10 000 ms). t=1 s: the owner presses Stop; the client drops the call and closes its connection. The server is inside `answer(request)` and has no read outstanding. t=2 s: the owner starts another task.

Case 2. Home Screen in front. The model's reply arrives while the lock watch (every 3 s) has a `lockState()` call in flight, which reads SpringBoard's tree there (80-800 ms). The watch is cancelled and its connection dropped. The reply was `open_app`, which is sent at once without a fresh look.

**What happens.** `accept` sees a connection it does not know to be closed, answers "busy" and closes the new one. The client gets `unreachable("the connection closed before the runner proved the key")` and does not try again.

Case 1: three attempts 500 ms apart, four times, are used up after about 4 s. The new task ends with "Could not read the screen (4 attempts in a row)", although the slot becomes free at t=10 s. An `open_app` that waits up to 15 s, a banner wait (10 s), long typing or a slow look have the same effect.

Case 2: `open_app`, `open_url` or Home is recorded as a failed step, because a command has only one attempt.

**What should happen.** The slot is free as soon as the client is gone. docs/JARVIS-RUNNER.md:63 says that a connection its app abandoned cannot hold the one slot for good.

**Proposed fix.** RunnerServer.swift:174: keep one read outstanding while `answer(request)` runs. When it reports the peer's end, cancel the call and free the slot. A smaller change on the client side also works: in `JarvisRunnerClient.callHoldingGate` (:241), try the connect again after a short pause, until the call's own deadline, when the runner closed the connection before its hello. Nothing of the command has been sent at that point.

**Test.** A stream double whose `isKnownClosed` stays false until a read sees the end (as `NWRunnerStream` behaves), and a fake runner with a slow `wait`: cancel the client's call, then `snapshot` must succeed at once. The existing test `closedConnectionFreesTheSlotAtOnce` (JarvisRunnerTests.swift:744-765) uses the in-memory pipe, which closes both ends together, so it cannot show this.

**Trace.** Client: SessionDriver.swift:172-175 (Stop) and :607-616 (lock watch cancelled) -> JarvisRunnerClient.swift:254-256 -> `drop` :288-293 -> NWRunnerTransport.swift:122-125. Server: RunnerServer.swift:160-178 reads only between requests; :107 asks `isKnownClosed`; NWRunnerTransport.swift:66-77 knows the end only through its own `close()`, a failed send, a receive (:107, :110) or the states cancelled/failed; so :110-113 refuses. Client again: `connection(...)` at :241 is outside the do/catch of :248-266, so the retry does not cover it; the error is thrown at :354-355. Driver: observe :265-301, act :320-336. Core: `observe_failed` session.rs:1145-1160 (limit 4). `touches_screen` (core/jarvis-safety/src/actuation.rs:85-104) is false for open_app, open_url and press_home, so they get no fresh look.

Traced by reading. That an NWConnection stays `.ready` after the peer's normal close until a receive sees it is Network.framework behaviour I did not run here.

## TAP-3. A long text is reported as failed while the phone is still typing it, and its Return is never pressed

`Shell/Sources/JarvisKit/Runner/JarvisRunner/RunnerServer.swift:271`, medium

**Scenario.** The owner asks for a mail. The model sends one `type` with 1 500 characters and submit; the core allows 2 000 (`MAX_TYPE_CHARS`). All of it goes out as one command. Only a `wait` gets extra time, typing does not.

**What happens.** Jarvis's runner answers "act timed out" after 16 s. The core records the step as failed and drops the Return. The phone types on and cannot be stopped, also not with Stop, and looks queue up behind it. 1 500 characters take 25 s at 60 characters a second.

The text runner is stricter. By its source, LoopCtrl types 60 characters a second and answers every `type` after 6 s, "even if still working". So texts above roughly 300 characters are reported as failed. The lock reading that follows then also runs into the 6 s, LoopCtrl refuses further screen calls until the typing ends, and above roughly 900 characters the whole task ends with "Could not read the screen (4 attempts in a row)".

**What should happen.** A text the core accepts is typed to its end, then Return is pressed. Stop ends the typing.

**Proposed fix.** Split where the command is planned, core/jarvis-agent/src/commands.rs:187-192: several `TypeText` commands of about 100 to 200 characters, cut after a space, instead of one. The corrective retype at session.rs:4556 needs the same. Each piece then fits every limit (6, 15, 16, 18 and 20 s) without changing one, and Stop, the front-app check and the lock check act between the pieces. The look after the typing compares the whole text as today. I have not tried this. Choose the piece length after measuring the speed on the phone.

**Test.** Rust: the plan for a `type` of 1 000 characters with submit must hold several `TypeText`, none longer than the piece length, together exactly the text, followed by one Return (today: one `TypeText` of 1 000 characters).

**Trace.** core/jarvis-safety/src/validate.rs:29 (2 000 characters) -> commands.rs:187-192 (one command) -> SessionDriver.swift:324 (20 s) -> JarvisRunnerClient.swift:175-176 (18 s; extra only for `.wait`) -> RunnerServer.swift:270-274 (16 s; extra only for `.wait`) -> XCUITestPhoneRunner.swift:849 `app.typeText(text)`, one blocking call on the main actor. Failed step: session.rs, end of `on_act`: "A failed command aborts the rest of this action's commands".

Text runner: LoopCtrlRunner.swift:309, extra time 0. LoopCtrl's own source, read as evidence: ActionHandler.swift:2750 `typingSpeed: 60`; LoopCtrlUITests.swift:1585 `rpcTimeout = 6`, :1527 and :1533-1546 (screen calls rejected after two time-outs); SKILL.md:191.

Nothing here was measured on a phone. The repository's own allowance is 0.2 s per character (TopLayer.swift:303-304), which would already put the limit of Jarvis's runner at 80 characters.

## TAP-4. On a turned phone the picture sent to the vision model lies on its side while the tree and the taps are landscape

`Shell/App/RunnerXCUITest/XCUITestPhoneRunner.swift:465`, medium

**Scenario.** Jarvis's runner, a model that reads pictures, Safari or a game in landscape: tree and screen size 874 x 402. 1. The model asks for a screenshot, or the core falls back to one because the tree shows too little. 2. `captured(_:)` sends `shot.pngRepresentation`, but takes width and height from `image.size`. 3. The wanted button is at landscape (700, 100), which is (0.80, 0.25) of the screen.

**What happens.** XCUITest returns the panel's portrait pixels plus a note on how to turn them. The PNG carries the portrait pixels, while the stated size is landscape. In the picture the model sees, the button is at (0.25, 0.20) or (0.75, 0.80), depending on the side the phone was turned to. Its `tap_point` is multiplied by the landscape size and lands at (218, 80) or (655, 322) instead of (700, 100).

**What should happen.** An upright picture in the same space as the tree, so that a point read from it is the point that is tapped.

**Proposed fix.** `captured(_:)`, :462-471: when `image.imageOrientation != .up`, draw the image upright first (`UIGraphicsImageRenderer` with `image.size` and `image.scale`, `image.draw(at: .zero)`) and send that PNG. Do this before finding 7 is fixed: from then on the approval sheet shows the same picture to the owner.

**Test.** On the Mac, in the landscape probe P7 (TreeFactProbe3SystemTests.swift:497-552): Safari in landscape, `snapshot(includeScreenshot: true)`; the decoded image's `cgImage` width and height must equal `pixelWidth` and `pixelHeight`, and width must be larger than height.

**Trace.** XCUITestPhoneRunner.swift:395 -> :408 -> :462-471 -> SessionDriver.swift:276 -> ScreenshotStore.swift:30-40 (stated size) -> OpenAICompatibleModel.swift:237-249 (bytes sent unchanged) -> core/jarvis-agent/src/prompt.rs:78 (`tap_point`, x and y from 0 to 1) -> commands.rs `denormalize(x, y, screen.size)`. A search for `imageOrientation` and `fixLandscape` in Shell finds nothing, and no test covers the picture's orientation; ARCHITECTURE only confirms landscape frames and taps.

The framework behaviour was not run here. Two other projects state it: WebDriverAgent, FBImageProcessor.m:91 ("iOS always returns screenshots in portrait orientation, but puts the real value into the metadata") and iCTRL, ActionHandler.swift:624-636 (drawn or read as is, "the screen comes out turned 90 degrees"). That `pngRepresentation` keeps the portrait pixels follows from this, but was not measured.

## TAP-5. The text runner keeps the screen size of its first screenshot after the phone is turned: half the screen is invisible and scrolling misses

`Shell/Sources/JarvisKit/Runner/LoopCtrlRunner.swift:101`, medium

**Scenario.** Default runner. 1. The run starts in Jarvis, which is portrait only: 402 x 874 is learned from the first screenshot. 2. The model opens Safari and the owner holds the phone sideways. 3. The tree's root frame is now 874 x 402. 4. Looks without a picture take no new screenshot, so `screenSize` stays 402 x 874 for the rest of the run.

**What happens.** The core treats everything right of x=402 as off the screen and does not list it. A scroll starts at y=643 on a screen 402 points high, so nothing scrolls. `tap_point` is converted with the wrong size. No note says so. The other way round (learned in landscape, then portrait) the lower half is missing.

**What should happen.** The size follows the interface.

**Proposed fix.** LoopCtrlRunner.swift:98-110: on every look, take the size from the root line of the text tree (the Application line carries its frame) and use the learned size only when that line has none. LoopCtrl's own `device_info` size is no substitute: it caches it too, and cuts a `visible_only` tree with it. So when the root size differs from the last one, call its `reset` (clears that cache) and read `page_source` once more. Do not simply swap width and height by the device orientation: a portrait-only app stays portrait on a sideways phone.

**Test.** A stub that first answers portrait, then a landscape tree (root 874 x 402, `orientation: landscapeLeft`): the second `snapshot(includeScreenshot: false).screenSize` must be 874 x 402 (today 402 x 874). The existing `snapshotShape` (LoopCtrlRunnerTests.swift:77-95) pins "learned once" only for an unchanged orientation.

**Trace.** LoopCtrlRunner.swift:98-110; `learnedSize` is written only in `takeScreenshot` (:253-259). No configured size: JarvisCoordinator.swift:288-293. Core: core/jarvis-observe/src/layout.rs:533-560 (`on_screen`), core/jarvis-safety/src/gestures.rs, commands.rs `denormalize`.

Run in the scratch copy, same landscape tree: with size 874 x 402 it lists Done, Left button and Right button and scrolls (437, 296) -> (437, 98). With 402 x 874 it lists only Left button and scrolls (201, 643) -> (201, 213).

LoopCtrl's source, read as evidence: ActionHandler.swift:324-341 (size cached), :366-372 (read again only when a coordinate does not fit), :1739 (`reset` clears it), :4546-4548 (`visible_only` cuts with it). Limits: LoopCtrl never ran on a device here. Shell/README.md:559 says "learned once" without a word on rotation.

## TAP-6. A refusal of the text runner that only mentions a lock is taken for a locked phone: Jarvis presses Home about a hundred times until the time limit and asks the owner to unlock an unlocked phone

`Shell/Sources/JarvisKit/Runner/LoopCtrlRunner.swift:286`, medium

**Scenario.** Default runner, phone unlocked. 1. The model presses Home while a tracking or local-network question lies over the app, or the phone is slow, and the app does not leave the front within about 2 s. 2. LoopCtrl answers error -32000: "Could not leave '...': both the Home button and activating SpringBoard failed to background it. A modal alert or system sheet can hold focus ... or the device may be locked (call is_locked)." 3. The adapter looks for "locked", "lock screen" or "passcode" anywhere in the text and returns `.deviceLocked`.

**What happens.** The core takes the step back, waits for an unlock, and the owner is told to unlock the phone. The next poll says unlocked. The model reads `press_home -> not done: the phone locked first`, never learns about the question on the screen, and presses Home again. Neither the step, repeat nor failure limit counts this; only the 10-minute limit ends it. In the scratch run: 102 Home presses and 102 model calls. Read as an ordinary failure, the same case ends after 2 presses and 4 model calls.

A second real text does the same: LoopCtrl refuses a swipe that starts on an anti-bot check with "... report the step as blocked by verification", and "blocked" contains "locked".

**What should happen.** An ordinary failed step that carries the runner's text, so the model looks for the question on the screen or gives up. `.deviceLocked` only when the phone is locked.

**Proposed fix.** LoopCtrlRunner.swift:286: believe the words only when the phone does not say otherwise: `if words match, (try? await lockState()) != .unlocked { return .deviceLocked(text) }`, else the ordinary failure below. A runner that cannot tell keeps today's behaviour.

**Test.** Stub with `screen_locked: false` in `device_info` and the text above as the answer to `home`: `perform(.pressKey(key: .home)).failure` must be nil (today `.deviceLocked`). The existing test `lockedRunner` (LoopCtrlRunnerTests.swift:146-166) stays green, because its phone is locked when the tap is refused.

**Trace.** LoopCtrlRunner.swift:283-289 with LoopCtrlAPI.swift:134 (the comment there says the real text was never seen) -> `LockCheckingRunner` passes it on -> session.rs:1232 -> :1587-1590 -> `set_aside` :2126-2136 (step and repeat count taken back, no failure counted) -> SessionDriver.swift:427 (owner told) and :448-449 (unlocked: go on). The driver's guard against contradicting lock answers (:102-111, :421-469) only puts a few seconds between the rounds. Waiting time does not count towards the time limit (`Budget::skip`).

LoopCtrl's source, read as evidence: ActionHandler.swift:2976-2983 (`home`), :739-751 (swipe), and its comment that tracking and local-network alerts leave the app's process in front.

Scratch run: `READ AS LOCKED: home sent 102 times, 702 s ... finished Failed: Time budget used up` against `READ AS FAILED: home sent 2 times, 18 s`. It assumed 3 s per model call and a model that insists on Home. How often Home fails like this on a phone is not known.

## TAP-7. "Show the real screen when Jarvis asks" never shows a screenshot with Jarvis's own runner, because its observations never say the phone is unlocked

`Shell/App/RunnerXCUITest/XCUITestPhoneRunner.swift:401`, low

**Scenario.** Runner kind Jarvis, a vision model, the setting on (it is by default). 1. The core asked for a screenshot with the look, and the runner took one. 2. The runner had judged the lock state (`verdict.state`, :300) and found the phone unlocked. 3. The core asks the owner to approve a step.

**What happens.** The observation is built without `lockState:`, so it reads `.unknown`. The driver keeps pictures only for observations known to be unlocked. The sheet always shows the wireframe, and no message says why. The Live view does not reuse such a picture either.

**What should happen.** docs/ARCHITECTURE.md:571: the picture is kept when that observation was known unlocked. The runner knew it.

**Proposed fix.** XCUITestPhoneRunner.swift:401-412 and :442-452: pass `lockState: verdict.state` (for the second one through a parameter of `emptyObservation`). Fix the sideways picture (finding 4) first, or the owner sees it lying on its side.

**Test.** On the Mac: `snapshot(includeScreenshot: true)` on an unlocked simulator, then `isKnownUnlocked` must be true (today false).

**Trace.** XCUITestPhoneRunner.swift:300-304 (state judged) -> :401-412 (not passed) -> PhoneRunner.swift:301 (`.unknown`) -> :243 `isKnownUnlocked` false -> SessionDriver.swift:554-560 `holdApprovalFrame` returns nil, and :491 the same for the Live view. A search for `lockState:` finds only LoopCtrlRunner (:88, :121), DemoPhone and the wire conversion passing it. The tests of Jarvis's runner use a fake that says `.unlocked` (JarvisRunnerTests.swift:62, :333), so none notices. Traced by reading.

## TAP-8. Typing can still start after the runner has already answered that it failed, or after Stop

`Shell/App/RunnerXCUITest/XCUITestPhoneRunner.swift:751`, low

**Scenario.** 1. `type` goes to an app whose main thread hangs for about 18 s, keyboard up. 2. `keyboardIsUp()` asks that app for its tree and blocks. 3. At 16 s the server gives up, answers "act timed out" and cancels the task. The core records a failed step. 4. The hang ends. `perform` goes on through its checks to `act` and types the text. The same happens when the owner presses Stop while one of these checks runs.

**What happens.** The text appears in the field after the step was reported as failed, or after the owner stopped the task. No gesture was under way when the call was given up; it starts afterwards.

**What should happen.** Nothing new starts once the call has been given up. The stated limit covers only a gesture that is already under way (RunnerServer.swift:18-20).

**Proposed fix.** First statement of `act` (:751), in the same main-actor step as the gesture: `guard !Task.isCancelled else { return fail("not carried out: the call was given up") }`. The fix of finding 2 (cancel the call when the client is gone) needs this check to have an effect.

**Test.** On the Mac: hold the main actor, call `perform(.typeText("x"))`, cancel the calling task, release the main actor. `onCommand` must not report a carried-out typing (today it does).

**Trace.** XCUITestPhoneRunner.swift:182-211: the only points that notice a cancellation are the sleeps at :184 and :201. `await keyboardIsUp()`, `await commandLockState()` and `await bannerOnlyIsUp()` return normally after it, then :211 -> :751 -> :787 -> :849. RunnerServer.swift:290-300 -> IORace.swift:62-69, :96-111: the operation's task is cancelled but keeps running.

The model typing the same text a second time is normally prevented by the fresh look before the next step. The tap held by a hung app is the documented limit and not meant here. Traced by reading.

## TAP-9. The parts of one look are read one after the other and never compared: a denied app's screen can go to the model under another app's name

`Shell/Sources/JarvisKit/Runner/LoopCtrlRunner.swift:92`, low

**Scenario.** Default runner; the owner's bank app is on the deny list. 1. Jarvis taps a link in Safari that opens the bank app, or the owner switches to it. 2. The look begins: `device_info` still answers Safari. 3. The bank comes to the front. 4. `page_source` is sent without saying which app is meant, so it reads the app in front at that moment: the bank.

**What happens.** The observation says Safari and holds the bank's tree. The deny check looks at the name, finds Safari, and the bank's screen goes into one model request. The next look then stops the task with "... is on the deny list". With Jarvis's own runner the tree is tied to its app, but the picture has the same gap: the app is read first, the tree next (80-800 ms), then the whole screen is photographed and sent without checking again which app is in front.

**What should happen.** The screen of a denied app never reaches the model.

**Proposed fix.** LoopCtrlRunner.swift:92 and :135: add `bundle_id: info.bundleID` to the `page_source` parameters (documented in docs/RUNNER.md:40 and :130). For the picture, read the app in front again after the shot and drop the picture when it changed: XCUITestPhoneRunner.swift:395-408, and LoopCtrlRunner.swift:95-97.

**Test.** Stub that answers Safari to `device_info`: the `page_source` request must carry `bundle_id` com.apple.mobilesafari (today it carries only `visible_only` and `max_children`).

**Trace.** LoopCtrlRunner.swift:78 -> :92 -> :135 with LoopCtrlAPI.swift:97-100. LoopCtrl's source: `cmd.bundleId ?? resolveForegroundBundleId()` at the time of the call (ActionHandler.swift:4451). Core: `check_app` at session.rs, around :1122-1130, compares only the reported id.

Touches are protected by `FrontAppGuard` (PhoneRunner.swift:154-181), reading is not; the Known gaps speak only of touches. The window is short: some tens of milliseconds for the tree, up to the length of one tree read for the picture. Traced by reading; LoopCtrl never ran on a device here.

## RUN-24. On iOS 26.5 and 27.2 the runner never reads through the direct request

`Shell/App/RunnerXCUITest/DirectTree.swift`, `endRequests(after:)`, high; found by run 51694700935 (`dab82396`, Xcode 27.2), the same in run 51719784390 (`5b18e88`, Xcode 26.6)

**What happens.** Every look says "the direct request for a tree is not used (the screen could not be read (no time limit)); snapshot() has no time limit". The names and types of the request are all there, only the check of its time limit says no. With `snapshot()` IPH-3 and IPH-7 are open again on the version the owner's phone runs: a button inside ninety views cannot be read (`kAXErrorIllegalArgument`), and an app that hangs holds the look.

**Why.** Xcode 27's XCTest keeps the limit in two places: `_setAXTimeout:error:` sets it on iOS's side, and the runner's own side has another, 60 s by default, with the functions `_XCTAXIPCTimeout` and `_XCTSetAXIPCTimeout` (found with the same Xcode by [iphone-use](https://github.com/leeguooooo/iphone-use/blob/main/docs/qa/2026-11-30-ax-timeout.md)). The runner set the first and read the second back. Which side said no is an assumption until a run says it: the error was dropped.

**Fix.** Both sides are set, the runner's own only for the length of a tree. A look says once when the limit may not hold: what iOS answered, by the error's domain and codes, and both numbers (`RequestLimit`). The request is used without a limit too, because it reads what `snapshot()` cannot; an app that hangs is then left from outside after 25 s (`RunnerCalls`).

**Test.** `RequestLimitTests`; on a Mac `DirectTreeTests`: the limit holds, ninety views, an app that hangs. It also prints XCTest's own names for time limits.

## RUN-25. Opening an app that is not installed holds the runner

`Shell/App/RunnerXCUITest/XCUITestPhoneRunner.swift`, `notInstalledFailure(activating:)`, high; found by run 51719784390 (`5b18e88`, iOS 26.5), `AppCatalogUITests.testLaunchingAnAppThatIsNotInstalledSaysSo`

**What happens.** iOS answers at once: "Application info provider returned nil" for the app. The runner takes that failure as the answer, but `activate()` does not return with it. It goes on to wait for the app's process, its front and its accessibility, 60 s each in a simulator; after 191 s the test was ended. On a phone the runner shortens that limit to 6 s, which still makes more than the 16 s after which Jarvis gives a command up.

**What should happen.** Jarvis hears within two seconds that the app is not installed, and the runner is free.

**Fix.** When the failure says that the app is not there, the limit of those waits is set to 0.1 s (`_XCTSetApplicationStateTimeout`, which the runner uses already) and set back when `activate()` returns. What XCTest reports after that answer is taken as part of it. iOS is not asked beforehand through its list of apps: an app without Apple's rights may be told "not there" about apps that are, and then nothing could be opened.

**Test.** The same UI test, which now also says how long it took.

## Suspicions that turned out to be handled

- A command sent twice after a broken connection: never sent again once any byte may have left (`mayRetry`).
- A late connect holding the runner's one slot: closed by `PendingStream`.
- Replayed, reordered, reflected or expired requests, and a clock that runs backwards: refused by the core channel.
- Another program on the runner's port, or a wrong key: the client never accepts a screen from it.
- Hostile lengths and child counts on the wire: bounded in the codec.
- Waits longer than the driver's deadline: the core sends only 1, 3 or 10 s, and every layer adds the wait's own time.
- The 15 s limit of `URLSessionTransport` with a `wait`: the longest is 10 s.
- The private lock-state lookup blocking the main thread: at most 1 s, once.
- Non-finite or huge coordinates: clamped in `point`, refused by the codec, frames cleaned.
- Landscape taps with Jarvis's runner: the size is read from the root frame on every look, and frames are landscape points (Mac run 139).
- The reported orientation is the device's, not the interface's: no decision in the core reads it.
- iPad-size windows: the app is built for iPhone only.
- Very large screenshots, deep or huge trees, long texts, more than 256 notes: left out or cut, and flagged.
- Banner frames in windows that report pixels: handled by the banner check.
- The idle cut on both sides at the same time: the client retires at 100 s, the server at 120 s.
- `expect` getting lost on the way: it survives the FFI and the wire, and the runner checks it next to the gesture.
- Long press over 5 s, and line breaks or control characters in typed text: refused by the core.
- An old plan after a slow model reply: a fresh look when it is older than 1 s, which also compares the field's value.
- A server write blocked by a client that vanished: ends with the connection.
- Stop during the `try?` reads of `LockCheckingRunner` and `FrontAppGuard`: the command is not sent afterwards.
- A call cancelled while it waits for its turn (`RunnerAsyncGate`): ends before anything is sent.
- An XCTest failure ending the serving test: `continueAfterFailure = true`.
- Opening an app that is not installed: 15 s, then an ordinary failure.
- A tap held by a hung app and delivered later: documented limit (P14).
- LoopCtrl's 6 s limit on a tap: the model reads that the tap may have succeeded and gets a fresh look, and a saved routine ends instead of repeating.
