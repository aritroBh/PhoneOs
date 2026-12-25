# Runner: second reader, 2026-12-24

Somebody who did not write `runner.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `runner.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| TAP-10 | high | A tap whose effect is the lock itself ("Lock Screen" in Shortcuts) is repeated after every unlock: 113 times in a test run, no limit counts it | fixed in `c2e3c3a` (an answered tap is not told as refused) and `c465f48` (a runner that answers "locked" each time is believed once) |
| TAP-11 | medium | A command whose answer comes late or never is told to the model as failed, although it may have been carried out: one glass became two | fixed in `f5f5572`, as RUN-2 |
| TAP-12 | medium | A text that does not fit into one reply (about 1,000 characters) ends the whole task | fixed in `21febef` and `9c4b2ca` |

**TAP-10.** Shell/Sources/JarvisKit/Runner/PhoneRunner.swift:391 with core/jarvis-agent/src/session.rs (interrupt, set_aside :2126): a tap whose effect IS the lock, for example a "Lock Screen" tile in the Shortcuts app, turns into a loop. The tap locks the phone, is reported as "not done: the phone locked first", and its step and repeat count are given back. After the owner unlocks, Jarvis taps it again and the phone locks again. No step, repeat or failure limit counts it, and locked time does not count either. In my scratch run (tests/verify_runner.rs, typed tree, no question asked) the tap was sent 113 times with 113 unlocks before the 10-minute limit ended the run. With the result left ok it was sent once and the task finished. Severity high. The one-line fix of the first finding also ends this loop; add it as a second test there.

**TAP-11.** core/jarvis-agent/src/session.rs:1271-1277 with SessionDriver.swift `act` (catch) and RunnerServer.swift `deadlined`: a command whose answer comes too late, or whose connection dies after it was sent, is told to the model as a plain failure although it may have been carried out. Example: a tap on "Add to cart" lands, then XCUITest waits for an app that never goes idle (60 s idle waits were seen, docs/CHECKLIST.md:266), and the server answers "act timed out" after 16 s. The model reads `failed: runner failed: act timed out after 16.0 seconds` and may tap again. In my scratch run a scripted model did, and one requested glass became two. Fix: give a lost or late answer its own failure kind and record it like RESULT_LOCK_UNKNOWN ("it may or may not have happened, check the screen"). Keep "failed" for commands the runner refused or that were never sent. Severity medium.

**TAP-12.** core/jarvis-agent/src/prompt.rs:28 and :92 with session.rs:1173-1195: a text that does not fit into one reply (256 tokens, about 900 to 1,000 characters of English) ends the whole task. Example: the owner asks for a longer mail and the model writes it in one `type`. The reply is cut off, and the correction only asks for a shorter thought. The next two say only that the reply could not be used. In my scratch run the task ended after 4 model calls with "The model's reply could not be understood: the reply was cut off before the JSON object closed." The 2,000 characters allowed by MAX_TYPE_CHARS can never be reached. Fix: when the cut-off reply was a `type`, tell the model to type the text in several shorter parts, or allow more tokens for that retry. Severity medium.

## The findings in `runner.md`

**TAP-1. A command that was carried out is reported as refused when the phone locks right after it, so it runs a second time** confirmed, high.

I found no guard, and Known gaps does not mention it.

Path: XCUITestPhoneRunner.swift act -> checkedAfterCommand, or LockCheckingRunner.perform for the text runner -> PhoneRunner.swift:390-394 turns ok into .deviceLocked -> session.rs on_act, is_device_locked -> interrupt ("The runner refused the action's first command: nothing happened.") -> set_aside gives the step and the repeat count back. A routine's position does not move, so it sends the same tap again.

Run in the scratch core (tests/review_runner.rs and my own tests/verify_runner.rs under a scratch copy):
- Saved one-tap routine: 5 glasses today, 4 when the result stays ok.
- Approved "Send": the model reads "not done: the phone locked first", types the text again and asks again. After the second yes, two messages were sent. With ok kept: one message, one question.
- type + submit with Return carried out: the model reads "the phone locked before Return, so Return was not pressed", which is false.

The existing tests do not contradict this. DriverLockTests and session_lock.rs only cover real refusals. Only LockSignalsTests `lockedAfter` pins today's behaviour.

Limits: the lock must fall between the touch and the lock reading that follows. On the text runner the repeated tap is asked again. The Swift side was read, not run.

Fix: The proposed fix is right: `guard lockedAfter == .locked, !ok, failure != .deviceLocked else { return self }`. I followed every follow-up with ok kept, and each ends in an existing "unknown result" text: a single tap, the focus tap before typing, typing before Return, a clear in the middle, and the activation before an approval look.

Also change:
- the test `lockedAfter` (LockSignalsTests.swift:257-264); `rule` stays valid
- Shell/README.md:509-513
- docs/ARCHITECTURE.md:524 ("reports one the phone locked under as locked")
- the comments at PhoneRunner.swift:383-388 and on LockCheckingRunner, and above lockedAfterCommand in XCUITestPhoneRunner.swift

