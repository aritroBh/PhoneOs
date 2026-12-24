# Driver and app state: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| APP-1 | high | After a damaged rules file, the next launch forgets that the owner must review the rules: tasks run under the defaults without a word | fixed in `e16d4c1` (the review the rules wait for is kept in the file) |
| APP-2 | high | Every finished task and every launch blocks the main actor for a time that grows with the cube of what Jarvis has learned: seconds at about 50 learned tasks, minutes at the caps | fixed in `c6d4917` |
| APP-3 | medium | A workflow that starts while a finished task's result is up leaves a run view with a dead Stop button and no way out | fixed in dea7dee, as WF-1 |
| APP-4 | medium | A workflow's "Ask you" question has no deadline: unanswered, it holds the only slot for ever and every other task is refused | fixed in dea7dee, as WF-6 |
| APP-5 | medium | "Wait for an unlock up to" does not work above about 65 minutes: the driver's effect cap ends the wait and reports "Cancelled by the owner." | fixed in `9ea1602` |
| APP-6 | medium | "Try one" on Ask offers a finished workflow by its name; tapping it gives the name to the model as a task instead of running the workflow | fixed in `829eefd` |
| APP-7 | low | A question nobody answers ends the task as "Cancelled by the owner." | fixed in `c2e3c3a` |
| APP-8 | low | The result card says "Saved as a learned flow. Next run skips the model" after runs that saved nothing | fixed in `c3a41f8` |
| APP-9 | low | A typed request disappears when its start is refused | fixed in `c3a41f8` |

## APP-1. After a damaged rules file, the next launch forgets that the owner must review the rules: tasks run under the defaults without a word

`Shell/Sources/JarvisKit/App/JarvisSettings.swift:622`, high

**Scenario.** 1. The owner's settings.json has the bank app on Denied, "Never do: Paying" and Step by step. It also holds a safety value this build cannot decode (for example an older build reads a newer file's policy_mode, or max_steps is a string). 2. 07:00: a Shortcuts automation starts Jarvis in the background. SettingsGate.init reads the file, renames it to settings.json.corrupt-<ms>, sets problem = .damaged, and the workflow is refused. The refusal only goes to Shortcuts. 3. iOS ends the app; nobody has touched "I have reviewed my rules". 4. 08:00: the next automation (or the owner opening the app) starts a new process. settings.json is now missing. The same happens if the owner first changes one switch after step 2: that saves defaults plus the one change, and the next launch reads it as .loaded.

**What happens.** The second launch reads .missing, uses JarvisSettings() and sets problem = nil. No card, no refusal: tasks, schedules, Siri and Shortcuts run under the defaults. The Denied bank app, the "Never do" categories and Step by step are gone, and the owner is never told. An app approved once earlier is not even asked about, because approved apps live in memory.json.

**What should happen.** docs/PLAN.md:204: "tasks wait until you confirm you have reviewed your rules". JarvisSettings.swift:371-373: "no task runs under weaker rules than the owner chose". The review must stay pending across launches until it is acknowledged.

**Proposed fix.** Persist the pending review in SettingsGate. apply(.damaged) writes a small marker next to the file (settings.json.review, holding the reason and the set-aside name). While the marker exists, apply(.missing) and apply(.loaded) keep problem = .damaged. acknowledgeReview() deletes it.

**Test.** StoredFileTests: write "not json" to settings.json, build SettingsGate(store:), then build a second SettingsGate(store:) on the same store without acknowledging. Expect second.refusal != nil (it is nil today). Same again after first.save(...) of a changed value.

