# Working behind another app, Live Activity: second wave, 2026-12-24

One reviewer attacked what landed on 24 December in this area, across the borders of the single crates and screens; a second reader ran or traced every finding, tried to refute it and added what was missed. The line numbers are of the state of about 21:00 UTC. Where the second reader corrects a fix, the correction counts.

| Id | Severity | Finding | State |
|---|---|---|---|
| BG-1 | medium | A run that ends behind another app is told to nobody: no message appears, and the message that called for the owner is taken away | fixed in `9c8016f` |
| BG-2 | low | When Jarvis comes to the front just while the Live Activity of a new run is being started, that run has no Live Activity and no Stop outside Jarvis | fixed in `01cf3906` |
| BG-3 | low | Stop on the Live Activity of a run that ended behind another app does nothing, and the activity stays on the lock screen | fixed in `01cf3906` |
| BG-4 | low | After a broken-off opening of Jarvis the message "Jarvis was interrupted" is gone, and the next suspension is told to nobody | fixed in `01cf3906` |
| BG-5 | low | After a suspension Jarvis trusts a dead silent player, and iOS suspends it again | fixed in `b0a9167` (a player that does not move is replaced) and `01cf3906` (never trusted after a gap) |
| BG-6 | low | The phone sounds twice for one interruption when Jarvis wakes just before the waiting message is due | fixed in `01cf3906` |
| BG-7 | low | After the first task a timer wakes the main thread every second for as long as Jarvis stays open | fixed in `01cf3906` |
| BG-8 | low | The message about a run that iOS ended is taken away when the next run in the background ends | fixed in `01cf3906` |
| BG-9 | low | The beat and the time limits behind another app use Task.sleep, against the project's own rule | fixed: the beats in `ccc7192`, the driver's pauses and time limits in `01cf3906`; the phone test measures whether the other waits need it (Q35) |

## BG-1. A run that ends behind another app is told to nobody: no message appears, and the message that called for the owner is taken away

`Shell/Sources/JarvisKit/Background/BackgroundRunning.swift:122`, medium

**Scenario.** Notifications are allowed; the phone lies unlocked on the desk (Auto-Lock Never, as PLAN.md advises for Away mode).
1. 14:00: the owner types "Turn off Wi-Fi" and does something else.
2. 14:01: Settings is in front, the run needs an OK, Jarvis posts "Jarvis needs your OK.". Nobody is there.
3. 14:11: the 600 s of the driver are over. The question counts as declined, its message is removed, the run ends as failed.
4. Three seconds later the silence ends and iOS suspends Jarvis.
5. 14:20: the owner picks up the phone.

The same gap in three other cases:
(a) The run simply succeeds behind another app (every typed, scheduled, skill or workflow run).
(b) The phone stays locked for 30 minutes: "Unlock to continue" is shown, then the run ends as interrupted and that message is removed.
(c) iOS suspended Jarvis for 35 minutes and showed "Jarvis was interrupted. Open it to go on.". On waking the run ends as interrupted and the message is removed, although nobody opened Jarvis.

Exceptions: a task started by voice is spoken at its end, and a paired device gets its own result.

**What happens.** No message is on the phone, and the other app is still in front. The Live Activity, the only other place, still says "Working" or "Waiting for your OK" (after 90 s "No news for a while"), because iOS drops the end sent by an app that is awake only through its silence. The owner believes that Jarvis is still at work, and never learns that it had asked.

**What should happen.** One fixed message that the run is over, gone when Jarvis is opened. docs/PLAN.md:178 lists "Notifications for decisions and results" as built. docs/ARCHITECTURE.md says of a run that a long suspension ended: "the run ends as interrupted and says so". QA.md B6 wants nothing to depend on a Live Activity update from the background.

**Proposed fix.** 1. OwnerNotices.swift:6-22: a third notice with fixed words, for example `ended = "jarvis.run-ended"`, "Jarvis has finished. Open it to see."
2. BackgroundRunning.taskEvent (122-125), after follow(): post it on .workflowFinished, and on .sessionFinished of a session without a workflow, when keepAlive.scene == .background. Leave it out after a Stop through stop(run:). Do not decide that by the status: an unanswered ask_user also ends as .cancelled.
3. Remove it when the scene becomes .front and when the next run starts.
The test helper expectReleased (BackgroundRunningTests.swift:83-85) expects no message after an end and must allow this one for runs that ended behind another app.

**Test.** BackgroundRunningTests, real driver over the demo phone:
(1) start, wait for the question, h.leave(), h.screen.set { $0.drops = true }, approve, wait for the end, 10 beats; expect !h.notices.now.shown.isEmpty; h.open(); expect it empty.
(2) The same with DriverConfiguration(humanTimeout: .milliseconds(700)) and nobody answering.
(3) demoLockedPolls: 1_000_000 with maxLockedWaitOverrideMs: 700.
All three fail today.