**TAP-2. After Stop, or any abandoned call, Jarvis's runner stays busy until the old call ends: new connections are refused and the next task fails** confirmed, medium.

Traced by reading, not run.

RunnerServer.serve reads only between requests, so nothing reads the connection while `answer(request)` runs (:174). `accept` frees the slot only when `isKnownClosed` is true. NWRunnerStream learns of the peer's end only through its own close, a receive, a failed send, or the states cancelled/failed. docs/JARVIS-RUNNER.md:63 says itself that the stream does not know a peer's close before writing. The 120 s idle rule does not help, because a busy connection never counts as idle.

On the client, `connection(...)` sits outside the do/catch in callHoldingGate, so a connection refused before the hello is never retried.

Case 1: the next task makes 4 looks of 3 attempts, 500 ms apart. They are used up after about 4 s, while the abandoned `wait` runs up to 10 s.
Case 2: only on the Home Screen, where each lock poll reads SpringBoard's tree. open_app, open_url and Home get no fresh look and only one attempt, so the step fails. Taps recover, because their fresh look is retried.

The test closedConnectionFreesTheSlotAtOnce uses the in-memory pipe, which closes both ends together, so it cannot show this.

The abandoned call holds the slot for at most 16 s, or 26 s for a `wait`.

Fix: Server: keep one read outstanding while `answer` runs. When it reports the end, cancel the answer and call `finished(...)`. `read()` cannot be cancelled, so when the answer finishes first, hand that same pending read to the next loop turn. Two reads at once would split the bytes.

Client, in addition: when the connection closes before the hello, nothing of the request was sent. Try again after about 200 ms until the call's own deadline, for `perform` too.

Make this fix together with the check from the finding about typing that starts late. Otherwise the cancelled call still acts.

**TAP-3. A long text is reported as failed while the phone is still typing it, and its Return is never pressed** plausible, medium.

The mechanism is there, but the example cannot happen. A model reply is capped at 256 tokens (ACTION_MAX_TOKENS, prompt.rs:28), which is about 900 to 1,000 characters of English by my estimate. A text of 1,500 characters never reaches the runner.

Jarvis's runner: one TypeText, a 16 s limit, extra time only for `wait`. At XCTest's default top speed of 60 characters a second the limit is near 900 characters, so only the longest texts are hit. If the phone types more slowly, ordinary mails are hit too. The speed on the phone is not measured, and that decides this half.

Text runner: LoopCtrl's source types at 60 a second and gives `type` 6 s whatever its length (rpcBudget). Above roughly 300 to 350 characters the step is therefore always reported as failed and Return is dropped. The task ending with "4 attempts in a row" needs more text than one reply can hold.

This half cannot be met today: LoopCtrl rejects every unsealed request with 401, and Shell/README.md says its envelope is not implemented.

Fix: The split is right. In core/jarvis-agent/src/commands.rs:188-193 plan several TypeText commands of about 100 to 150 characters, cut after a space, and do the same for the retype at session.rs (around :4555). A lock or an app change between two pieces is already told as "only part of it was done" or "may or may not have happened". Measure the typing speed on the phone before fixing the piece length.

**TAP-4. On a turned phone the picture sent to the vision model lies on its side while the tree and the taps are landscape** refuted, low.

No picture ever reaches a model in this app.

Guard: the only backend the app builds has `supportsVision: false` hard-coded (Shell/Sources/JarvisKit/App/JarvisCoordinator.swift:60-62). No setting changes it, and only tests pass true. The core asks for a screenshot in just two places, both behind `supports_vision`: session.rs:3051 (via wants_vision, :3064) and :3361 (look_now, :3358). Every other look passes false. `tap_point` is refused unless the last request carried a picture (:3597). The Live view gets no picture from this runner either, because it does not implement viewerScreenshot().

The code itself would be wrong as soon as a vision model is allowed: `captured(_:)` sends pngRepresentation with the size of the oriented image, and nothing later turns it. WebDriverAgent, iCTRL and agent-device all handle XCUITest's turned screenshots explicitly. Whether pngRepresentation keeps the portrait pixels was not measured here.

Fix: Nothing is needed for today's app. Put the proposed upright drawing in `captured(_:)` (XCUITestPhoneRunner.swift:462-471), with its landscape test, into the change that first sets supportsVision to true or gives this runner a viewerScreenshot().

**TAP-5. The text runner keeps the screen size of its first screenshot after the phone is turned: half the screen is invisible and scrolling misses** confirmed, medium.

learnedSize is written only in takeScreenshot. After the first look that runs only when a picture is asked for, which never happens without a vision model, or for the Live view option, which is off by default. The core does not correct the size: parse() in core/jarvis-ffi/src/runner.rs passes it on unchanged beside the parsed root.

The effect is worse than reported. I ran a landscape checkout with "Place order" on the left and "Total $512.40" on the right, as runner text:
- Right size: `Tap "Place order" next to "Total $512.40" ... Amounts on screen: Total $512.40`, asked as a payment.
- Portrait size: `Tap "Place order" under "Checkout" in Shop. Recipient not verified`, asked as a purchase.
The owner is asked to approve an order without seeing the amount, and nothing says that half of the screen is missing.