**Trace.** Paths below . Shell/Sources/JarvisKit/Store/StoredFile.swift:68-73 renames the damaged file; :81 reports .missing on the next read. JarvisSettings.swift:577-582 init applies one read; :628-630 .damaged sets problem in memory only; :622-624 .missing and :619-621 .loaded set problem = nil; :599-602 acknowledgeReview only clears the in-memory value; :606-609 save works while the review is pending. Shell/App/Jarvis/AppModel.swift:320 and 337 build the gate once per process. Shell/Sources/JarvisKit/App/TaskCenter.swift:180 and 248 are the only guards and read that value. No UserDefaults and no lookup of corrupt- files anywhere (rg). The existing tests (Shell/Tests/JarvisKitTests/StoredFileTests.swift:151-172, 193-224) use one gate only. Traced, not run: there is no Swift toolchain here.

## APP-2. Every finished task and every launch blocks the main actor for a time that grows with the cube of what Jarvis has learned: seconds at about 50 learned tasks, minutes at the caps

`Shell/App/Jarvis/AppModel.swift:827`, high

**Scenario.** 1. After some weeks the owner has 50 learned flows and 50 different successful tasks in the history (caps: 200 flows, 200 records). 2. Any task ends, a workflow ends, the app starts, or Activity is opened: refresh() runs. 3. refreshPromotable runs on the main actor: for each successful record it calls SkillLibrary.learnedFlowID, which builds a scratch store and promotes every flow; each promotion hands over the whole memory JSON and parses it again. A record whose task has no learned flow is computed again for every repetition, because result[record.task] stays nil.

**What happens.** Measured in release Rust (core only, without the Swift string copies), on a loaded 4-core machine: 20 tasks x 20 flows 0.69 s, 30x30 1.15 s, 50x50 6.0 s, 100x100 36 s, 200 flows 0.8-1.2 s per record, so 160-250 s for 200 records. For that time the app does not react: Stop, an approval sheet, the next step of a workflow, the first use after launch. No screen deletes learned flows or history, so the owner cannot get out of it.

**What should happen.** The main actor stays free. The memory is parsed once per refresh, not (records x flows) times.

**Proposed fix.** Replace the per-record call by one SkillLibrary.learnedFlowIDs(forTasks:memoryJSON:flowIDs:) that builds the scratch store once (best with an FFI call that promotes all flows from one parsed memory) and matches each distinct task text once. Call it from refresh() in a detached task and assign the result on the main actor.

**Test.** JarvisKit test: memory with 100 flows and 100 successful records; expect at most one promotion per flow (count through a seam), or that the whole computation stays below 1 s. Today it needs 10,000 promotions, each with a full parse.

**Trace.** Paths below . Shell/App/Jarvis/AppModel.swift:733 and 741 start refresh() after each session and workflow; :1331 calls refreshPromotable on the main actor; :822-832 is the loop. Shell/App/Jarvis/JarvisApp.swift:102-103 calls it at launch, Shell/App/Jarvis/Views/ActivityView.swift:125-126 on opening Activity. Shell/Sources/JarvisKit/Skills/SkillLibrary.swift:413-423 does one promoteFlow per flow. core/jarvis-ffi/src/skills.rs:224-243 runs MemoryStore::from_json on every call. Caps: Shell/Sources/JarvisKit/App/TaskHistory.swift:137 (200), core/jarvis-memory/src/store.rs:16 (200). Measurement: (scratch copy), run twice with cargo test --release. Run 1: 30x30 1.15 s, 60x60 6.33 s, 200 flows 0.81 s per task. Run 2: 20x20 0.69 s, 50x50 6.04 s, 100x100 36.39 s, 200 flows 1.23 s per task.

## APP-3. A workflow that starts while a finished task's result is up leaves a run view with a dead Stop button and no way out

`Shell/App/Jarvis/AppModel.swift:738`, medium

**Scenario.** 1. "Turn off Wi-Fi" ends; the owner leaves the result on screen (showingRun == true). 2. 07:30: the scheduled workflow "Medicine" with one Notify step ("Take the pill") comes due. Either the 20 s loop starts it, or the 15-minute catch-up when Jarvis comes back to the front. Any other workflow run without a session does the same: "Ask you" answered No, or a run that fails at Start, also when started by Shortcuts or a paired device. 3. .workflowStarted sets live = LiveRun() and showingWorkflowRun = true, but leaves showingRun true. 4. The workflow ends.

