# Time limits and slow answers: second wave, 2026-12-24

One reviewer attacked what landed on 24 December in this area, across the borders of the single crates and screens; a second reader ran or traced every finding, tried to refute it and added what was missed. The line numbers are of the state of about 21:00 UTC. Where the second reader corrects a fix, the correction counts.

| Id | Severity | Finding | State |
|---|---|---|---|
| TIME-1 | medium | When an app needs more than about three seconds to react, Jarvis reports the finished task as failed, and asks a second time about a purchase that already went through | fixed in `fc22d3b3` |
| TIME-2 | medium | A Shortcut that the runner opened slowly is reported as "did not run", so the owner is told that it did not happen and Jarvis offers to run it a second time | fixed in `b134270f` (the same as TOOL-1) |
| TIME-3 | medium | When iOS delays Jarvis's one-second timer by more than ten seconds while the model computes, every finished step is thrown away and computed again, for hours and without an end | fixed in `1aad99a6` (the late timer itself was never shown on an iPhone) |
| TIME-4 | low | The reply that only says that the task is finished is thrown away when it comes after the ten minutes, so a task that is done is reported as "ran out of time" | fixed in `c263bbdd` |
| TIME-5 | low | A workflow's hour counts the time the phone is locked or Jarvis is suspended, so a workflow whose tasks all succeeded ends as "ran out of time" and its last steps never run | fixed in `8498eca9` |
| TIME-6 | low | After a suspension the owner's time to answer grows by the whole length of the suspension instead of the rest of his ten minutes, so a question can hold Jarvis for hours | fixed in `8498eca9` |
| TIME-7 | low | A notification that stays on the screen (banner style "Persistent") makes Jarvis refuse every touch for minutes and then give up, and neither the model nor the owner is told why | fixed in `c263bbdd` |
| TIME-8 | low | The loaded model is not given back after a task that ends behind another app, because iOS suspends Jarvis long before the five minutes are over | decided otherwise in `35262cd`: it stays, so that the next task starts at once (ARCHITECTURE, *On-device model*, Running) |
| TIME-9 | medium | A button that reacts late and stays the same is pressed a second time, although Jarvis's own look right before the second press already shows that the first one worked | fixed in `fc22d3b3` |
| TIME-10 | medium | A task in an app whose pages each need more than three seconds ends after the fourth step with "Gave up after 4 failed actions in a row.", although every step worked | fixed in `fc22d3b3` |
| TIME-11 | low | An "Ask you" question of a workflow counts the time Jarvis was suspended, so after a long call it is gone before the owner can answer | fixed in `8498eca9` |
| TIME-12 | low | A runner that is busy for more than six seconds counts as missing, so a scheduled workflow is lost for that day and a start right after Stop is refused with "The runner does not answer." | fixed in `548c476a` |

## TIME-1. When an app needs more than about three seconds to react, Jarvis reports the finished task as failed, and asks a second time about a purchase that already went through

`core/jarvis-agent/src/session.rs:3326`, medium

**Scenario.** Times used: a look 0.6 s, a command 1 s, a reply of the model 11 s.
(1) Task "Clock me in". 13.2 s: tap on "Clock in". The app talks to its server and shows "Working since 9:00" only 5 s later, without a spinner. 13.8 s and 15.2 s: the two looks of the check still show the old page, so the step is recorded as "failed: nothing changed on screen". 26.2 s: the model, told so, chooses the same tap. The fresh look at 26.8 s shows "Working since 9:00", so the tap is not sent. 37.8 s: the model says done, "You are clocked in since 9:00."
(2) Task "Buy the headphones", the shop's answer comes 5 s after the tap. 16.6 s: the owner approves 'Tap "Buy now" in Shop. Amounts on screen: $129.00. Recipient not verified'. 18.2 s: the tap. 31.2 s: the model is told "failed: nothing changed on screen" and chooses the tap again. The owner is asked at once, on the page read at 20.2 s, with exactly the same words.

**What happens.** (1) ends Failed: "Not confirmed: the last step failed (tap (2) 'Clock in' -> failed: nothing changed on screen), and nothing worked after it."
(2) If the owner declines the second question, because he has approved this already, the task ends Blocked with "Not done: the owner declined 'Tap 'Buy now' in Shop ...', and nothing was done after that", although the headphones are bought. If he approves it, the tap is not sent ("the screen changed after the owner approved it") and the task ends Failed, "Not confirmed". In every case the owner has a reason to do it again by hand.

**What should happen.** Success: the screen has changed since the step that was called failed. No second question about a purchase on a screen that is older than the shop's answer.

**Proposed fix.** For a step whose only failure is RESULT_NO_CHANGE (session.rs:5191-5196) keep the screen from before it, as `unanswered` does (3333-3342, the fix of RUN-2), instead of setting `last_failed`. Then `done` is Failed only when `diff(before, current).changed` is still false. Do it together with RUN-3's fix (otherwise tap, wait, done also ends as Failed) and with RUN-16's flag for an incomplete recording (otherwise the task that now succeeds teaches a routine without this step). For a touch the owner has approved and that is proposed again after "nothing changed", take a fresh look before asking.

