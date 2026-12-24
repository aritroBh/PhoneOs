# Skills and workflows: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader; whoever fixed a finding showed it with a failing test first.

| Id | Severity | Finding | State |
|---|---|---|---|
| WF-1 | high | The run view cannot be left when a workflow without a task starts while a finished task's result is still on screen | fixed in dea7dee |
| WF-2 | high | Looking for learned flows parses the whole memory once per finished task and per flow on the main thread: the app freezes longer the more it has learned | fixed in c6d4917 |
| WF-3 | high | A replayed flow types a number without its sign: the second "Text +491701234567 saying hello" goes to 491701234567, and "20C" replays the flow learned for "-20C" | fixed in 4d0dfbd |
| WF-4 | medium | A scheduled workflow runs twice when something other than the scheduler started it at that time (the Shortcuts automation the app itself recommends, or Run now) | fixed in dea7dee |
| WF-5 | medium | Renaming or removing a {slot} in a skill's phrase leaves the old value required for ever: the skill asks for it on every use and no screen can remove it | fixed in dea7dee |
| WF-6 | medium | An "Ask you" step waits for ever: everything else is refused meanwhile, and after one hour even a Yes ends the run as failed | fixed in 01928c0 (core) and dea7dee (app) |
| WF-7 | low | Slot values of a skill lose their sign and symbols: "+49 170 1234567" becomes "49 170 1234567", "-5" becomes "5" | fixed in a2facb7 |
| WF-8 | low | A save, switch-off or delete that could not be written stays in force until the app restarts and then reverts; a second Save makes a second copy that also runs | fixed in e16d4c1 (the change is undone) and 8ee18aa (the list says why) |
| WF-9 | low | A workflow whose waits add up to an hour is saved without a word and then always fails at the wait | fixed in a2facb7 |
| WF-10 | low | Choosing another skill for a step keeps the old skill's values: the step always fails and the form has no field to clear them | fixed in dea7dee |
| WF-11 | low | A switched-off workflow hides the one that is on with the same name from Shortcuts | fixed in dea7dee |
| WF-12 | low | A phrase like "turn {state} the lights" can be saved but never matches "turn off the lights" or "turn on the lights" | fixed in a2facb7 |
| WF-13 | low | With "go on after a failure" a failed step is shown as done in the workflow's result | fixed in dea7dee |
| WF-14 | low | After the phone's clock was ahead for a moment, a scheduled workflow stays silent until that date | fixed in 1be5a9d |
| WF-15 | low | "Next run" is an hour off across a daylight-saving change | fixed in dea7dee |
| WF-16 | low | With a Buddhist or Japanese system calendar 29 February and 1 March share one schedule slot: the second day's run is skipped | fixed in dea7dee |

## How they were fixed, and what was found on the way

None was wrong. WF-2, WF-14 and the store's half of WF-8 were fixed by the work on recovery (c6d4917, 1be5a9d, e16d4c1); every other one was made to fail in a test first. The Swift tests are in `WorkflowReviewTests.swift` unless another file is named, the Rust tests in `core/jarvis-skills/tests`.

| Id | Test | Fixed differently than proposed |
|---|---|---|
| WF-1 | `RunCoverTests` (`workflowOverAResult`, `controls`, `shown`), UI test `testWorkflowOverAnOpenResultCanBeLeft` | both proposals, and one cover for both run views instead of two |
| WF-2 | `learned_flows_reads_the_memory_once_however_many_tasks_there_are`, `learned_flows_reads_the_memory_once_however_many_flows_there_are` (`core/jarvis-ffi/tests/skills.rs`) | the one core call, and off the main actor; a look that ends after a later one began is dropped |
| WF-4 | `OneRunPerMinuteTests` (eight tests) | the scheduler hears every start itself (`heard`); a second request by the owner is not refused, nor a shortcut that comes later than two minutes after the schedule's own start (83967fbc) |
| WF-5 | `removedSlot`, `leftBehind`; `SkillTests.crud` expected the old value to stay | also takes away what an earlier version left behind |
| WF-6 | `UnansweredQuestionTests`; `a_question_without_an_answer_stops_the_run` | silence is not a "no": the run stops at the question (`NotAnswered`). As a "no", a workflow without a condition would have gone on to its next task with nobody there |
| WF-7 | `a_value_keeps_the_signs_and_symbols_written_with_it`, `separators_and_closing_marks_stay_out_of_a_value` | a closing ".", "!" and the like stay out as before, "?" and symbols stay in |
| WF-8 | `FailedLibrarySaveTests` (`StoreRecoveryTests.swift`), `savedTwice` | |
| WF-9 | `waits_that_use_up_the_time_of_a_run_are_warned_about`, `waits_that_leave_no_time_for_the_tasks_are_warned_about` | also waits below the hour that leave the other steps too little of it (a862136d) |
| WF-10 | `anotherSkill`, `slotRemovedLater` | when saving, not when choosing: the owner who goes back to the first skill finds the values again |
| WF-11 | `find` | one that is off is never found, and the name comes before the id |
| WF-12 | `a_slot_may_stand_for_one_word_of_an_equivalent_phrase`, `an_equivalent_phrase_is_not_taken_apart_for_a_phrase_of_one_word` | the phrase is compiled a second time; not when its other words are only the slot ("log {what}") |
| WF-13 | `failedSteps`, `refusedStep` | |
| WF-14 | `clockRanAhead` (`ScheduleRecoveryTests.swift`), `clockSetBackDoesNotRefire` (`WorkflowTests.swift`, extended) | a minute more than a day ahead counts as fired up to now; since 83967fbc more than an hour (WF-22) |
| WF-15 | `nextRun` | |
| WF-16 | `localDays` (ten calendars, two years) | |