**What happens.** The run view stays on top with an empty title, "Standing by" and only Stop. Stop calls cancelSession() with no session and does nothing. "New task", the only control that sets showingRun = false, never appears because live.result == nil. A full-screen cover cannot be swiped away, so the tabs stay unreachable until the app is killed (or some other task happens to start). The workflow's own view and its text "Take the pill" are never seen: no notification is posted while Jarvis is in front.

**What should happen.** The workflow's own view appears with its steps, the Notify text, the outcome and Done.

**Proposed fix.** In taskEvent, case .workflowStarted: set showingRun = false before showingWorkflowRun = true. Nothing else runs at that moment: beginWorkflow refuses while a session is open.

**Test.** UI test in playground mode: finish the demo task, leave its result up, start a workflow with one Notify step (seeded schedule or the in-process paired device), expect "workflow.run.note.0" and "workflow.run.done". Today only "run.stop" exists.

**Trace.** Paths below . Shell/App/Jarvis/AppModel.swift:714 sets showingRun = true; :734-738 workflowStarted; :642-648 dismissRun is the only place that sets it to false; :633-639 stop(). Shell/App/Jarvis/Views/RunView.swift:89-100 shows only Stop when live.result == nil; :113 is "New task". Shell/App/Jarvis/JarvisApp.swift:66 run cover; :72-75 the workflow cover needs !showingRun. Shell/Sources/JarvisKit/App/LiveRun.swift:96-101: .standingBy is not running. Shell/App/Jarvis/Platform/WorkflowNotifications.swift:42 posts nothing while active. Starts: Shell/Sources/JarvisKit/Workflows/WorkflowScheduler.swift:206-220, AppModel.swift:921-934 and 1239. No UI test starts a workflow with the run view up (rg). Traced, not run.

## APP-4. A workflow's "Ask you" question has no deadline: unanswered, it holds the only slot for ever and every other task is refused

`Shell/Sources/JarvisKit/Workflows/WorkflowRunner.swift:207`, medium

**Scenario.** 1. The phone runs as recommended (Auto-Lock Never). Workflow "Morning" is scheduled at 07:30; its first step is Ask you: "Start the coffee machine?". 2. Nobody is at the phone. 3. 08:00: a second scheduled workflow is due. 09:00: a paired device asks for a task. 4. 09:30: the owner comes back and taps Yes.

**What happens.** The question stays open without limit, and nothing announces it outside Jarvis. The 08:00 workflow is refused as busy at every check and is lost when its 15-minute window ends. The device's task, voice, Siri and Shortcuts are refused with "The workflow “Morning” is running." The Yes at 09:30 then ends in "The workflow ran out of time.", because the core's one-hour limit is only checked when an answer arrives.

**What should happen.** Like a session's question: withdrawn after the human deadline (600 s), counted as no, and the slot is free again.

**Proposed fix.** In case .askOwner, race center.broker.askYesNo(question) against the same 600 s the driver uses. Cancelling the asking task withdraws exactly its own prompt; on timeout set event = .ownerAnswered(yes: false, text: "").

**Test.** JarvisKit test with an owner who never answers and a short injected deadline: run a workflow [askOwner, notify]; expect the run to end and center.isBusy == false, then a second start to succeed. Today it never ends.

**Trace.** Paths below . WorkflowRunner.swift:204-213 awaits askYesNo with no timeout. Shell/Sources/JarvisKit/App/HumanPromptBroker.swift:116-125 ends only by an answer, a withdrawal or cancellation. Sessions do have the limit: Shell/Sources/JarvisKit/Driver/SessionDriver.swift:380 and 400 use humanTimeout, DriverConfiguration.swift:74 is 600 s. TaskCenter.swift:181-184 and 247-250 refuse everything else while a workflow runs. WorkflowScheduler.swift:96 (15 minutes) and :212-214. core/jarvis-skills/src/run.rs:82 (one hour) and :344-346 (checked only on an accepted event). No workflow test leaves the question unanswered. Traced, not run.