**Trace.** Path:
- BackgroundRunning.swift:122-125 taskEvent -> follow (127-135) -> activity.show(.over) -> .end (RunActivity.swift:255-258, 290-293), which iOS drops (docs/research/iphone/live-activity-free.md: 67 of 67 on iOS 27.2.1).
- OwnerNotices.swift:6-22 knows two notices only, needsYourOK and interrupted. followQuestion (BackgroundRunning.swift:139-148) removes the first, KeepAlive.set (160-164) with followNotice (311-316) removes the second.
- AppModel.swift:760-801 taskEvent posts nothing. The only other notifications are a workflow's Notify step and UnlockNotifier.
- Unanswered approval: SessionDriver.swift:467-479 answers approved: false after humanTimeout (DriverConfiguration.swift:74, 600 s); the broker withdraws the prompt (HumanPromptBroker.swift:168-179).
- Lock: SessionDriver.swift:283 and 740-748 -> UnlockNotifier.swift:18-20, 36-40.
- Suspension: SessionDriver.swift:619-645.
- The comment KeepAlive.swift:69-71 itself says the end is shown in "the history, the Live Activity, the notifications".

Run with the real driver and core:
- question open: messages=["Jarvis needs your OK."] ... nobody answered in time (failed, "the owner declined"): messages=[] waiting=[] Live Activity="working" awake=off
- locked for too long (interrupted): "Unlock to continue"=["await", "ended"] messages=[] waiting=[] Live Activity="working" awake=off
- the run is over (success): up=[needsOK 1/40] shown=[]
- suspended for 35 minutes: 61000 ms: iOS shows interrupted; 2104000 ms: interrupted taken away; shown=[]

Not openly missing: QA.md B4 is about questions, CHECKLIST.md:329 is general. The wording of an unanswered question is known (APP-7, APP-14); that nothing is told is not.

**Second reader: confirmed, medium.** True for the frozen copy; already fixed in the newest state (see fix).

Traced from the last event of a run: TaskCenter reports the end -> BackgroundRunning.taskEvent (122-125) -> follow() -> KeepAlive.set drops the last reason (160-165) -> followNotice (311-316) removes "Jarvis was interrupted"; followQuestion (139-148) removes "Jarvis needs your OK."; the driver clears "Unlock to continue" (SessionDriver.swift:740-748). AppModel.taskEvent posts nothing, and nothing brings Jarvis to the front. No guard stops this, and no test shows the opposite: the helper expectReleased (BackgroundRunningTests.swift:76-87) even demands that nothing is left.

My run with the real driver and core, on a simulated iOS that takes every update of the Live Activity ((scratch copy)): question open: "Jarvis needs your OK."; nobody answers, the run ends (failed, "the owner declined"): no message shown, none waiting. So the finding does not depend on iOS dropping the end: even an accepted result leaves the lock screen after 300 s. The three other cases (success, locked for too long, suspended for 35 minutes) I traced in the code and read in the first reviewer's logs; I did not run them again.

Medium: it happens at the end of every typed run, and the owner is left with a wrong belief. Nothing is lost, the result is in Jarvis.

**Second reader on the fix.** Nothing more to build. The newest state (/home/user/PhoneOs, cfcb0475) has it since commit 9c8016fb, made after this copy was frozen: one message according to how the run ended ("Jarvis is done.", "Jarvis stopped." without a sound, "Jarvis could not finish."), posted when the run ends while the scene is .background, gone when Jarvis is opened or the next run begins. It follows RunActivityTracker.ended, so by reading it covers all four cases: success, an unanswered question, a phone locked for too long, a suspension that was too long. It is better than the proposal, whose one sentence "Jarvis has finished" would also stand there after a failure.

Mark this finding as part (a) of GAP-1 in docs/reviews/2026-12-24/product-gaps.md, which already names that commit; parts (b) and (c) are open there.

## BG-2. When Jarvis comes to the front just while the Live Activity of a new run is being started, that run has no Live Activity and no Stop outside Jarvis

`Shell/Sources/JarvisKit/Background/RunActivity.swift:233`, low

**Scenario.** 1. Jarvis is in the background; the result of the run before is still on the lock screen (it stays 5 minutes).
2. The owner presses the Action Button with "Ask Jarvis" and says "Turn off Wi-Fi". The intent opens Jarvis, and its perform() starts the run while the scene is still inactive.
3. RunActivityController removes the old activity and asks iOS for the new one. Both calls wait for iOS, away from the main thread.
4. In that moment the scene becomes active: cameToFront() finds shown == nil and sets clean = false.
5. iOS has started the new activity. The controller notes it as shown, and then carries out .removeAll because clean is false.