**Test.** scratchpad/wave2-time/review_time_agent.rs: r1_a_late_effect_then_the_same_tap_then_done (expects Success, fails today), r2_a_late_purchase_second_question_declined and r2b_a_late_purchase_second_question_approved (show the second question and the two wrong endings); r1b_control_an_effect_after_two_seconds is the control and passes.

**Trace.** Path: verify, session.rs:5180-5196, takes one more look after VERIFY_SETTLE_MS = 800 ms (225; the comment 217-224 says "past 3 s after the tap, beyond what any run showed", and those runs were on the simulator) -> record_failure 5378-5384 sets `last_failed` -> only record_success clears it (5352) -> the fresh look that shows the effect goes through screen_changed 2432-2438, which adds a note and clears nothing -> done 3326-3332 returns Failed without looking at the screen. Second question: act_on_reply 2281-2292 asks an old plan at once, without a fresh look (R24).
Run (agent1.log): R1 ends at 37.8 s with the Failed text above. R2: 2 questions with identical text, Blocked. R2b: 2 questions, "not done: the screen changed after the owner approved it (the text "Wireless Headphones" is now "Thank you for your order")", Failed. R1b (effect after 2 s): Success.
Different from RUN-2 (late answer of the runner, fixed) and from RUN-16 (same cause, but only about the learned routine; its fix changes nothing here). The simulated phone's slow pages show "Loading..." at once, which counts as a change, so this was never seen there.

**Second reader: confirmed, medium.** Traced and run again on the frozen copy; both scenarios reproduce.
(1) Failed at 37.8 s, "Not confirmed: the last step failed (tap (2) 'Clock in' -> failed: nothing changed on screen)". Control with an effect after 2 s: Success.
(2) Second question declined: Blocked at 47.2 s. Approved: the tap is not sent ("the screen changed after the owner approved it"), Failed at 48.9 s.
I found no guard. `verify` (session.rs:5180-5200) concludes after one settle wait of 800 ms. `record_failure` (5378) sets `last_failed`. The fresh look that shows the effect (2366, 2432) only adds a note. `done` (3326-3331) never compares the screen, although the branch right below it does so for a command without an answer (3333).
My own test (wave2-time-verify/review_timeverify_twice.rs) goes further: with a shop that needs 25 s, "Buy now" is really sent twice (17.2 s and 36.8 s). The two questions are word for word the same and nothing says that the first tap was already sent.
Limits: a spinner or a loading text counts as a change, and slower looks on a phone make the window longer. So this needs a slow server without any sign on the screen.
Newest state (0bf77d1): the same for this case.

**Second reader on the fix.** Do not record "nothing changed" after a touch as a failure but as a result that is not known yet, with the screen from before it. In the newest state the mechanism exists: `evidence.unknown(what, a new Silence for "no change seen yet", pending.before, tried_step)` and `result_unknown = true`, plus `budget.record_failure()`. This gives:
- `Evidence::seen` clears it as soon as a later screen differs. It must then also take back the counted failure.
- `done` is Failed only while `diff(before, current).changed` is false.
- The incomplete recording is not learned (RUN-16).
- A second risky try carries the warning that it may already have happened. The wording needs its own version, because `tried_note` says "the phone did not answer the first try".
Also: in `act_on_reply` take the fresh look before asking when the same step was already sent in this task. Scrolls and Return keep their own results.

## TIME-2. A Shortcut that the runner opened slowly is reported as "did not run", so the owner is told that it did not happen and Jarvis offers to run it a second time

`Shell/Sources/JarvisKit/Tools/Native/ShortcutTools.swift:214`, medium

**Scenario.** Jarvis works behind another app; the owner's Shortcut "Order lunch" is on his list. 1. The model calls the Shortcut's tool. Jarvis is not in front, so the link goes through the runner (`openUrl`). 2. `XCUIDevice.shared.system.open` starts the Shortcuts app and returns late: an app start takes 2 to 10 s, and XCTest's idle waits alone reached 26 s for a tap and 60 s for an activation. 3. After 16 s the runner's server answers "act did not answer (timed out after 16.0 seconds)". 4. The Shortcut runs and orders lunch.

**What happens.** The model and the owner are told: 'The Shortcut "Order lunch" did not run: Jarvis is not in front, ...; the runner did not open it: ... act did not answer (timed out after 16.0 seconds).' This also happens when the Shortcut's own answer has already arrived, because the token is forgotten. The model runs it again. The owner is asked once more, but the question only says 'Run the Shortcut "Order lunch"' and not that it may have run already. If he says yes it runs twice; if not, the task still ends with "did not run", and he orders again by hand.

**What should happen.** "It was started but has not answered; it may be running still; do not start it again", the words the code already has for a Shortcut without an answer (254-255), or simply the Shortcut's answer when it comes.

**Proposed fix.** In `RunnerLinkOpener.open` (214-216) do not treat a timeout or a lost connection as `.refused`. Return "perhaps opened", so that `ShortcutRunner.run` goes on waiting for the answer and ends as `.noAnswer` without one. Only `result.ok == false`, or an error that proves that nothing was sent, is `.refused`.