## APP-5. "Wait for an unlock up to" does not work above about 65 minutes: the driver's effect cap ends the wait and reports "Cancelled by the owner."

`Shell/Sources/JarvisKit/Driver/SessionDriver.swift:218`, medium

**Scenario.** 1. Control, "Wait for an unlock up to": 120 min (the stepper goes to 240). 2. 22:00: a paired device starts a task, the owner locks the phone at 22:01 and puts it away. Jarvis stays alive in the background, as a run needs anyway; a suspended process does not poll. 3. Every unlock poll is one effect: sleep 2 s, lockState(), .tick, the core answers AwaitUnlock again, effectCount += 1. 4. After about 2,000 polls (66-70 minutes) effectCount reaches maxEffects = 2,000. The same happens with the default 30 minutes when one run has three waits of 25 minutes: the core's limit is per wait, the cap is per run.

**What happens.** At about 23:10 the driver cancels the session. The result and the history say "Stopped" and "Cancelled by the owner.", the unlock notification goes, and unlocking at 23:30 resumes nothing. A workflow around it ends as Cancelled.

**What should happen.** The run waits the 120 minutes the owner set and goes on after the unlock at 23:30, or it ends Interrupted ("Phone stayed locked") at the owner's limit (JarvisSettings.swift:224-226, docs/ARCHITECTURE.md:117).

**Proposed fix.** In drive(), do not count unlock polls towards the cap: keep a second counter that is only increased when the effect is not .awaitUnlock, and compare that one with configuration.maxEffects. The core already bounds the wait with max_locked_wait_ms.

**Test.** DriverLockTests: LockablePhone(locked: true, unlockAfterPolls: 60) with maxEffects = 40 and unlockPollInterval 1 ms; expect status .success. Today: endReason .effectLimitReached(40), status .cancelled.

**Trace.** Paths below . SessionDriver.swift:194-195 counts every step; :218-221 sets the stop reason; :189-191 then delivers .cancel; :417-447 awaitUnlock answers .tick after one 2 s poll. Shell/Sources/JarvisKit/Driver/DriverConfiguration.swift:76 (2,000) and :78 (2 s); Shell/App/Jarvis/AppModel.swift:353 uses these defaults in the real app. Shell/App/Jarvis/Views/ControlView.swift:243-244 range 1...240; JarvisSettings.swift:442 and 459 pass it to the core. core/jarvis-agent/src/session.rs:1669-1685 emits AwaitUnlock again on each tick; :977-979 writes "Cancelled by the owner." for any Cancel. The existing tests cover a 2 s limit (DriverLockTests.swift:233) and a cap of 3 (DriverTests.swift:189), never both together. Traced, not run.

## APP-6. "Try one" on Ask offers a finished workflow by its name; tapping it gives the name to the model as a task instead of running the workflow

`Shell/App/Jarvis/Views/AskView.swift:16`, medium

**Scenario.** 1. The scheduled (or manual) workflow "Morning" has run once. Its history entry is written last, so it is the newest record. 2. Ask shows it as the first row under "Try one": "Morning, Jarvis works it out on screen, New". 3. The owner taps it, expecting the workflow. 4. model.start("Morning") goes to ask, then workflows.resolve. That compares the text with phrase triggers only, never with names, and returns .plain.

**What happens.** startRun("Morning", skill: nil): a free agent session drives the phone with the single word "Morning" as the owner's request. The workflow does not run.

**What should happen.** The row starts the workflow, or workflow entries are not offered as tasks.

**Proposed fix.** In suggestions, skip workflow entries: for record in model.history where record.isWorkflow != true && !seen.contains(record.task). Skip records with requesterText != nil in the same condition: tasks from a paired device or heard by voice are offered there as well, and a tap starts them as the owner's own words without the mark the run view shows.