Second form: the start was asked for before Jarvis counted as in front (a paired device's run while the owner is opening Jarvis). iOS refuses, and the refusal is noted after cameToFront() had cleared it.

**What happens.** First form: the new activity is taken off at once while the controller believes it is shown. Every later update goes to nothing, also when Jarvis comes to the front again, so the whole run has no Live Activity. Second form: none until Jarvis comes to the front another time. The run then drives another app without the only Stop outside Jarvis; the owner has to open Jarvis to stop it.

How often is not measured: the scene change must fall into the start (some tens of milliseconds by estimate, longer with an old activity to remove). The intent puts the two next to each other.

**What should happen.** The activity of the run is up as soon as Jarvis is in front.

**Proposed fix.** Two lines in perform(_:):
- in .removeAll (274) also `(shownRun, shown) = (nil, nil)`, so that what runs is started again after the removal
- in the catch of .start (283) `(shownRun, shown) = (nil, nil)` and `if clean { refusedRun = run }`
Tried in a copy of the class: 0 of 2,000 random orders of runs, scenes and answers end with a wrong activity. The unchanged class: 81 of 1,500.

**Test.** RunActivityTests with a port whose start hangs on a latch: controller.show(working, for: "a"); wait until the start was asked for; controller.cameToFront(); release the latch; settle; expect port.now.up?.run == "a". A second case where the start asked for before cameToFront() is refused. Both fail today. No existing test calls cameToFront() during a start.

**Trace.** Path:
- AskJarvisIntent.swift:8 (openAppWhenRun), 15 -> AppModel.swift runAndWait -> startRun -> TaskCenter -> BackgroundRunning.swift:122-135 -> RunActivity.swift:219-222, 262-281.
- Scene: AppModel+Background.swift:203 -> 89-91 -> BackgroundRunning.swift:80-84 -> RunActivity.swift:231-235.
- Then line 243 returns .removeAll, 273-275 leaves shownRun and shown set, 250-254 goes on with .update, and SystemRunActivity.update (BackgroundAdapters.swift:254-256) finds current == nil (removeAll cleared it, 240).
- Refused form: 283 sets refusedRun after 232 had cleared it, and 250 then returns nil.

Run:
- refusedAtFirst=false, 40 s later: up=[nothing] starts=1 updates=0 removals=3 history=["working"] shownRun=a
- refusedAtFirst=true, 40 s later: up=[nothing] starts=0 shownRun=nil
- with BackgroundRunning and a real run (iOS calls of 150 ms): up=[nothing] starts=1 removals=3 busy=true

**Second reader: confirmed, low.** RunActivity.swift: the main actor is free during both waits of .start (278 and 280), so cameToFront() (231-235) can run in between. It finds shown == nil and sets clean = false. After the start, .removeAll (273-275) takes the new activity away but leaves shownRun and shown set. From then on every update goes to an activity that is gone, and coming to the front again only sends one more update. Refused form: the catch (283) notes the refusal after cameToFront() has cleared refusedRun, and line 250 then returns nil. No test calls cameToFront() during a start.

My run with a port whose start hangs on a latch, looked at 40 s later ((scratch copy)): accepted start: nothing up while the controller believes the run is shown; refused start: nothing up. With the proposed fix the activity is up in both.

How often the scene change falls into the start depends on iOS and cannot be measured here. The owner can still open Jarvis and stop the run there, hence low. The newest state (cfcb0475) has the same code.

**Second reader on the fix.** As proposed: in .removeAll also `(shownRun, shown) = (nil, nil)`; in the catch `(shownRun, shown) = (nil, nil)` and `if clean { refusedRun = run }`.

One line is missing in the proposal: `(shownRun, shown) = (nil, nil)` also at the beginning of .start, before line 278. A run can start while the controller still counts the run before as shown. cameToFront() then sets `again` instead of `clean = false`, and a refused start stays refused. My third case (refused right after another run) ends with nothing up under the proposed fix, and with the activity up once this line is there.

## BG-3. Stop on the Live Activity of a run that ended behind another app does nothing, and the activity stays on the lock screen

`Shell/Sources/JarvisKit/Background/BackgroundRunning.swift:109`, low

**Scenario.** 1. A run starts in Jarvis (Live Activity "Working" with Stop) and works in another app.
2. It ends there. Jarvis tells iOS the end, and iOS drops it without an error, as it does for an app that is awake only because of its sound.
3. Seconds later iOS suspends Jarvis.
4. The lock screen and the island go on saying "Working", after 90 s "No news for a while. Open Jarvis to see.", with the Stop button.
5. The owner presses Stop, once or five times.

**What happens.** iOS wakes Jarvis for the button. stop(run:) sees that the run is over and returns false; stopAndSettle finds nothing to wait for and returns. The activity stays as it was until Jarvis is opened (iOS keeps one up to 8 hours). Had Jarvis been closed meanwhile, the same press would remove it, because a launch removes what was left behind.

**What should happen.** The activity goes, as it does for a Jarvis that was closed. ARCHITECTURE.md says that Stop after the end "does nothing", and that nothing depends on the updates iOS drops. But this button is only still there because the end was dropped, and then it answers to nothing.

Caveat: whether iOS accepts the removal from inside the button's action is on the list of open phone tests in live-activity-free.md. The same file says that even a start is allowed there.

**Proposed fix.** In stopAndSettle, after line 110: `if !stopped { activity.cameToFront() }`. With nothing shown that is one removeAll, and the loop below already waits for it. With another run going on it only tells that run's state again. The existing test settles() (BackgroundRunningTests.swift:374-379) counts `removals == 1` and needs `>= 1`.

**Test.** BackgroundRunningTests: start, wait for the question, h.leave(), screen.drops = true, approve, wait for the end, 10 beats, screen.drops = false, await h.running.stopAndSettle(run: run); expect h.screen.now.up == nil. Fails today.

**Trace.** Path:
- RunLiveActivity.swift:70-82 (a dropped end leaves working or needsOK, so canStop stays true), 149 -> JarvisActivityIntents.swift:58-63 -> AppModel+Background.swift:102-104 -> BackgroundRunning.swift:109-115.
- stop (99-103) returns false because tracker.ended != nil.
- RunActivity.swift:290-292 counts the dropped .end as done, so next == nil and isSettled is true at once.

Run:
- after Stop: up=[needsOK 1/40] starts=1 updates=1 removals=2
- told once more (the fix): up=[nothing] removals=3

iOS dropping such updates: docs/research/iphone/live-activity-free.md, 67 of 67 on iOS 27.2.1.

**Second reader: confirmed, low.** stop(run:) returns false because tracker.ended is set (BackgroundRunning.swift:99-100). RunActivity.swift:290-293 sets shown = nil before it tells iOS the end. When iOS drops that end, nothing is left to tell: isSettled is true at once, and stopAndSettle (109-115) returns without a word to iOS.

My run with the real driver and core ((scratch copy); the end is dropped, updates get through again before the press): after Stop the old activity is still up and says "needs OK"; with the fix it is gone.

It rests on iOS dropping the end. docs/research/iphone/live-activity-free.md records that (67 of 67 on iOS 27.2.1); nobody has measured it on this phone. Opening Jarvis clears the activity, hence low. In the newest state (cfcb0475) the button does the same nothing; the activity only goes stale after 15 s instead of 90, and "Jarvis is done." also stands there.

A relative with more weight: another run was started behind another app, so iOS refused its activity, and the only activity up is the old run's. Its Stop does nothing while Jarvis is at work. My run: after the press Jarvis is still busy and the old activity still up.

**Second reader on the fix.** As proposed, in stopAndSettle after line 110: `if !stopped { activity.cameToFront() }`. The test settles() (BackgroundRunningTests.swift:374-379) then needs `removals >= 1`.

The same line helps the relative: the press takes the old activity away and starts one for the run that goes on, with a Stop that works (seen in my run; live-activity-free.md says iOS allows a start from inside a LiveActivityIntent).

Two things to know:
- live-activity-free.md:101 says that one tap can arrive twice within 3 to 110 ms. If the run has ended in between, the second one would take the result "Stopped" away at once. To keep it, do this only when the run ended more than some 5 s ago.
- Whether iOS accepts an update or a removal from inside the button's action is an open question of the phone test (live-activity-free.md:55).

## BG-4. After a broken-off opening of Jarvis the message "Jarvis was interrupted" is gone, and the next suspension is told to nobody

`Shell/Sources/JarvisKit/Background/KeepAlive.swift:173`, low

**Scenario.** 1. A run works behind another app. iOS suspends Jarvis for 10 minutes (a call) and shows "Jarvis was interrupted. Open it to go on.". Jarvis wakes and goes on.
2. The owner taps the message and swipes home at once: the scene becomes inactive and goes back to background without having been active.
3. Later iOS suspends Jarvis again, this time for good.

**What happens.** In step 2 the message is removed, because the scene is no longer .background. But `told` is reset only for .front. So no new message waits ahead, and in step 3 nothing appears: the run stands still and the owner has no message at all. This order of scenes is rare on a phone.

**What should happen.** The message stays until Jarvis was really in front, or the next suspension is told again. The comment in the code says "told once, until Jarvis is opened or nothing needs it any more".

**Proposed fix.** setScene, line 173-174: reset for every scene in which the message is removed, `if new != .background { (tellAtMs, told) = (nil, false) }`. The rest of the .front branch stays as it is.

**Test.** KeepAliveTests: run on, h.leave(), 3 beats, suspended for 600 s, notices.timePasses(), 5 beats; setScene(.covered); setScene(.background); expect notices.now.waiting[.interrupted] != nil. Fails today.

**Trace.** Path:
- KeepAlive.swift:304 sets told = true.
- setScene (169-183) resets it only in the .front branch (173-174).
- followNotice (310-317) removes the message for every scene but .background (314).
- Back in the background, line 318 `guard !told` returns before a new one is posted.

Run, today:
- 61000 ms: iOS shows interrupted; 609000 ms: interrupted taken away; suspended again for 10 minutes: shown=[] waiting=[]
With the fix: waiting at 669000 ms, and iOS shows it in the second suspension.

400 random orders of calls, Siri, scenes, suspensions and voice: 8 end without a message shown or ahead, 0 with the fix.

**Second reader: confirmed, low.** KeepAlive.swift: iOS has shown the message, told = true (304). Going from .background to .covered removes it (310-314), but setScene resets told only for .front (173-174). Back in the background, line 318 returns before a new message is posted.

My run ((scratch copy)): after the half opening nothing is shown and nothing waits, and the next suspension shows nothing either. With the fix one waits, and iOS shows it. Random orders of runs, scenes and suspensions (run2.log in the same folder): 3 of 164 end this way today, 0 of 170 with all fixes.

Rare on a phone, because the scene must become inactive and go back without having been active, hence low. The newest state (cfcb0475) has the same lines.

**Second reader on the fix.** As proposed: in setScene `if new != .background { (tellAtMs, told) = (nil, false) }`; the rest of the .front branch stays.

That is not enough for a suspension that is found while Jarvis is half open (.covered). beat() (195) posts for every scene except .front and sets told, and followNotice() takes the message away in the same beat. The suspension after that is again told to nobody; my run shows it with the proposed fix too. So also change line 195 from `scene != .front` to `scene == .background`. With both lines a message waits again.

## BG-5. After a suspension Jarvis trusts a dead silent player, and iOS suspends it again

`Shell/Sources/JarvisKit/Background/AudioSessionCoordinator.swift:248`, low

**Scenario.** 1. A run works behind another app.
2. iOS takes the audio session without a report and suspends Jarvis for 30 s.
3. Jarvis runs again. The player from before still says isPlaying == true. A shipping app reports exactly that: "player.isPlaying reports true for a while after the session is taken" (LoopFollow PR 745, quoted in docs/research/iphone/audio-keepalive.md).

**What happens.** wokeUp() calls reapply(), which sets the category and activates the session. It starts no new player, because the old one claims to play. The state is "on", no background time is asked for, and the check on every beat believes the player too. Nothing sounds, so iOS suspends Jarvis again seconds later. It heals only if isPlaying turns false while Jarvis still runs. This rests on one developer's report and is not measured on our phone.

**What should happen.** Rules 5 and 6 of that research file: do not trust isPlaying after a gap; set the category, activate, create a new player, play. The coordinator already does this when the output changes (276-280, "A new start, whatever the player says about itself").

**Proposed fix.** In reapply() (248-252) call `port.stopSilence()` before serveTheRest(). Every caller means "start again": a gap, the end of an interruption whose beginning was never reported, a player that stopped, another output.

**Test.** KeepAliveTests: run on, leave, 10 beats; phone.set { $0.isActive = false; $0.playerIsDeaf = true }; the clock goes on by 30 s; 5 beats; expect phone.now.keepsRunning. Fails today.

**Trace.** Path:
- KeepAlive.swift:299-302 wokeUp -> audio.reapply() -> AudioSessionCoordinator.swift:248-252 -> serveTheRest -> apply: line 342 `if !port.isPlayingSilence { try port.startSilence() }`.
- Line 271 (an end without a beginning) takes the same way. check() (257-259) asks the same question on every beat.
- BackgroundAdapters.swift:99-100 says itself that an old player "may never sound again".

Run:
- five beats after waking: state=on keepsRunning=false isPlaying=true log=["category playback", "activate"] backgroundTime=0
- with stopSilence() before reapply(): keepsRunning=true

**Second reader: plausible, low.** The path in the code is right: wokeUp (KeepAlive.swift:299-302) -> reapply() (AudioSessionCoordinator.swift:248-252) -> apply(), where line 342 starts no new player as long as the old one says that it plays; check() (257-259) asks the same question. That breaks rules 5 and 6 of docs/research/iphone/audio-keepalive.md. My run with a player that only claims to play ((scratch copy)): five beats after waking the state is "on", but nothing keeps Jarvis running.

Whether iOS ever leaves Jarvis in that state cannot be checked here. The quoted source (LoopFollow) speaks of an interruption that iOS did report. There Jarvis is already right: sessionGone() (293-299) stops the player, and the claim 2 s later makes a new one. This also holds when the report arrives only after waking (my run: kept running four beats after the late report), which the finding's "It heals only if isPlaying turns false" overlooks. What remains is a session lost without any report.

The owner is told in any case: "Jarvis was interrupted. Open it to go on." comes 2 s after waking. Hence low.

**Second reader on the fix.** The newest state (cfcb0475) already has an answer, commit b0a91670: check() compares the player's position on every beat and starts a new player when it stands still. After waking, a dead player is replaced within a beat or two (read, not run). This also covers a silent loss without a suspension, which the proposal does not. It is listed there as IPH-9 in docs/reviews/2026-12-24/real-iphone.md.

Without that commit the proposal is right: `port.stopSilence()` in reapply() before serveTheRest(). It does no harm to the other callers.

## BG-6. The phone sounds twice for one interruption when Jarvis wakes just before the waiting message is due

`Shell/Sources/JarvisKit/Background/KeepAlive.swift:193`, low

**Scenario.** 1. 12:00:00: Jarvis goes behind another app during a run; the message waits for 12:01:00.
2. 12:00:03: iOS suspends Jarvis (a call).
3. 12:00:58.5: Jarvis runs again.

**What happens.** The message is not due yet, so Jarvis plans to tell it itself 2 s after waking, and does not take the waiting one back. iOS shows it at 12:01:00 with its sound; at the next beat Jarvis posts the same message again, with sound. It needs a wake in the last 2 to 3 seconds before the message is due, so it is rare.

**What should happen.** One message for one interruption. The comment in lines 41-42 says: "Either way the owner is told once".

**Proposed fix.** In beat(), 195-198, before `waiting` is cleared: `let shownByIOS = waiting.map { now >= $0.dueMs } ?? false`, then `if !shownByIOS { notices.post(.interrupted) }`. told and posted are set in both cases.

**Test.** KeepAliveTests with a NoticePort that has a clock and counts alerts: run on, leave, 3 beats, suspended for 55.5 s, 8 beats; expect 1 alert. Today there are 2.

**Trace.** Path:
- KeepAlive.swift:299-305 wokeUp: now < waiting.dueMs, so told stays false and tellAtMs = now + 2 s. While tellAtMs is set, followNotice (318) neither moves nor removes the waiting one.
- iOS shows it when it is due.
- beat (193-198) then clears `waiting` without looking whether it was due, and posts again (OwnerNotices counts every post as a new one, 56-60).

Run:
- today: alerts=2, 61000 ms: iOS shows interrupted; 61500 ms: Jarvis posts interrupted
- with the fix: alerts=1
It also came up by itself in 1 of 400 random orders (suspended for 54383 ms).

**Second reader: confirmed, low.** KeepAlive.swift, wokeUp (299-306): the waiting message is not due yet, so told stays false and tellAtMs becomes now + 2 s. While that is set, followNotice (318) neither moves nor removes the waiting message, and iOS shows it when it is due. Then beat() (193-199) clears `waiting` without looking and posts again. OwnerNotices counts every post as a new one (56-60), and the adapter gives each a sound (BackgroundAdapters.swift:183).

My run, Jarvis awake again 1.5 s before the message is due ((scratch copy)): 2 sounds today (at 63000 ms by iOS, at 64500 ms by Jarvis), 1 with the fix. Random orders: 2 of 164 today, 0 of 170 with all fixes.

Only a wake in the last 2 to 3 s before the message is due does it, and the harm is one sound too many, hence low. The newest state (cfcb0475) has the same lines.

**Second reader on the fix.** As proposed: in beat(), before `waiting` is cleared, `let shownByIOS = waiting.map { now >= $0.dueMs } ?? false`, then post only `if !shownByIOS`. told and posted are set in both cases.

Do not take the waiting message back in wokeUp() instead: if iOS suspends Jarvis again within those 2 s, nobody would tell the owner.

## BG-7. After the first task a timer wakes the main thread every second for as long as Jarvis stays open

`Shell/Sources/JarvisKit/Background/KeepAlive.swift:274`, low

**Scenario.** 1. Open Jarvis and run one task to its end.
2. Leave Jarvis open with nothing running, for example in Away mode for hours.

**What happens.** The one-second beat never ends. Each beat asks the audio coordinator several times, reads the task centre, the broker and the settings, and looks at the Live Activity. A single beat costs little, but it goes on until iOS suspends or ends Jarvis.

**What should happen.** "While nothing needs it there is no timer" (KeepAlive.swift:32). ARCHITECTURE.md says the same: "without a reason there is no timer, no sound and no session".

**Proposed fix.** Drop `!self.working` from the condition in line 274. The follow task in flight finishes by itself, and the next reason starts the loop again. Tried in a copy over two runs in a row: one beat after the end, and the timer starts again with the next run.

**Test.** KeepAliveTests.realTimer (357-374) is meant to show this. But it stops looking at the first further beat and allows exactly one, so it passes. Sleep 4 s after state == .off, then expect beats <= last + 1. Fails today.

**Trace.** Path:
- The loop (268-279) calls beat() and reads the condition in the same main-actor turn.
- beat() (186-205) always ends in follow() (203), which sets working = true (232) and clears it only in a task that runs later (233-239).
- So `!self.working` in line 274 is never true, and `loop = nil` (275) is never reached.

Run with the real timer:
- beats until the session was given back: 6; in the 8 s after that: 8 (state off, reasons [])
- with the fix: 1 beat in the 4 s after the end, in both rounds

**Second reader: confirmed, low.** KeepAlive.swift: the loop calls beat() and reads its condition in the same turn of the main actor (272-274). beat() always ends in follow() (203), which sets working = true (232) and clears it only in a task that runs later. So `!self.working` is never true at line 274, and the loop never ends.

My run with the real timer, two rounds ((scratch copy)): 4 beats in the 4 s after the session was given back, both times; with the fix 1. The test that should see this, realTimer (KeepAliveTests.swift:357-374), stops at the first further beat and allows one.

It contradicts KeepAlive.swift:32 and docs/ARCHITECTURE.md ("without a reason there is no timer"). The cost is one small wake-up a second while Jarvis is open and idle; in the background iOS suspends it. Hence low. The newest state (cfcb0475) has the same line.

**Second reader on the fix.** As proposed: drop `!self.working` from line 274. I tested the one thing that condition could have been for: an audio claim that iOS answers only after the timer has stopped. It is still given back, because the follow task does that itself (my run with a claim that takes 5 s: session inactive, state off).

Change realTimer so that it watches for about 4 s and expects at most one more beat.

# Found by the second reader

## BG-8. The message about a run that iOS ended is taken away when the next run in the background ends

low

Shell/Sources/JarvisKit/Background/KeepAlive.swift:314 (with 321-323). A relative of the first and the fourth finding.

Scenario:
1. iOS ends Jarvis in the middle of a run. A minute later it shows "Jarvis was interrupted. Open it to go on.".
2. Before the owner looks, a Shortcuts automation runs a workflow (RunJarvisWorkflowIntent, openAppWhenRun = false). Jarvis starts in the background and leaves the message up, as intended (BackgroundRunning.swift:74).
3. For this second run followNotice() puts its own waiting message under the same identifier and sets posted = true.
4. The workflow ends. Because posted is true, notices.remove(.interrupted) takes away the waiting message and also the one shown for the Jarvis before (BackgroundAdapters.swift:192-196 removes pending and delivered).

What happens: no message says any more that the first run was cut off. The comment in lines 312-313 promises the opposite: it "stays until the owner opens Jarvis". In the newest state (cfcb0475, same lines) "Jarvis is done." of the second run then stands in its place and reads as if the first one had been finished (read, not run).

Run with the real run glue, driver and core ((scratch copy)): started in the background, the message is there; the second run is over (success), no message, log "interrupted taken away". It also came up in 3 of 164 random orders. The test leftByTheLastOne (KeepAliveTests.swift:312-328) opens Jarvis before it starts its own run and therefore does not see it.

Fix: a second call on NoticePort that takes back only what still waits (removePendingNotificationRequests alone). In the background followNotice() uses that one. It uses `remove` only when the scene is not .background, or when this Jarvis's own message was shown. That needs a flag of its own, set where told becomes true (lines 196 and 304) or when `waiting` is due; told cannot serve, because set() resets it (163) before followNotice() runs. With this in a copy of the classes the message stays (0 of 170 random orders wrong). If the phone shows that adding the waiting message already takes the shown one away, the waiting one needs an identifier of its own.

## BG-9. The beat and the time limits behind another app use Task.sleep, against the project's own rule

low

Not proven on a phone. It rests on one report, and another report speaks against it (docs/research/iphone/audio-keepalive.md:99: an app kept awake by audio seems to keep normal processor priority). I list it because rule 11 in docs/research/iphone/cpu-limit.md:27 says: "Use GCD or other monotonic timers for rests, deadlines and progress reports, not Task.sleep", and these places do not follow it: KeepAlive.swift:270 (the beat), SessionDriver.swift:580 (the watch for a suspension) and 788 (the watch for a lock), IORace.swift:73 (every time limit). The newest state (cfcb0475) is the same.

The report (OpenMinis, BrowserUseManager.swift, an app kept awake by silent audio): a limit of 10 s fired after about 42 s; a GCD timer stayed on time.

What would happen here:
(a) If waits take four times as long, a limit of 20 s for a call to the runner fires after about 84 s, and the owner's 600 s after about 42 minutes.
(b) If a beat comes more than 10 s late, SuspensionWatch takes it for a suspension. Its comment says that a false alarm "costs one more look at the screen". It costs more. The owner gets "Jarvis was interrupted. Open it to go on." with a sound, although the silence never stopped. The driver also throws away the answer the model is computing, asks again, and does not count that time against the task.
My runs ((scratch copy)): one beat 12 s late while the silence plays: the untrue message is shown. The extreme case, every answer hit by such a beat: 99 answers computed, no command sent, 0 of 1,188 s counted; only the test's limit of 200 effects ended it (the app's is 2,000).
A slow-down by a factor of 4 alone does not lead to (b), because the beat is only 1 s long; that needs a fixed delay of more than 10 s.