**Test.** scratchpad/wave2-time/ReviewTimeTests.swift: shortcutOpenedSlowly (both cases) and shortcutTwice; ReviewTimeMore.swift: secondRun. All fail today.

**Trace.** Path: XCUITestPhoneRunner.swift:861-866 (blocking open) -> RunnerServer.swift:302-312 ("timed out" after 16 s) -> JarvisRunnerClient.swift:176-184 throws `runnerFailed`, or `timedOut` after 18 s -> ShortcutTools.swift:214-216 `.refused` -> 191-202 `returns.forget(token)`, `.notOpened` -> 252-253 "did not run". The driver itself says of a command or tool without an answer that it may have happened (SessionDriver.swift:413-418, 434-438), but this error never reaches it. It is the class of TAP-11 and RUN-2 in a place their fix does not reach.
Run (swift1.log): the result text above, opened 1 time, with and without the Shortcut's own answer; in a whole run opened 2 times. Run (swift2.log) with "Log water", "Clock in" and "Send standup", "ask every time" off: each opened 2 times, 2 questions each. The second question comes from the rule about passing on what was read (session.rs:4408, a Shortcut is not self-contained) and does not mention a first run.
Not known: how long `system.open` takes on a phone; the 26 s and 60 s are from docs/research/iphone/xcuitest-speed.md for a tap and an activation. The app side of these tools is newer than this copy; the lines here are the same in the newest commit (81ede76).

**Second reader: confirmed, medium.** Traced: every error thrown by the runner becomes `.refused` (ShortcutTools.swift:214-216), the token is forgotten (201), and the text is "did not run" (252-253).
Run again: the same wrong text in both cases, also when the Shortcut's own answer had already arrived. In a whole run it was opened 2 times.
I also ran the first reviewer's unfinished test (ReviewTimeHome.swift, log wave2-time-verify/home1.log) on the real Home Screen tree and on an app's page, with "ask every time" off. In all six cases it was opened 2 times. The second question always comes, but it only says "Jarvis has read the tool shortcut_run:Order lunch in this task; what it read there could be passed on here", never that the Shortcut may have run already. So nothing runs twice without a yes, which is why this is not high; but the owner decides on a false statement.
Open: how long `system.open` blocks on a phone. Any timeout, or a connection lost after sending, gives the wrong words whatever that time is.
The lines are the same in the newest state.

**Second reader on the fix.** In `RunnerLinkOpener.open` return `.refused` only when it is certain that nothing was opened: `result.ok == false` without `unanswered`, `CommandNotSent`, or `CommandOutdated`. Everything else becomes a third answer, "perhaps opened". `ShortcutRunner.run` then keeps the token and goes on waiting.
Use one limit that starts before the opening, 25 s in all. Today 16 to 18 s of opening plus 25 s of waiting is longer than the driver's 30 s for a tool, so the driver would give up first.
Without an answer end as `.noAnswer`, which in the newest state is `ToolError.unanswered`, so the core warns before a second run.

## TIME-3. When iOS delays Jarvis's one-second timer by more than ten seconds while the model computes, every finished step is thrown away and computed again, for hours and without an end

`Shell/Sources/JarvisKit/Driver/SessionDriver.swift:580`, medium

**Scenario.** A task runs behind another app, a reply of the model takes 19 s. The beat that shows that Jarvis runs is a `Task.sleep` of 1 s. In a throttled background app such sleeps can come far too late (one report: 10 s asked, about 42 s measured on a phone). So no beat comes during the 19 s, although Jarvis was never suspended and the model computed the whole time. The reply is there, and it is the same again at the next step.

**What happens.** More than 10 s without a beat counts as a suspension: the reply is dropped, its time is taken out of the task's time, and the core looks again and asks the model again. No step is counted and no time runs, so neither the 40 steps nor the 10 minutes end it, only the cap of 2,000 effects. Result of the run: 999 replies computed (316 minutes), 0 steps, 0 commands, and in the end "Cancelled by the owner." The same beat in KeepAlive posts "Jarvis was interrupted. Open it to go on." while Jarvis works.

**What should happen.** A late timer alone is no suspension, and a run without any progress ends soon with a true reason.

**Proposed fix.** Take the beat from `DispatchSource.makeTimerSource` in both places (SessionDriver.swift:577-586, KeepAlive.swift:268-279), as rule 11 of docs/research/iphone/cpu-limit.md asks. In `afterSuspension` count alarms in a row without a finished step and end the run as interrupted after a few.

**Test.** scratchpad/wave2-time/ReviewTimeTests.swift: lateTimers (a clock on which no beat comes for 19 s in every model step; expects the task to succeed, fails today).

**Trace.** Path: watchForSuspension 573-587 (beat by Task.sleep) -> giveUpInFlightIO 591-594 or the check after an effect 278-281 -> afterSuspension 604-625: the answer is replaced by `.deviceUnlocked` and `excludedMs` grows -> core `interrupt` (session.rs:1050-1052) records no step. SuspensionWatch.swift:36-41 says "How late a beat comes on a busy iPhone has not been measured. A false alarm costs one more look at the screen"; for a model step it costs the whole step. KeepAlive.swift:185-199 and 299-306 post the notification.
Run (swift1.log): "cancelled 'Cancelled by the owner.', end effectLimitReached(2000), steps 0, model calls 999 (316 minutes of computing), commands 0".
How likely it is: open. The lateness rests on one report about another app (cpu-limit.md:81), and playing audio should protect Jarvis from most throttling. What is certain is the missing bound, and that the project's own rule 11 ("Use GCD or other monotonic timers for rests, deadlines and progress reports, not Task.sleep") is not followed here.