**Test.** Move the selection into JarvisKit (for example TaskRecord.suggestions(from:)) and expect that a record made with TaskRecord(workflowRun:name:...) is not in it. Today its name comes first. The playground uses two fixed suggestions, so no UI test sees this.

**Trace.** Paths below . AskView.swift:13-21 and 126-129. Shell/Sources/JarvisKit/App/TaskHistory.swift:101-108 sets task: name, isWorkflow: true. Shell/Sources/JarvisKit/Workflows/WorkflowRunner.swift:261-266 appends that record. Shell/App/Jarvis/AppModel.swift:534-536 and 435-442. Shell/Sources/JarvisKit/Workflows/WorkflowLibrary.swift:226-237 maps noMatch to .plain. core/jarvis-skills/src/workflow_store.rs:191-206 matches only Trigger::Phrase. Traced, not run.

## APP-7. A question nobody answers ends the task as "Cancelled by the owner."

`Shell/Sources/JarvisKit/Driver/SessionDriver.swift:411`, low

**Scenario.** 1. A paired device or the owner starts "Set an alarm". 2. The model asks "For what time?". 3. The phone lies on the table (Auto-Lock Never, as recommended) and nobody answers for 600 s. 4. The driver withdraws the question and stops the session with .noAnswer.

**What happens.** The result card, the history entry and the paired device all say "Stopped" / "Cancelled by the owner." Nobody cancelled, and nothing says that a question went unanswered: endReason and live.notes are shown on no screen. In a workflow set to continue on failure, the remaining steps are skipped as well, because Cancelled always ends the run.

**What should happen.** The result says why it stopped, for example "Stopped: Jarvis asked you something and got no answer."

**Proposed fix.** In drive(), before the RunResult is built (line 229): when stopReason is .noAnswer, replace outcome.summary with that sentence. Do the same with its own sentence for .effectLimitReached.

**Test.** DriverFailureTests.questionFailure: add #expect(result.outcome.summary != "Cancelled by the owner."). It fails today; the test checks only endReason and status.

**Trace.** Paths below . SessionDriver.swift:396-412 turns the timeout into stop(.noAnswer); :189-191 delivers .cancel; :204-206 takes the core's outcome as it is. core/jarvis-agent/src/session.rs:977-979 has one fixed summary for every Cancel. Shell/App/Jarvis/Views/RunView.swift:241-249 shows status and summary only. Shell/Sources/JarvisKit/App/TaskHistory.swift:88-92 stores the same summary. endReason is read only by Shell/Sources/JarvisKit/QA/Transcript.swift:156 (rg). core/jarvis-skills/src/run.rs:396 ends the workflow on Cancelled. Traced, not run.

## APP-8. The result card says "Saved as a learned flow. Next run skips the model" after runs that saved nothing

`Shell/App/Jarvis/Views/RunView.swift:253`, low

**Scenario.** 1. The owner says "Hey Jarvis, turn off Wi-Fi" (a hands-free start), or a paired device asks for it. 2. The task succeeds with 4 model calls. The same holds for a successful task of the owner that used a tool, asked a question or tapped a point, and for a run whose memory could not be saved (disk full).

**What happens.** The card says "Saved as a learned flow. Next run skips the model and still asks you at the same step." The core stored no flow: a task that is not the owner's words teaches nothing, and tool calls, questions and point taps make the recording unusable. The next run calls the model again. A failed save (result.memory == .saveFailed) is shown nowhere.

**What should happen.** The line appears only when a learned flow for this task is really in the saved memory.

**Proposed fix.** RunView.swift:253: also require result.memory == .saved and a flow for this task, for example model.promotableFlows[live.task] != nil (filled by the refresh after each session).

**Test.** JarvisKit test: run the demo Wi-Fi task through TaskCenter with origin .voice; expect no flow in the memory snapshot and the card's condition (moved into JarvisKit) to be false. Today success && modelCalls > 0 is true.