Limits: turning the phone back heals it. It cannot be met with a real LoopCtrl yet, because the envelope is missing. LoopCtrl's behaviour was read, not run.

Fix: The proposed fix is right, and both halves are needed. LoopCtrl caches the size too and cuts a `visible_only` tree with it, so correcting only our side would still miss the right half. Take the size on every look from the first line when it is an Application with a positive frame at (0, 0). When it differs from the last one, call `reset` and read page_source once more. In LoopCtrl's source `reset` only clears its caches and element refs, which we do not use. Add a test that the question on a landscape page names the amount.

**TAP-6. A refusal of the text runner that only mentions a lock is taken for a locked phone: Jarvis presses Home about a hundred times until the time limit and asks the owner to unlock an unlocked phone** confirmed, low.

The misreading is real: LoopCtrlRunner.swift matches "locked" anywhere in the message, and LoopCtrl's source has both quoted texts. The headline is wrong for this runner, though. On runner text every state-changing action asks the owner (source_rule in core/jarvis-safety/src/evaluate.rs), press_home included. The reviewer's 102 presses came from typed observations, where Home is not asked.

My run on runner text:
- Owner always says yes: 82 questions, 82 Home presses, until the time limit.
- Owner says no once: 1 press, then the run ends as Blocked.
- Read as an ordinary failure: 2 questions, 2 presses, then "Stuck".

What remains is a wrong "unlock your phone" after each approved Home, the same question again, and a model that never learns of the alert on the screen. It cannot be met with a real LoopCtrl until the envelope exists.

Fix: The proposed fix is right: believe the words only when `(try? await lockState()) != .unlocked`. Also match whole words, so that "blocked by verification" (swipe, drag and scroll refusals) does not count as "locked" when the lock state is unknown.

**TAP-7. "Show the real screen when Jarvis asks" never shows a screenshot with Jarvis's own runner, because its observations never say the phone is unlocked** confirmed, low.

It is true that the sheet never shows a picture, but the stated cause is only the second of two, and the proposed fix alone changes nothing for the owner.

First cause: holdApprovalFrame needs a picture the core asked for, and the core never asks, because the app's only backend has supportsVision: false (JarvisCoordinator.swift:62). So the option, which is on by default, does nothing with either runner. Its text in ControlView.swift still promises "it shows the screen it looked at".

Second cause, as reported: both RunnerObservation(...) calls in XCUITestPhoneRunner.swift (:401-412, :442-452) leave out lockState, so isKnownUnlocked is false. The wire format passes the value on correctly.

Shell/README.md:361-368 still describes the removed fresh capture and contradicts docs/ARCHITECTURE.md:571.

"Show real screen in Live view" does nothing with this runner either. ARCHITECTURE.md:630 notes that it has no viewerScreenshot(), but the owner is not told.

Fix: Pass `lockState: verdict.state` in both places, as proposed. As long as no model can see pictures, hide the option or say under it that it needs one, and correct Shell/README.md:361-368. When vision is switched on, first fix the turned picture.

**TAP-8. Typing can still start after the runner has already answered that it failed, or after Stop** confirmed, low.

Traced by reading. In perform (XCUITestPhoneRunner.swift:177-212) only the sleeps notice a cancellation. keyboardIsUp, commandLockState and bannerOnlyIsUp return normally, and act and execute never check. This contradicts RunnerServer.swift:16-17, "nothing held back is carried out late".

It is broader than reported:
- It holds for every gesture, not only typing.
- After Stop no hung app is needed. typingRefusal waits up to 3 s for a keyboard inside execute, directly before app.typeText.
- The server does not notice that the client is gone (see the finding about the busy runner), so Stop cancels nothing on the runner's side. A command it has already received is carried out.

The app in front is still checked at the gesture, so the text goes into the app it was planned for.

Fix: Check `Task.isCancelled` as the first statement of `act`, as proposed, and once more directly before each `app.typeText` (in .typeText and in typeKey), because the keyboard wait lies between the two. For Stop this has an effect only once the server cancels the call when the client's connection ends.

**TAP-9. The parts of one look are read one after the other and never compared: a denied app's screen can go to the model under another app's name** confirmed, low.

Traced by reading. The text runner calls device_info first and then page_source with only visible_only and max_children. LoopCtrl's source then reads `cmd.bundleId ?? resolveForegroundBundleId()` at that later moment. The core's deny check sees only the reported bundle id. The driver does not compare them, and Known gaps mentions touches only.

Two limits. The window is one call long, and the next look stops the task. The picture half cannot happen today, because no picture is ever requested (supportsVision: false), and the tree of Jarvis's own runner is tied to its app. The text half cannot be met with a real LoopCtrl until the envelope exists.

Fix: Send `bundle_id: info.bundleID` with page_source, as proposed. By LoopCtrl's source an app that is no longer in front then gives an error, so the look fails and is read again: it fails closed. Check the app in front again after the screenshot in the change that first allows pictures.