**Second reader: plausible, medium.** The consequence is certain. Run again: 999 replies computed (316 minutes), 0 steps, 0 commands, end `effectLimitReached(2000)`, "Cancelled by the owner." There is no guard: `afterSuspension` (SessionDriver.swift:604-625) replaces a finished reply with `.deviceUnlocked`, `excludedMs` hides the time, and the core counts no step.
The trigger cannot be checked here: a beat that comes more than ten seconds late while Jarvis runs.
For it: the report comes from an app that stays awake with silent audio, as Jarvis does (a `Task.sleep` of 10 s fired after about 42 s in the background). Apple's kernel source also allows timers of its two lowest classes on iOS a delay of 10 s (xnu osfmk/arm/arm_timer.c:297-299), so a beat of 1 s could come after 11 s.
Against it: if the delay is a factor of about four, a beat of 1 s comes after 4 s and nothing happens. Whether iOS puts an app that plays audio into such a class is unknown.
Certain in any case: there is no limit for repeated alarms, and rule 11 of cpu-limit.md is not followed.
Newest state: the same loop; only the final sentence is now true ("Jarvis stopped: the task came to no end").

**Second reader on the fix.** 1. Let the work itself beat: call `watch.check()` also from the model's own loop, where the Stop flag is polled. A late timer alone is then no gap while the model computes.
2. Take the timers from `DispatchSource.makeTimerSource(flags: .strict, ...)` on a background queue in SessionDriver.swift:577-586 and KeepAlive.swift:268-279. `.strict` matters: a normal dispatch timer is subject to the same kernel delay, only strict ones are exempt (timer_call.c, TIMER_CALL_USER_CRITICAL).
3. After about three suspensions in a row without a finished step, end the run as interrupted, with that reason.
Do not simply keep the late reply: its age is taken out of the core's clock (`excludedMs`), so an old plan would look fresh. It would have to go through the fresh look.

## TIME-4. The reply that only says that the task is finished is thrown away when it comes after the ten minutes, so a task that is done is reported as "ran out of time"

`core/jarvis-agent/src/session.rs:1042`, low

**Scenario.** Default limits (10 minutes, 40 steps). A form of 14 pages, one tap a page, 39 s a step (a 4B model behind another app at the slow end of the known range), 41 s a page in all. The last tap is carried out at 575.2 s and the check shows the finished form. At 616.4 s the model's reply arrives: done, "The form is filled in to its last page."

**What happens.** Failed, "Time budget used up.", shown to the owner as "Jarvis ran out of time for this task." The model's own words are lost, and nothing is learned from the task. He does it again.

**What should happen.** Success with the model's words: nothing more would have been done.

**Proposed fix.** Do not check the time while the core waits for the model (State::AwaitingModel) at 1042, but in `propose` after the `Done` and `Fail` arms (3309-3354). Then the limit stops new work and not the closing words.

**Test.** scratchpad/wave2-time/review_time_minutes.rs: g_the_finished_task_is_reported_as_out_of_time (fails today).

**Trace.** Path: step -> 1040-1044 checks the time before any event is handled, also before a model reply -> finish Failed. The text comes from OutcomeText.swift:40.
Run (minutes1.log): 13 pages end at 575.2 s with Success, 14 pages at 616.4 s with "Time budget used up." after the model had said done. Longest task that succeeds within ten minutes: 39 taps at 5 s or 11 s a step, 27 at 19 s, 19 at 27 s, 13 at 40 s.
Different from RUN-22, which is about the time the owner needs to answer.

**Second reader: confirmed, low.** Traced: `step_out` checks the time before any event is handled, a model reply included (session.rs:1040-1045).
Run again: 13 pages end at 575.2 s with Success. 14 pages end at 616.4 s with "Time budget used up.", after the model had said done.
My own test has more at stake: an approved purchase is sent at 581.2 s, the look at 582.8 s shows "Thank you for your order", the model says done at 601.8 s. The task ends Failed, "Time budget used up.", so the owner has a reason to buy again.
The newest state no longer counts the owner's thinking (RUN-22), which makes this rarer. The check itself is unchanged there (session.rs:1092-1094), so the finding stays open.

**Second reader on the fix.** As proposed, but stricter: when the time is up and the core waits for the model, let this one reply through and parse it. Only a complete `done` or `fail` may pass, and it goes through the same doubts as always (declined, failed, unknown).
Everything else ends the task as today: any other action, and a reply that cannot be parsed. A parse retry must not start another model call after the limit.

## TIME-5. A workflow's hour counts the time the phone is locked or Jarvis is suspended, so a workflow whose tasks all succeeded ends as "ran out of time" and its last steps never run

`core/jarvis-skills/src/run.rs:344`, low