**Trace.** Paths below . RunView.swift:253-257 checks only success and modelCalls. core/jarvis-agent/src/session.rs:5262-5280 stores a flow only when the origin is the owner's words and no lock left a result unknown. core/jarvis-memory/src/recorder.rs:118-133 marks tool calls, questions and point taps as not recordable; :223-258 returns None for them and for a run without steps. RunResult.memory is read only by Shell/Sources/JarvisKit/QA/Transcript.swift:157 (rg). Traced, not run.

## APP-9. A typed request disappears when its start is refused

`Shell/App/Jarvis/Views/AskView.swift:202`, low

**Scenario.** 1. The rules file was damaged; Ask shows the card "Your rules file was damaged ..." above the composer. 2. The owner types a long request and taps Send, which is not disabled in this state. 3. send() empties the field, then calls model.ask, and TaskCenter.start answers .settingsUnavailable.

**What happens.** The text is gone and nothing else changes on screen. The refusal text equals the card's text, and line 76 therefore does not show it a second time. After confirming the review the owner has to type everything again.

**What should happen.** The words stay in the composer when nothing started and no chooser or values sheet opened.

**Proposed fix.** Let AppModel.ask return whether a run started or a sheet opened, and set text = "" in send() only then.

**Test.** UI test with a damaged settings.json: type a request, tap Send, expect the composer to still hold it. Today it is empty.

**Trace.** Paths below . AskView.swift:198-204 clears before asking; :187 disables Send only for empty text or a running task; :76 hides an error equal to the problem card. Shell/App/Jarvis/AppModel.swift:435-442 and 569-577 only set setupError. Shell/Sources/JarvisKit/App/TaskCenter.swift:180 refuses. Traced, not run.

## Suspicions that turned out to be handled

- IORace resumes its continuation exactly once: early result, cancel before the waiter is installed, timeout and outside resolve are all covered.
- Concurrent SessionDriver.run() calls share one run and one result; a cancel before run() ends it as cancelled; memory is saved once, also after a cancel.
- HumanPromptBroker.onChange can arrive out of order, but AppModel reads broker.pending again on the main actor.
- A question abandoned by a lock, a timeout or a cancel withdraws only its own prompt, also between reserve and install; a late answer to a replaced id is refused.
- The approval frame's begin, end and remove are balanced on every exit of confirm; no picture is kept after a launch on a locked phone.
- value(of:within:) returns at its limit without cancelling the task it waits for.
- Away mode: leaving twice never writes brightness 0; going dark again after a task is a listed open item.
- Contradictory lock answers: the strict unlock wait needs two unlocked polls and is tested (DriverContradictoryLockTests).
- Scheduler: a workflow refused as busy is tried again inside its window, and no minute fires twice.
- A run that could not start still shows a result card with the reason and "New task".
- A tool call interrupted by a lock is not repeated by the core; the model is told that the result is unknown.
- Rules that cannot be read before the first unlock are read again on protected data and on scene activation; a refused save is told to the owner.
- Remote and voice start and stop never run inside TaskCenter.start's own event, so no cancel is lost before the task exists; voice stop also stops a workflow.
- A remote decision that arrives after a lock interrupted the question is refused as stale.
- Wait (at most 10 s) and long press (at most 5 s) fit the 20 s act deadline.
- Runner client and server: an abandoned connect closes its own stream; a perform is never sent twice.
- The workflow Wait step and the shell's clock both use the continuous clock; the core repeats a wait that was answered too early.
- A late Approve that ends as "Time budget used up." is documented and tested.
- Siri and Shortcuts answers carry no screen content for a locked phone; the unlock notification uses only fixed core texts.
- A Notify step posts only the owner's own step text, never a session's result (run.rs:456-459).
- A switched-off workflow named by id or name from Shortcuts is found, but the core ends it at Start with "The workflow is disabled." (run.rs:409).
- "Run again" on a task heard by voice runs the words as the owner's: a documented open decision, and the run view says so.
- The setter of the owner sheet's binding can only decline or withdraw, which is the safe direction.