Near them, each with a test that failed before, except the first and the last two, whose old code was in the app (the first has a test of the new texts, the last two have UI tests):

- Siri can start a workflow on a locked phone, and its answer (the workflow's name, the task's result, the name nobody has) stood on the lock screen. It now says only whether something ran and went well (`ExternalAnswerTests`). Not seen on a phone yet.
- A step that was refused in the middle of a run (the rules could not be read any more) was shown as done when the workflow goes on after failures (`refusedStep`).
- A condition that nothing before it can fulfil ("only continue if you said yes" without a question) stopped every run and was saved without a word: the form names it (`conditions_that_can_never_hold_are_warned_about`).
- A workflow renamed to something else was still found under its old name before the one that has that name now (`find`).
- A start noticed while the disk was full was forgotten after a relaunch (`fullDisk`).
- A workflow refused because something is missing (the look before every start came after this review) was listed in Activity as interrupted after the next launch (`leavesNothing`, `closedWhileLooking`; fixed in 0c8c96c at the same time); it took the outcome of the last run off the open run view, which was then empty and without a button when a paired device had asked (`refusedOverAnOutcome`); and when the schedule had asked, a Shortcuts automation was told that the workflow had been started (`automationAfterARefusedStart`).
- A run that started in Away mode changed two covers at once (UI-29): the Away screen shares the run views' cover now (UI test `testWorkflowInAwayModeTakesItsPlace`).
- iOS drops a cover that is asked for while a sheet or a question of its own ("Delete this workflow?", the file picker) is up, and does not come back to it: the run had no view, and no later one had either until Jarvis was closed. The cover is asked for again once nothing is up (UI tests `testWorkflowBehindAnOpenFormComesUpAfterIt`, `testWorkflowUnderAQuestionComesUpAfterIt`; written from what is known of iOS, not seen failing: no Mac here).

Looked for and not found: a second run when the schedule, a phrase, Siri and a paired device ask at the same moment (`allAtOnce`), after flying west (`flyingWest`), a run changed by editing, switching off or deleting its workflow (`changedWhileItRuns`), a "yes" that outlives a later question (`a_yes_does_not_outlive_a_later_question`).

Left open: see "Workflows and schedules" under *Known gaps* in `docs/ARCHITECTURE.md`.

## WF-1. The run view cannot be left when a workflow without a task starts while a finished task's result is still on screen

`Shell/App/Jarvis/Views/RunView.swift:89`, high