Fix: measure first. The pulse of the phone test runs on a thread of its own (PhoneTestPulse.swift in the newest state) and cannot show this. Let the phone test also note how late a Task.sleep of 1 s and of 10 s returns behind another app while the model computes. If it is late, put one Dispatch timer on a background queue behind these four places, as VoiceAdapters.swift:139 does already.

# Suspicions that turned out to be handled

- Silence, listening and speaking hand over cleanly: 60 random sequences of a run, voice, calls, music, output changes and scenes on the real core and one audio session (61 typed tasks). The silence was there whenever a run was still going on at the end of a sequence, nothing listened behind another app, "Hey Jarvis" was heard again in front, and everything was given back.
- Calls, Siri, output changes, refused activations and suspensions: in 400 random orders the silence always came back while it was needed, there was never more than one background task, and everything was given back afterwards. Only the bookkeeping of the two message findings failed.
- The question's notification is there exactly while the question waits behind another app: 60 random sequences of runs, answers and scenes, also with slow iOS calls, 0 wrong. A post and a removal cannot overtake each other (OwnerNotices).
- Reasons to stay awake are read from the state on every event and beat, not counted, so no way a run ends leaves one behind.
- The scene is covered before it is background, so voice gives the microphone back without a deactivation behind another app.
- A refused microphone claim puts the silence back; if that fails too, the claim is reported lost and tried again after 2 s with new background time.
- Every granted background time is given back: on expiry, once the silence plays, in front, and at the end.
- An audio service reset counts as an interruption that began and ended; a new or lost output (headphones, car) starts a new player whatever the old one says.
- Stop pressed twice, on an old activity or for another run stops nothing else. A Jarvis that iOS starts only for that button removes the activity left behind.
- A Live Activity start refused in the background is tried again in front (except in the race reported); switching the setting off, or the run ending, while a start is in flight is ended correctly.
- Lock screen text: the Live Activity has no field for the task, a question or screen text. The app name needs the owner's setting and comes only from the owner's or Jarvis's own lists. The two notices have fixed words, "Unlock to continue" one of two fixed sentences, and a workflow's Notify text is the owner's own.
- "Unlock to continue" from a run that Jarvis did not live to finish is cleared at launch (AppModel.swift:469).
- A command in flight when iOS suspends Jarvis is recorded as "may or may not have happened". One decided before is stopped by CommandPermit right before the bytes leave, in both runner clients, and is not retried.
- Time asleep counts neither against the task's time nor against the owner's time to answer; more than 30 minutes ends the run as interrupted.
- A workflow's question without a time limit keeps Jarvis awake for hours: already known as WF-6 and APP-4.
- A question nobody answers is recorded as "declined" or "Cancelled by the owner.": already known as APP-14 and APP-7.
- The Talk control waits at most 5 s for voice and the front, then opens the keyboard; it never starts listening later, and pressed twice it does not switch listening off.
- The widget's link accepts exactly two addresses, and the scheme is not registered with iOS, so no page or other app can open it.
- SystemMonotonicClock goes on while Jarvis is suspended, so gaps are measured correctly.
- NoticeTaps returning no presentation in front hides nothing: the run view shows the same.
- project.yml: the audio background mode, Live Activity support, the extension's compile flag and the version numbers agree with the code.