**Scenario.** A workflow with two tasks and a third step, default settings (30 minutes of waiting for an unlock). The phone is locked for 29 minutes before each task can go on; the owner unlocks it each time. The first task succeeds at 31 min, the second at 62 min. With "Wait for you to unlock" set above 60 minutes (the app allows up to 240) a single wait is enough, also in a workflow with only one task.

**What happens.** The workflow ends Failed, "The workflow ran out of time.", although both tasks succeeded. The third step never runs, and the second task's result is dropped.

**What should happen.** Waiting for an unlock and suspended time do not count, as for a task's own ten minutes, and the workflow goes on.

**Proposed fix.** Subtract locked and suspended time from the run's clock, as `Budget::skip` does for a task (session.rs:1028-1036). At least: when a session that succeeded comes back after the hour, record it, and say "ran out of time" only when there are further steps.

**Test.** scratchpad/wave2-time/review_time_flow.rs: c_two_unlock_waits_and_both_tasks_succeed (fails today).

**Trace.** Path: WorkflowRunner.swift:193 gives the plain clock, which goes on while the phone is locked or Jarvis is suspended; WorkflowRunner.swift:138 always takes the default limits; run.rs:77-86 (3,600,000 ms) -> dispatch 344-346 checks before the event is looked at -> 403-405. The module comment (45-48) says that a session answered after the hour ends the run as Failed, but not that locks are counted. The unlock setting: ControlView.swift:249-250, JarvisSettings.swift:473.
Run (flow1.log): Finished { status: Failed, steps_run: 2, summary: "The workflow ran out of time." }.
APP-5 hid the case with one long wait; its fix (9ea1602, newer than this copy) makes it possible. WF-6 (a question to the owner) and WF-9 (planned waits) are other cases.

**Second reader: confirmed, low.** Traced: WorkflowRunner hands `clock.nowMs()` to the run unchanged. run.rs:344 checks `over_time` before it looks at the event, so the result of a session that succeeded is dropped.
Run again: `Finished { status: Failed, steps_run: 2, summary: "The workflow ran out of time." }` after two tasks that both succeeded.
The documentation (run.rs:45-48) says that a late session ends the run, but not that locked and suspended time counts, while a task's own ten minutes leave both out. Unchanged in the newest state.

**Second reader on the fix.** In WorkflowRunner keep `notCounted`: after each session add its wall time minus `outcome.durationMs`, which already leaves out locked and suspended time. Give the run `clock.nowMs() - notCounted`, and add the offset back wherever the run names a time: `wait(untilMs:)` and, in the newest state, the question's `untilMs`.
In run.rs handle a `SessionFinished` first: record it, and say "ran out of time" only when another step would have to start.

## TIME-6. After a suspension the owner's time to answer grows by the whole length of the suspension instead of the rest of his ten minutes, so a question can hold Jarvis for hours

`Shell/Sources/JarvisKit/Driver/IORace.swift:77`, low

**Scenario.** A question is open with a limit of 600 s. At 100 s iOS suspends Jarvis, at 1,300 s it goes on (suspended for 1,200 s). The sleep of 600 s has long ended, so the code computes how long it still waits: the growth of the suspended time, 1,200 s. 500 s would be right (600 minus the 100 s that had run). After 8 hours of suspension the question stays open for 8 more hours.

**What happens.** Nobody answers, and the question and the task stay open for as long as the suspension was. Until then every other task, schedule and workflow is refused, and the silent audio keeps Jarvis awake.

**What should happen.** The rest of the ten minutes in which Jarvis runs, then the task ends as not answered. ARCHITECTURE.md:765: "The time asleep counts neither against the task's time nor against the owner's time to answer." The comment at 38-40 says the same.

**Proposed fix.** Lines 67-80: compute the rest from the start: left = timeout - ((now - start) - growth of suspendedMs), and go on while it is above zero.

**Test.** scratchpad/wave2-time/ReviewTimeTests.swift: ownersTime (really stops the process with SIGSTOP; expects under 7 s awake for a limit of 5 s, fails today).

**Trace.** Path: SessionDriver.swift:820 hands in `suspendedMs` for questions -> IORace.swift:69-78: `left` becomes the growth of `suspendedMs` during the last sleep, whatever part of the time was already used -> SessionDriver.swift:613-618 has no upper limit for a suspension during a question.
Run (swift1.log): limit 5 s, stopped for 12 s: "real time 25.02 s, of it asleep 12.013 s, awake 13.008 s" instead of 5 s. The existing tests DriverSuspensionTests questionStays and questionTimesOut do not check how long the rest is.

**Second reader: confirmed, low.** Traced: in IORace.swift:69-78 `left` becomes the growth of `suspendedMs` during the last sleep, whatever part of the time had already been used. SessionDriver.swift:613-618 sets no upper limit for a suspension during a question.
Run again with a real SIGSTOP of the process: limit 5 s, stopped for 12 s, real time 25.03 s, of it 12.02 s asleep. The question therefore stayed open for 13.0 s awake instead of 5 s.
The existing tests (questionStays, questionTimesOut) do not check how long the rest is. The file is unchanged in the newest state.