**Scenario.** 1. The owner runs "Turn off Wi-Fi". The result stays on screen (showingRun is true, no session runs). The phone stands on the desk with Jarvis open, which is the only state in which schedules run. 2. At 05:30 the scheduled workflow "Morning note" (one Notify step, like the app's own seed) fires. The same happens with Notify, Wait or Ask-you workflows started by a Shortcuts automation or a paired device, also while Jarvis is in the background with the result left open, and with [Wait 10 min, Run skill] stopped during the wait. 3. The workflow ends. 4. The owner wants to leave the view.

**What happens.** The result is gone. The view shows an empty title and "Standing by", and its only button is Stop, which does nothing because nothing runs. There is no "New task", a full-screen cover has no swipe to dismiss, the tab bar is hidden, and the workflow's own run view is held back because showingRun is true. The owner is stuck until the app is killed or a task with a session starts from outside (Siri, paired device).

**What should happen.** A run view with nothing running can always be left, and the workflow's run view appears.

**Proposed fix.** RunView.swift:89: show Stop when `live.isRunning || model.isRunning`, otherwise the "New task" row, with "Run again" only when `!live.task.isEmpty`. Alternative: set `showingRun = false` in `.workflowStarted` (AppModel.swift:734-738); that is safe because beginWorkflow refuses while a session runs.

**Test.** UI test (playground): finish a task, leave the result open, start a notify-only workflow (seeded schedule or the in-process paired device) and expect `run.newTask` or `workflow.run.done` to exist. Or move the decision into JarvisKit, e.g. `LiveRun.canLeave(isBusy:)`, and assert it is true for a fresh `LiveRun()` with nothing busy.

**Trace.** AppModel.swift:734-738 `.workflowStarted` sets `live = LiveRun()` and showingWorkflowRun = true but leaves showingRun alone. LiveRun.swift:57, 72, 96-101: a fresh LiveRun is standingBy, result nil, isRunning false. JarvisApp.swift:66 keeps the RunView cover up; JarvisApp.swift:72-75 shows the workflow cover only when `showingWorkflowRun && !showingRun`. AppModel.swift:739-741 `.workflowFinished` does not touch live. RunView.swift:89-100: `live.result == nil` gives only Stop; the only callers of dismissRun are RunView.swift:113 and 119 in the other branch. AppModel.swift:633-639 stop() -> TaskCenter.swift:238-241 cancelSession() with no session does nothing. If the workflow has a task step, `.sessionStarted` fills live and a result follows, so only workflows that end without a session are affected. No UI test starts a workflow over an open result. Traced by reading; no Swift toolchain here.

## WF-2. Looking for learned flows parses the whole memory once per finished task and per flow on the main thread: the app freezes longer the more it has learned

`Shell/App/Jarvis/AppModel.swift:822`, high

**Scenario.** After some weeks 50 different tasks have succeeded and each left a learned flow (the caps are 200 flows and 200 history records). refresh() runs at launch, after every task and every workflow, and when Activity is opened or pulled down; saving a task as a skill runs the same search. In a workflow with several task steps the refresh after step 1 runs while step 2 already acts in another app.

**What happens.** refreshPromotable runs synchronously on the main actor and calls promoteFlow(memoryJson:) for every distinct successful task text times every flow that is not a skill yet; every call copies and parses the whole memory JSON. Measured in a scratch copy (Linux, release build, busy 4-core machine), per history record: 10 flows / 83 KB 19-43 ms; 25 flows / 112 KB 68-88 ms; 50 flows / 161 KB 234-326 ms; 100 flows / 258 KB 0.69-0.90 s; 200 flows / 454 KB 2.2-2.8 s. Multiplied by the number of distinct tasks that is about 2 s at 25, 12-16 s at 50 and over a minute at 100 (extrapolated; an iPhone was not measured). Nothing on screen reacts during that time, neither Stop nor a confirmation sheet, and iOS may end an app whose main thread hangs that long.

**What should happen.** The memory is parsed once per refresh, or the work happens off the main actor.

**Proposed fix.** One core call that parses once and answers for all texts, for example `learnedFlows(memoryJson, flowIds, tasks) -> [task: flowId]` beside promote_flow in core/jarvis-ffi/src/skills.rs, called with the distinct task texts from refreshPromotable. Stop-gap in Swift only: build the scratch store once per refresh, match every distinct text against it, and do it in a detached task.

**Test.** SkillTests: memory with 50 flows and 50 successful records; computing the promotable flows must finish within e.g. 500 ms, or count the parses through an injected promoter (2,500 today, 1 or 50 after the fix).

**Trace.** AppModel.swift:1325-1331 refresh() -> 822-832 refreshPromotable, for each record without a result -> SkillLibrary.swift:413-423 learnedFlowID: a new scratch store and one promoteFlow per flow id -> core/jarvis-ffi/src/skills.rs:224-243: `MemoryStore::from_json(&memory_json)` in every call. Callers of refresh: JarvisApp.swift:103, AppModel.swift:733 and 741, ActivityView.swift:125-126; also promote at AppModel.swift:811. Caps: core/jarvis-memory/src/store.rs:16 (200), TaskHistory.swift:137 (200). The session driver is not on the main actor (TaskCenter.swift:189-208), so a running task continues while the screen is frozen. Tasks without a matching flow are recomputed for every record, because result[record.task] stays nil.

## WF-3. A replayed flow types a number without its sign: the second "Text +491701234567 saying hello" goes to 491701234567, and "20C" replays the flow learned for "-20C"

`core/jarvis-memory/src/intent.rs:369`, high

**Scenario.** Found while following slot values out of my area. 1. "Text +491701234567 saying hello" succeeds; the model typed "+491701234567", and a flow is learned. 2. The owner asks the same again, or with +4915112345678. Also: "Set the freezer to -20 degrees" (typed "-20"), then the same request or "-18 degrees"; or "Set the freezer to -20C", then "Set the freezer to 20C".

**What happens.** The replay types "491701234567" / "4915112345678", "20" / "18", and for the last pair "-20" although the owner asked for 20. No model looks at it: the replay ends with success "Done (saved routine).". A send still asks as usual, but a plain value field may not. The same cut also turns "are you home?" into "are you home" and "C++" into "C".

**What should happen.** The replay types exactly what the owner wrote, or the flow does not apply and the model does the task.

**Proposed fix.** In words() of intent.rs (127-165) and its mirror core/jarvis-skills/src/text.rs (28-69): a `+`, `-`, `−` or currency sign directly before a digit and not after a word character belongs to the word, in its span and in its normal form, so the value keeps it and "-20c" and "20c" get different keys. In recorder.rs:306-311 compare the bound value with the typed text exactly instead of through `outer`, so that a value the key cannot give back is stored unslotted. Drop stored flows whose typed literal has a sign that their key lacks.

**Test.** core/jarvis-memory/tests/intent.rs: record a flow for "Set the freezer to -20 degrees" typing "-20", find the same text again and expect the replay to type "-20" (today "20"); a flow learned from "Set the freezer to -20C" must not be found for "Set the freezer to 20C" (today it is).

**Trace.** intent.rs:127-150: only letters, digits and apostrophes make words, everything else is a separator; 153-165: the normal form keeps only alphanumerics; 368-370: the value is cut from the first word's start to the last word's end. recorder.rs:305-311 accepts the loss, because `outer` trims all non-alphanumerics on both sides before comparing. store.rs:113-141 finds the flow by the sign-less key. session.rs:1094-1097 starts the replay without the model; replayer.rs:209-222 types the binding; session.rs:3039-3042 finishes with success when the steps are done. Scratch test output: `"Text +491701234567 saying hello" (typed "+491701234567") key "text {1} saying hello"; then the same: the replay types "491701234567"`; `"Set the freezer to -20 degrees" ... the replay types "20"`, then "-18": `"18"`; `"Set the freezer to -20C" (typed "-20") key "set freezer to 20c"; then "Set the freezer to 20C": the replay types "-20"`; `"Search for C++" ... "C"`. The existing test tests/intent.rs:98-103 pins only a dropped "!" and quotes.

## WF-4. A scheduled workflow runs twice when something other than the scheduler started it at that time (the Shortcuts automation the app itself recommends, or Run now)

`Shell/Sources/JarvisKit/Workflows/WorkflowScheduler.swift:210`, medium

**Scenario.** The workflow "Morning" runs daily at 08:00. Its page says "Schedules run while Jarvis is open. For exact times, add a Shortcuts automation that runs 'Run Jarvis workflow'.", so the owner adds that automation for 08:00 with "Morning". (a) Jarvis is closed: the automation runs the workflow in the background, and the owner opens Jarvis at 08:03. (b) Jarvis is open: the automation starts it, the scheduler is refused with alreadyRunning, the run ends at 08:01 and the next 20-second check comes. (c) The owner's own task runs until 08:05, then the owner taps Run now, and the run ends at 08:06.

**What happens.** The scheduler still sees the 08:00 minute as not fired and starts the workflow again (inside its 15-minute window). Every step runs twice: toggles go back, tasks start again and ask again.

**What should happen.** One run for the 08:00 minute, whoever started it.

**Proposed fix.** Give the scheduler a method such as `markStarted(id:at:)` (take `due(at:)`, keep the entry of that id, `markFired` it) and call it from AppModel.taskEvent(.workflowStarted(slot)) with slot.workflowId. For the reverse order (the scheduler ran it, the automation comes seconds later) runExternal can answer that the workflow has just run for this minute.

**Test.** WorkflowTests: schedule 07:30; start the workflow through the runner, let it end, report the start to the scheduler; `scheduler.tick(at: at(7, 31), runner:)` must be nil (today it returns the workflow's id).

**Trace.** WorkflowScheduler.swift:206-211: only tick() marks a minute as fired; 145-162: due() looks at fired, firedSlot, firedThrough and updatedMs, never at the last run; core/jarvis-skills/src/workflow_store.rs:150-165: record_run changes runs, last_run_ms and last_outcome only. Other starts: AppModel.swift:881-890 startWorkflow, 895-917 runExternal, RemoteControlService.swift:681-686; none of them tells the scheduler (AppModel uses it only at line 933). Catch-up on opening: AppModel.swift:1230-1239 and 922-929. Window 15 minutes: WorkflowScheduler.swift:96. The advice text: WorkflowsView.swift:97; the intent runs without opening the app: RunJarvisWorkflowIntent.swift:13. The existing test waitsWhileBusy (WorkflowTests.swift:414-432) uses a different workflow as the blocker, so it does not pin this.

## WF-5. Renaming or removing a {slot} in a skill's phrase leaves the old value required for ever: the skill asks for it on every use and no screen can remove it

`Shell/Sources/JarvisKit/Skills/SkillLibrary.swift:305`, medium

**Scenario.** 1. The owner writes the skill "Lights out" with the phrases "lights out" and "text {who} goodnight". 2. The owner edits it and deletes the second phrase (or renames a slot, for example "text mom {text}" to "text mom {message}"). 3. The owner says "lights out".

**What happens.** The skill keeps the parameter `who` as required. The phrase matches exactly, but `missing` is ["who"], so the values sheet asks for "who" on every use. From Siri the words run without the skill, so without its guidance and its "stay inside these apps". Workflow steps saved before the edit fail with missing parameters. After eight different slot names the skill cannot be saved any more. The editor has no field for parameters; only deleting the skill helps.

**What should happen.** A parameter that existed only because of a slot goes away with that slot.

**Proposed fix.** SkillLibrary.swift:305: `let oldSlots = Set((existing?.triggers ?? []).flatMap { SkillDraft.slots(in: $0) })`, and keep an old parameter only when `!oldSlots.contains(p.name)`.

**Test.** SkillTests: save a skill with "lights out" and "text {who} goodnight", save again with only "lights out"; `route("lights out")` must be `.run` (today `.askArguments`). The expectation at SkillTests.swift:55 ("a declared parameter without a slot is kept") must then be limited to parameters that never were a slot.

**Trace.** SkillLibrary.swift:302-305 re-adds every old parameter; core/jarvis-skills/src/skill.rs:442-448 counts it as missing, 431-437 refuses the context, 297-302 refuses more than 8 parameters (MAX_PARAMS, line 33); WorkflowLibrary.swift:241-245 routes to askArguments; AppModel.swift:447-449 opens the values sheet; AppModel.swift:547-558 (Siri) falls to plain words. SkillDraft (SkillLibrary.swift:64-99) and the editor (SkillsView.swift:602-761) have no parameters; Edit exists for Written skills only (SkillsView.swift:361). Scratch test: score 1000, exact, missing ["who"]; context -> MissingParams { skill: "lights-out", params: ["who"] }; the renamed slot gives args {message: ...}, missing [the old name].

## WF-6. An "Ask you" step waits for ever: everything else is refused meanwhile, and after one hour even a Yes ends the run as failed

`Shell/Sources/JarvisKit/Workflows/WorkflowRunner.swift:207`, medium

**Scenario.** The phone stands with Jarvis open. At 23:00 the scheduled workflow [Ask you "Lock the front door?", Only continue if You said yes, Task "Lock the front door"] starts while the owner is asleep. At 07:00 the daily workflow "Morning" is due. At 07:20 the owner taps Yes.

**What happens.** The question stays up all night. "Morning" is refused at every check and lost once its 15-minute window is over. Tasks from a paired device are refused, and Ask is disabled. The owner's Yes at 07:20 then ends the run with "Failed: The workflow ran out of time." and the door task never runs.

**What should happen.** The question ends by itself after a limit, as questions inside a task do (600 s), counts as no, and the phone is free again.

**Proposed fix.** WorkflowRunner.swift:204-213: race askYesNo against a limit (600 s like DriverConfiguration.humanTimeout, at most what is left of max_total_ms). When it passes, cancel the asking task (the broker withdraws the prompt by its id) and feed `.ownerAnswered(yes: false, text: "")`.

**Test.** WorkflowTests: a workflow with one Ask-you step, nobody answers, an injected short limit: the run finishes, `h.center.isBusy` is false and `broker.pending` is nil (today it never ends).

**Trace.** HumanPromptBroker.swift:116-125 has no timeout; questions inside a session have one: SessionDriver.swift:380 and 400 with DriverConfiguration.swift:74 (600 s). WorkflowRunner.swift:207 awaits without a limit. core/jarvis-skills/src/run.rs:342-346 checks the one-hour budget (77-86) only when the answer arrives and then ends the run as Failed. Meanwhile TaskCenter.swift:181-184 and 247-250 refuse tasks and workflows, and WorkflowScheduler.swift:212-214 returns without firing until the window (15 minutes) has passed. Scratch test: Yes after 8 hours -> Failed, steps_run 1, "The workflow ran out of time."

## WF-7. Slot values of a skill lose their sign and symbols: "+49 170 1234567" becomes "49 170 1234567", "-5" becomes "5"

`core/jarvis-skills/src/matcher.rs:427`, low

**Scenario.** A skill with the phrase "call {number}" and the request "call +49 170 1234567"; a skill with "set the thermostat to {temp}" and the request "set the thermostat to -5".

**What happens.** The arguments are number = "49 170 1234567" and temp = "5". The model reads "Details: temp = 5" directly below "Task: set the thermostat to -5", so the prompt contradicts itself. Also "$20" -> "20" and "C++" -> "C".

**What should happen.** The value as the owner wrote it (the module says the last slot takes the rest as written).

**Proposed fix.** matcher.rs:425-427: widen the cut to the left over a sign or currency symbol that stands directly before the first word, and for the last slot to the right up to the end of the text without trailing white space (tests/matcher.rs:78-81 pins a dropped "!", decide that one). The tokeniser change of the replay finding covers the number cases in both crates.

**Test.** core/jarvis-skills/tests/matcher.rs: `match_task("call +49 170 1234567")` gives args["number"] == "+49 170 1234567"; "set the thermostat to -5" gives "-5".

**Trace.** core/jarvis-skills/src/text.rs:28-50 (words are letters, digits, apostrophes), matcher.rs:409-428 (the value is cut from word start to word end), skill.rs:396-404 (cleaning does not bring it back), core/jarvis-agent/src/prompt.rs:334-362 and 407-413 (the "Details:" line). Scratch output: "call {number}" <- "call +49 170 1234567": {"number": "49 170 1234567"}; "set the thermostat to {temp}" <- "set the thermostat to -5": {"temp": "5"}; "pay bob $20": "20"; "search for C++": "C". The task text itself keeps the owner's words, therefore low.

## WF-8. A save, switch-off or delete that could not be written stays in force until the app restarts and then reverts; a second Save makes a second copy that also runs

`Shell/Sources/JarvisKit/Workflows/WorkflowLibrary.swift:347`, low

**Scenario.** The phone's storage is full, so writing workflows.json fails. (a) The owner deletes the scheduled workflow "Morning" or switches it off in the list. (b) The owner saves a new scheduled workflow "Morning", sees "cannot write workflows.json", frees some space and taps Save again in the same form.

**What happens.** (a) The delete changes only the memory: the page shows "This workflow is gone." and the error text is never shown, because it is drawn only inside the workflow's content; the switch in the list throws the error away. After the next launch the workflow is back, or on again, and runs at its time. (b) The first copy is already in memory, so the second Save gets the id "morning-2"; both are written, and at 07:30 both run one after the other. If the owner cancels the form instead, the workflow that "could not be saved" still runs until the app restarts.

**What should happen.** A change that was not written is not in force, the owner sees that it failed, and saving again makes one workflow.

**Proposed fix.** In both `mutate` functions (WorkflowLibrary.swift:330-351 and SkillLibrary.swift:445-461): take `let before = try s.store.toJson()` before the change, and when the write fails put it back (`if let old = try? JarvisWorkflows(json: before) { s.store = old }`), then throw. Show the refusal of the switch at WorkflowsView.swift:151 instead of dropping it.

**Test.** WorkflowTests: a library whose file lies below a regular file (creating the folder fails): `save` throws `.io` and `library.workflows` must be empty (today it holds one); the same for SkillLibrary.

**Trace.** WorkflowLibrary.swift:336 changes the live core store, 343-348 throws when the write fails, nothing restores the store; SkillLibrary.swift:451-458 is the same. AppModel.swift:842-873: refreshWorkflows() then shows the memory state. The form keeps `draft.id == nil` (WorkflowsView.swift:686-694), so WorkflowLibrary.swift:270-275 picks the next free id. The scheduler reads the memory (WorkflowLibrary.swift:183-185). Silent places: WorkflowsView.swift:151 `_ = model.setWorkflowEnabled(...)`; delete at 399 sets `error`, but 369-376 shows "This workflow is gone." and the error row (479-481) belongs to the content; SkillsView.swift:349-356 and 378-379 are the same. LibraryRecoveryTests (StoredFileTests.swift) covers only a file that cannot be read at launch. Read, not run; the crash-recovery builder may already touch this.

## WF-9. A workflow whose waits add up to an hour is saved without a word and then always fails at the wait

`core/jarvis-skills/src/workflow_store.rs:171`, low

**Scenario.** The owner makes [Wait 30 min, Notify "half time", Wait 30 min, Notify "done"]. The form's stepper allows 1 to 1,800 s per wait.

**What happens.** It is saved without a warning. In every run the second wait is refused: "Step 3 failed: the wait would run past the workflow's time budget." The last notification never comes.

**What should happen.** The form says so, as it does for the other problems that will fail a step.

**Proposed fix.** In `WorkflowStore::warnings` (171-187) add up the Wait steps; from the step on where the sum reaches `RunLimits::default().max_total_ms`, push a line such as "step 3: the waits before it already use the hour a workflow may take".

**Test.** core/jarvis-skills/tests/workflows.rs: `warnings` for that workflow is not empty (today []).

**Trace.** WorkflowsView.swift:797 (stepper 1...1_800), core/jarvis-skills/src/workflow.rs:403-409 (validates each wait alone), run.rs:77-86 (one hour in total) and 460-469 (the wait is refused), workflow_store.rs:171-187 (warnings look at RunSkill steps only), WorkflowRunner.swift:125 (the default limits are used). Scratch output: validate Ok, warnings [], then Failed, steps_run 3, failed_step Some(2).

## WF-10. Choosing another skill for a step keeps the old skill's values: the step always fails and the form has no field to clear them

`Shell/App/Jarvis/Views/WorkflowsView.swift:829`, low

**Scenario.** In a "Run skill" step the owner chooses "Text someone" (parameter who), types "Sam", then taps the chip "Lights out" (no parameters), saves and runs the workflow.

**What happens.** The value who = Sam is sent with "lights-out". Every run fails at that step: the skill "lights-out" has no parameter "who". The form shows this as a warning, but it shows only the fields of the chosen skill, so the value cannot be removed except by choosing the old skill again and emptying the field, or by deleting the step.

**What should happen.** Only values of the chosen skill's parameters are kept.

**Proposed fix.** When a skill is chosen, drop the other values: e.g. `StepDraft.choose(skill:)` in JarvisKit (`skillId = skill.id; args = args.filter { name in the skill's params }`), called at WorkflowsView.swift:829.

**Test.** JarvisKit test: a step with args ["who": "Sam"], then choose the skill without parameters: `library.warnings(for: draft)` is empty (today it has one line).

**Trace.** WorkflowsView.swift:827-831 sets only skillId; 833-841 shows fields for the chosen skill's parameters only; WorkflowDraft.swift:253-254 sends every non-empty value; core/jarvis-skills/src/skill.rs:413-419 refuses an undeclared value; run.rs:437-444 and 579-593 fail the step. core/jarvis-skills/tests/workflows.rs:563-567 pins the warning for an undeclared value.

## WF-11. A switched-off workflow hides the one that is on with the same name from Shortcuts

`Shell/Sources/JarvisKit/Workflows/WorkflowLibrary.swift:208`, low

**Scenario.** The owner switches the old workflow "Morning" (id morning) off and makes a new "Morning" (id morning-2). A Shortcuts automation runs "Run Jarvis workflow" with "Morning".

**What happens.** find() returns the first match by id, the switched-off one. Every automation run answers "Morning: The workflow is disabled." and leaves a failed run in Activity; the new workflow never runs. The same with "morning", which matches the old one's id at line 207.

**What should happen.** The enabled one runs. The answer "There is no workflow ... (or it is off)" shows that a switched-off workflow should count as not there.

**Proposed fix.** WorkflowLibrary.swift:207-208: look among the enabled workflows first (id, then name) and take a disabled one only when nothing else matches, or not at all.

**Test.** WorkflowTests: two workflows named "Morning", the first off; `library.find("Morning")?.id == "morning-2"` (today "morning"). No test covers find() today.

**Trace.** WorkflowLibrary.swift:203-209: only the external key skips disabled ones; workflows are ordered by id (145-147); ids get -2 for a repeated name (270-274). AppModel.swift:902-917: runExternal starts what find() returned and gives the outcome's summary; core/jarvis-skills/src/run.rs:409-410: "The workflow is disabled."

## WF-12. A phrase like "turn {state} the lights" can be saved but never matches "turn off the lights" or "turn on the lights"

`core/jarvis-skills/src/skill.rs:239`, low

**Scenario.** The owner writes a skill "Lights", confined to the Home app and with own guidance, with the phrase "turn {state} the lights", and says "turn off the lights".

**What happens.** No match, for the only two values that make sense: in the request "turn off" is merged to "disable", while the phrase keeps the word "turn" because the slot stands between. The request runs as a plain task without the guidance and without the confinement, and nothing tells the owner. The same for "switch {x} ...", "log {x} ..." and "sign {x} ...".

**What should happen.** The phrase matches with state = "off" or "on".

**Proposed fix.** For triggers in which a slot directly follows a word that begins an EQUIVALENT_PHRASES entry (turn, switch, log, sign, e, wi), match also against the request's words before the merge. Do not refuse such phrases: "turn {device} off" is valid and does match "turn the lights off".

**Test.** core/jarvis-skills/tests/matcher.rs: trigger "turn {state} the lights", request "turn off the lights": exact match with args["state"] == "off" (today no match).

**Trace.** skill.rs:239-246 compiles the words of each chunk between slots; core/jarvis-memory/src/intent.rs:36-49 ("turn off", "switch off" -> "disable"); core/jarvis-skills/src/text.rs:78-106 and 129-133 merge the request; matcher.rs:355-357 rejects because the literal "turn" does not occur. Scratch output: "turn {state} the lights" <- "turn off the lights" / "turn on the lights": no match; "switch {state} wifi" <- "switch on wifi": no match; "turn {device} off" <- "turn the lights off": match, device = lights.

## WF-13. With "go on after a failure" a failed step is shown as done in the workflow's result

`Shell/Sources/JarvisKit/Workflows/WorkflowRunner.swift:278`, low

**Scenario.** A workflow that continues after failures: [Run skill A (switched off), Run skill B (deleted), Notify "done"].

**What happens.** The summary says "Finished with 2 failed steps.", but the chain shows step 1 failed, step 2 done, step 3 done. When the failing steps come last ([Notify, A, B]), the last one stays "not run" although it was tried and failed.

**What should happen.** failed, failed, done (and done, failed, failed).

**Proposed fix.** WorkflowRunner.swift:274-286 (moveTo): a passed step that is still `.pending` becomes `.done` only when it is a stopUnless step, otherwise `.failed`. The same in finish() (243-259) for steps below outcome.stepsRun that are still pending.

**Test.** WorkflowTests: run that workflow with onFailure .continue; `progress.states == [.failed, .failed, .done]` (today [.failed, .done, .done]).

**Trace.** core/jarvis-skills/src/run.rs:437-496: a skill step that cannot start fails inside advance() without any effect, so the shell's first effect already belongs to step 3; run.rs:514-519 keeps only the first failed step. WorkflowRunner.swift:187 and 278-280 mark every passed pending step as done; 248-250 corrects only outcome.failedStep. Scratch output: the first effect is Notify at step index 2, then CompletedWithFailures, steps_run 3, failed_step Some(0).

## WF-14. After the phone's clock was ahead for a moment, a scheduled workflow stays silent until that date

`Shell/Sources/JarvisKit/Workflows/WorkflowScheduler.swift:154`, low

**Scenario.** The owner sets the phone's date one year ahead (people do this for games) while Jarvis is open at 07:35. The daily 07:35 workflow fires. The owner sets the date back.

**What happens.** The fired minute lies one year in the future, so the workflow is refused every day for a year. The list still says "Next run tomorrow 7:35 AM". Switching it off and on or saving it again does not help, because the entry belongs to its id and is never pruned.

**What should happen.** It runs again from the next day on.

**Proposed fix.** In due() / tick(): an entry of `fired` (and `firedThrough`) later than `time.epochMinute` is set to `time.epochMinute` and stored. A minute at or before now still cannot fire twice, so the existing test clockSetBackDoesNotRefire stays green.

**Test.** Extend clockSetBackDoesNotRefire (WorkflowTests.swift:505-526): after the check on the 23rd at 07:40, `tick(at: at(24, 7, 35))` must start the daily workflow (today nil until 3 December).

**Trace.** WorkflowScheduler.swift:79-83 (an older minute never replaces a later one), 154 (`last >= minute` refuses), 177-194 (entries go only with the workflow), class comment 31-33 (never pruned by time, on purpose, against firing twice). Next-run text: WorkflowLibrary.swift:189-192 and WorkflowsView.swift:137-138 do not look at the scheduler.

## WF-15. "Next run" is an hour off across a daylight-saving change

`Shell/App/Jarvis/Views/WorkflowsView.swift:169`, low

**Scenario.** New York, Saturday 7 March 2026, 20:00 EST, a workflow daily at 07:30 (the clocks go forward that night).

**What happens.** The list and the workflow's page say "Next run tomorrow 8:30 AM"; it runs at 7:30 AM. On the evening of 31 October 2026 they say 6:30 AM. For weekly workflows the wrong hour stands for up to a week.

**What should happen.** "tomorrow 7:30 AM".

**Proposed fix.** The minutes are wall-clock minutes, not elapsed ones: work out the day offset and the hour and minute from (now's local minute + minutes) and let Calendar build the date, or format the schedule's own hour and minute.

**Test.** Move NextRunText into JarvisKit: with a New York calendar, that date and minutes = 690 the text contains "7:30" (today "8:30").

**Trace.** core/jarvis-skills/src/schedule.rs:53-69 counts minutes on the wall clock; WorkflowLibrary.swift:189-192 and AppModel.swift:937-939 pass them on; WorkflowsView.swift:168-170 adds them as seconds to the current instant; used at 137-138 and 426-427. 20:00 EST + 690 minutes = 08:30 EDT, while the scheduler compares local hour and minute (07:30 EDT).

## WF-16. With a Buddhist or Japanese system calendar 29 February and 1 March share one schedule slot: the second day's run is skipped

`Shell/Sources/JarvisKit/Workflows/WorkflowLibrary.swift:388`, low

**Scenario.** An iPhone set to the Buddhist calendar (usual in Thailand), a workflow daily at 08:00, 29 February and 1 March 2028.

**What happens.** The dates arrive as 2571-02-29 and 2571-03-01. The day formula is Gregorian and 2571 is no leap year there, so both give the same day number. On 1 March the local slot equals the one that fired the day before, and the run is refused for the whole window. The same with the Japanese calendar (Reiwa 10), in every leap year.

**What should happen.** One run on each day.

**Proposed fix.** LocalTime.init(date:calendar:) (387-400): take the date parts from `Calendar(identifier: .gregorian)` with `calendar.timeZone`.

**Test.** WorkflowTests: LocalTime of 29 February and 1 March 2028 with `Calendar(identifier: .buddhist)` have localDay values that differ by 1 (today 0).

**Trace.** WorkflowLibrary.swift:387-396 passes the calendar's own year to daysFromCivil (411-419); AppModel.swift:933 uses the default calendar `.current`; WorkflowScheduler.swift:153-156 refuses an equal slot. The formula run by hand: daysFromCivil(2571, 2, 29) = daysFromCivil(2571, 3, 1) = 219570; (10, 2, 29) = (10, 3, 1) = -715816; Gregorian 2028: 21243 and 21244.

## Suspicions that turned out to be handled

- Clocks going back would fire a schedule twice: the local slot rule stops it, tested
- A schedule inside the hour skipped in spring would be lost: the window is widened by the skipped minutes, tested
- A relaunch inside the catch-up window would fire again: fired minutes are stored, tested
- A 23:55 schedule checked after midnight: minutes_since_last goes back one day correctly
- Two workflows due at the same minute: the second waits for the next check; it is lost only when the first runs longer than the 15-minute window, which is documented
- A wrong or late event to a workflow run: error, and the run and its clock stay unchanged, tested
- The clock running backwards inside a run: the highest clock value is kept
- The Wait step's sleep and the run's clock could drift apart: both use the continuous clock
- "You said yes" before any question or after a withdrawn one: false
- A blocked, cancelled or interrupted task inside a workflow that continues after failures: always ends the run, tested
- A skill switched off or removed during a run: resolved again when its step starts, tested
- A workflow edited or deleted while it runs: the run holds its own copy, and saving keeps the run counters
- A loose match running without asking: it always needs the owner's choice and cannot outrank an exact match
- "Turn on" matching a skill for "turn off": opposites and negations are refused for loose matches, tested
- "The result mentions ..." reading a failed step's reason: intended and pinned by a test; no safety check depends on it
- "Run again" with an old skill context: only from the full-screen result of that same run
- Cancelling before a question is on screen: the broker's reserved ids cover it
- A task and a workflow at the same time: TaskCenter refuses the second
- A paired device running a skill or workflow with stale or wrong values: checked again by the core at the start, and the refusal goes back to the device
- A paired device stopping somebody else's run: cancel names the task id and touches only that one
- Siri with an unclear match: runs the plain words, by design
- Task text built from a phrase without slots although values were given: the values are in the Details line
- Lock order between the two libraries: always workflows first, then skills
- A new skill named like a damaged entry replaces that entry: pinned by a test
- The schedule record's load problem is not shown on any screen: only for a file that stays unreadable, left to the crash-recovery builder
- A scheduled workflow with a question while Jarvis is in the background posts no notification: left to the background and Shortcuts builders
- Phrases of learned skills cannot leave stale slots through the app: only Written skills can be edited
- Not decidable without a Mac: a workflow or task starting while an editor or choice sheet is open (whether the full-screen cover still appears afterwards)