**Second reader on the fix.** The proposed formula is right. Read the clock and `suspendedMs` once at the start, then in the loop: left = timeout - ((now - start) - (suspendedMs now - suspendedMs at start)). Sleep for `left` and repeat while it is above zero.
Add a test that measures the awake time.

## TIME-7. A notification that stays on the screen (banner style "Persistent") makes Jarvis refuse every touch for minutes and then give up, and neither the model nor the owner is told why

`core/jarvis-agent/src/session.rs:2466`, low

**Scenario.** An app on the phone has the banner style "Persistent" (Settings, Notifications). Its banner comes while Jarvis works in another app, and the owner is not looking. The model taps "Kitchen". The runner waits 10 s for the banner to go; it stays. The runner answers stale with the reason "a notification banner was up ... it was still up". The next touch goes the same way, and the next.

**What happens.** The core drops the runner's reason and tells the model "another app came to the front before the action", which is not true. The model chooses the same or another touch; all are refused, a swipe on the banner included. The task ends after 2.7 minutes with "Stuck: the same action kept being chosen on an unchanged screen." (same tap, 11 s a step), or after 5.4 minutes with "Gave up after 4 failed actions in a row." (touches in turn, 19 s a step). The owner, who only had to swipe the banner away, never learns that.

**What should happen.** The first time the banner is still there after the wait, the model and the owner hear that a notification is in the way: "Swipe it away, then I go on."

**Proposed fix.** Give this answer a failure kind or a fixed phrase of its own (BannerGate.refusal, TopLayer.swift:279-286, when `bannerLeft` is false), use it in `runner_stale` (2458-2474) instead of "another app came to the front", and tell the owner once.

**Test.** scratchpad/wave2-time/review_time_banner.rs: a_banner_that_stays_and_the_same_tap and a_banner_that_stays_and_different_touches (both fail today).

**Trace.** Path: XCUITestPhoneRunner.swift:196-210 (waits up to `bannerWait`, then answers stale either way) -> TopLayer.swift:250 (10 s) and 279-286 (reason and `.stale`) -> session.rs:1300-1301 -> runner_stale 2458-2474: twice set aside with prompt.rs:267-268, the third time a failed step with "another app came to the front" -> record_failure 5379 sets `replans` back to 0, so every counted failure costs three refused touches.
Run (banner1.log): 6 touches refused, 2.7 minutes, "Stuck: ..."; 10 touches refused, 5.4 minutes, "Gave up after 4 failed actions in a row."; the word banner or notification reached the model in neither run. The code and the documents only know banners that live about 5 s (TopLayer.swift:290-291, ARCHITECTURE.md:642).

**Second reader: confirmed, low.** Traced: the runner waits up to 10 s and answers `.stale` whether the banner went or not (XCUITestPhoneRunner.swift:196-210, TopLayer.swift:250, 279-286). The core drops the runner's reason. `runner_stale` (session.rs:2458-2474) sets the step aside twice and then writes "another app came to the front".
The owner learns nothing either: the run's notes are shown in no view, and the list of steps shows no reason.
Run again: 6 touches refused, 2.7 minutes, "Stuck"; 10 touches refused, 5.4 minutes, "Gave up after 4 failed actions in a row."; the word banner or notification never reached the model.
Unchanged in the newest state. It stays low because the persistent style is a choice of the owner and he can swipe the banner away once he looks at the phone.

**Second reader on the fix.** Give "the banner is still up after the wait" its own failure kind in the runner's result, not `.stale`.
In the core use its own sentence instead of "another app came to the front", count it at once as a failed step, and give the owner one message the first time: "A notification is in the way. Swipe it away, then I go on."
Do not wait another 10 s for the same banner at the next touch.

## TIME-8. The loaded model is not given back after a task that ends behind another app, because iOS suspends Jarvis long before the five minutes are over

`Shell/Sources/JarvisKit/Model/OnDevice/LocalModelRuntime.swift:21`, low

**Scenario.** The owner starts a task with the on-phone model and goes on in another app, or the task itself opens one. The task ends while Jarvis is in the background. 3 s later KeepAlive stops the silent audio, and iOS suspends Jarvis within seconds. The timer that gives the model back after 300 s stands still, because no code of Jarvis runs. The owner puts the phone away or uses a large app.

**What happens.** Jarvis stays suspended with the model's memory (195 to 691 MB for KV cache and buffers according to docs/research/iphone/memory.md, more if weights are copied), for hours. It gets no memory warning while suspended. iOS ends such an app first, so the next request starts Jarvis cold.

**What should happen.** What the comment promises ("short enough that a phone put away has its memory back") and what rule 11 in memory.md asks: at the end free the KV cache and the model first, then stop the audio, and do not sit idle in the background with a loaded model.

**Proposed fix.** When the last run ends while Jarvis is not in front, release the model (`releaseIfIdle`) and wait for it before KeepAlive gives the audio session back. Keep the five minutes for Jarvis in front.

**Test.** A run with a FakeEngine ends while the scene is in the background: the model must be released (`loadedID == nil`) before KeepAlive reports `.off`. Not written; found by reading.

**Trace.** Path: LocalModelRuntime.swift:132-161 (giveBack -> becameIdle -> Task.sleep of 300 s). The other ways to release are a memory warning (166; AppModel+OnDeviceModel.swift:65-67, which a suspended app does not get), another chosen model (170-177) and deleting the file (181-184); a search of Shell/Sources and Shell/App shows no other caller. KeepAlive.swift:69-72 and 253-255 (3 s after the last reason the session is released). memory.md:80 (inference from sources): "When the audio stops, the app is suspended at once ... A suspended app with a large footprint is then one of the first to be killed". ARCHITECTURE.md:736 describes the five minutes without this case, and Known gaps does not name it.
By reading only; not run and not seen on a phone.

**Second reader: confirmed, low.** By reading: in the frozen copy only the 300 s timer, a memory warning, another choice of model or deleting the file release the model. None of these runs once KeepAlive has given the audio back (3 s after the last reason) and iOS has suspended Jarvis.
Already fixed in the newest state by c984165. `LocalModelRuntime.restsBehindAnotherApp()` releases an idle model, and `AppModel.restIfBehindAnotherApp()` calls it when a run or a workflow ends or is refused and when Jarvis goes to the background.
I checked the order there: the task's hold on the model is given back before the event `.sessionFinished`, and the release happens before the 3 s of KeepAlive are over. Tests: LocalModelRuntimeTests.swift:255 and 261.

**Second reader on the fix.** Nothing more to do; close it with c984165.

# Found by the second reader

## TIME-9. A button that reacts late and stays the same is pressed a second time, although Jarvis's own look right before the second press already shows that the first one worked

medium

core/jarvis-agent/src/session.rs:2366 (`on_fresh_look`) and 2387 (`plan_holds`), together with 5180-5200 (`verify`). Run in the frozen copy; the code is the same in the newest state (0bf77d1).

Scenario (wave2-time-verify/review_timeverify_slow_pages.rs, test C2; look 0.6 s, command 1 s, reply 11 s): the task is to put one item into the cart, and the number at the cart changes 5 s after the tap.
1. 12.2 s: tap on "Add to cart".
2. 13.8 s and 15.2 s: both looks still show the old number, so the model is told "failed: nothing changed on screen".
3. 26.2 s: the model chooses the same tap.
4. 26.8 s: the fresh look shows "Cart, 1 items".

What happens: `plan_holds` compares only the app, the control and what lies under the point, so the tap is sent again. The cart holds 2 instead of 1 without any question, and the task ends Failed. The same with "Next" on every page (test C1): 4 taps, pages shown to the model 1, 1, 2, 3, so each further tap acts on a new page the model had not seen when it chose. A plus button or "next track" should behave in the same way. Steps with an approval are safe, because the whole screen is compared after the yes.

Fix: when the chosen step is the one just recorded as "nothing changed", compare the fresh look with the screen before that first press. If `diff(before, fresh).changed`, do not send. Tell the model "the screen changed since your last tap; it may have worked" and let it decide again. With the fix of the first finding (screen kept as `unknown`) this is one more comparison.

## TIME-10. A task in an app whose pages each need more than three seconds ends after the fourth step with "Gave up after 4 failed actions in a row.", although every step worked

medium

core/jarvis-agent/src/session.rs:5378-5390 (`record_failure` counts); only `record_success` resets the count, and `screen_changed` (2432) gives nothing back.

Run in the frozen copy (wave2-time-verify/review_timeverify_slow_pages.rs, test B): six pages, each with its own button, each page appears 5 s after its tap (a slow network, no spinner). The model always does the right thing for the screen it sees. With 5, 11 and 19 s per reply the task always ends right after the fourth tap with "Gave up after 4 failed actions in a row.", while the app shows that all four taps worked. Control with 2 s per page: Success.

Newest state, by reading: this has become easier to hit. Since da2b4cd a wait counts as nothing (evidence.rs `worked(Weight::Nothing)`, session.rs:5604-5617), and `Evidence::seen` clears only an unknown result, never a "nothing changed". So "tap, wait, the new page is there, done" now ends Failed "Not confirmed: the last step failed", which was Success in the frozen copy (r3 of the first reviewer). Four such taps with waits between them also end the task. The new tests for this (run_outcome.rs, a_wait_does_not_take_back_a_decline_or_a_failure and failures_with_waits_between_them_are_failures_in_a_row) only use a phone whose screen never changes, so they do not show it.

Fix: when a later look shows a screen that differs from the one before the step that was called "nothing changed", take that failure back, both the mark and the count. Keep both tests, and add the same runs with a page that appears during the wait.

## TIME-11. An "Ask you" question of a workflow counts the time Jarvis was suspended, so after a long call it is gone before the owner can answer

low

Only in the newest state (since dea7dee), by reading: Shell/Sources/JarvisKit/Workflows/WorkflowRunner.swift:279-285. `answer(to:untilMs:)` calls `IORace<Bool>().run(kind: .answer, timeout: limit)` without `suspendedMs`; a question inside a task does pass it (SessionDriver.swift:820 in the frozen copy).

Scenario: a workflow asks "Go on?" and the limit is ten minutes. After two minutes the owner takes a call of 20 minutes, the silent audio is interrupted and iOS suspends Jarvis. The owner then opens Jarvis from "Jarvis was interrupted. Open it to go on."

What happens: the sleep went on counting while Jarvis was suspended, so the question disappears at once and the workflow ends with "Stopped at step N: the question was not answered." ARCHITECTURE.md ("A run after a suspension") promises that the time asleep does not count against the owner's time to answer.

Fix: pass the `suspendedMs` of a `SuspensionWatch` that beats while the question is open, with the corrected formula of the IORace finding, and leave the suspended time out of `untilMs` as well.

## TIME-12. A runner that is busy for more than six seconds counts as missing, so a scheduled workflow is lost for that day and a start right after Stop is refused with "The runner does not answer."

low

Only in the newest state (the look before a start, bf5fc25), by reading. Shell/Sources/JarvisKit/Readiness/RunnerCheck.swift:13 (limit: 5 s for connecting + 1 s), WorkflowScheduler.swift:351-364 and 308-316.

Why a healthy runner can be silent that long: the look asks `frontBundleId()`, which outside a task first reads SpringBoard's whole tree on the runner's main actor (`proveSight`). After Stop the server frees the connection at once, but the command that was given up keeps the main actor until XCTest returns; idle waits of up to 26 s are known. This is what is left of TAP-2 after its fix.

Scenario 1: the owner presses Stop, corrects his words and starts again a few seconds later. After six seconds he reads "The runner does not answer." with the button "Wake the runner", although nothing is wrong.

Scenario 2: a workflow is due at that moment. `tick` marks the minute as fired before `runner.start`, and the refusal keeps it used ("the owner was told, and once is enough"). There is no notification and no entry in Activity, only the card on Ask, which nobody sees while Jarvis is in the background. The 15 minutes in which other temporary reasons are tried again do not help.

Fix: for the reason `.silent` alone, give the minute back in `cameToNothing` so that the next check tries again inside the 15 minutes, and tell the owner only when the window has passed. At a start by hand, wait for the end of a command that was just given up before calling the runner silent.

# Suspicions that turned out to be handled

- A command or tool in flight when Jarvis is suspended: the model is told that it may or may not have happened; a command decided before is not sent (CommandPermit).
- The runner's three limits agree: server 16 s < client 18 s < driver 20 s; a wait of up to 10 s is added on every side.
- The banner's 10 s and the 15 s for an app launch both fit into the server's 16 s.
- Client retires its connection at 100 s, the server cuts at 120 s; the lock poll every 2 s keeps it alive during a long unlock wait.
- A lock poll in flight when the model's reply comes is cancelled and frees the connection.
- A look that failed slowly (5 s or more) is not repeated three times; the core gives up after 4 failed looks.
- A slow look (5 to 10 s) does not make every plan old: the age counts from the look's arrival, with at most 3 fresh looks in a stretch.
- The phone locked for an hour: the 30 minutes end the run as interrupted; the task's ten minutes leave out locked and suspended time.
- A suspension longer than the unlock wait ends the run as interrupted and says so.
- A call of 20 minutes: the audio session is claimed again every 2 s, the owner is notified after 60 s, a fresh look follows, and the run goes on.
- The owner's answer after 5 minutes is held against a fresh look before anything is sent (that the time counts against the ten minutes is RUN-22).
- RunnerBackgrounding's 90 s cover the passcode question and XCTest's 30 s; RunnerHost's 8 s do not restart Jarvis during a slow activation.
- The lock verdict's 12 s use the wall clock, which matters only when the clock jumps.
- App Intents end after 25 s without cancelling the run; Stop waits at most 5 s.
- Shortcut: opening (up to 18 s) plus the answer (25 s) can pass the tool's 30 s, but then the driver says that it may have happened.
- A second call of the same Shortcut in one task is always asked about, also with "ask every time" off and a harmless name.
- A timer's end is computed when the tool runs; an alarm time in the past is refused.
- Native tools never wait for an iOS permission question inside a call.
- The 3 s connection probe refuses no task.
- Checking and loading the model happen before the run and Stop ends them; a loaded model is not released while a task waits for the owner.
- An abandoned reply of the on-phone model is told to stop within 20 ms.
- HTTP 120 s times 4 rounds is bounded by the driver's 180 s.
- Downloads: an expired address (3,599 s) is fetched again; waiting for Wi-Fi is no failure.
- Remote hub: its clock only moves forward; ping 30 s against idle 120 s, handshake 10 s against 15 s.
- A question left open at the hub for 600 s ends together with the phone's own 600 s.
- Text that ticks on a screen with a question (countdown, arrival time) ends after 3 approvals with words for the owner; documented.
- XCTest's own time allowance is set to 7 days, so a long run is not cut.
- Readiness checks have 3 s each, and a hanging one does not block the others.
- The schedule's catch-up window and a clock that jumps are handled (WF-14, WF-15 known).
- Typing against the 16 s limit is known as TAP-3, TAP-8 and TAP-12.
- A scheduled workflow whose 15 minutes pass while another task holds the slot is APP-4 and WF-6.
- A runner that is dead during an unlock wait is not noticed until the unlock; open in PHONE-TEST Q11 and QA R2, and Stop works.
- Auto-Lock after 30 s against model steps of 40 s is open in PHONE-TEST Q17.
