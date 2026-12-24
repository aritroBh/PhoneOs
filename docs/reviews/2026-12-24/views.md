# Screens: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| UI-1 | high | Every refresh parses the whole memory once per finished task and per learned flow, on the main thread: the app freezes for seconds, and longer with every week of use | fixed in `c6d4917`, as APP-2 |
| UI-2 | high | A second tap on Stop starts the task again: Run again appears under the finger | fixed in `829eefd` |
| UI-3 | medium | On the controller, Approve answers whatever question is current when the tap lands, so a second question can be approved unread | fixed in b35202c |
| UI-4 | medium | A run that starts while a sheet is open is invisible: no run view, no question, no Stop | in work (workflows), with UI-29 |
| UI-5 | medium | The owner's correction of a heard request is silently replaced by the misheard words after leaving Ask | fixed in `829eefd` |
| UI-6 | medium | A swipe down closes the skill and workflow editors and throws away everything typed | fixed in `829eefd` |
| UI-7 | medium | Try one on Ask offers a finished workflow's name, and a tap runs the name as a plain task | fixed in `829eefd`, as APP-6 |
| UI-8 | medium | Changing the skill of a workflow step keeps the old skill's values out of sight, and the step then always fails | fixed in dea7dee (saving, as WF-10) and `829eefd` (choosing) |
| UI-9 | low | Ask empties the text field before the start is accepted, so the request is lost when nothing starts | fixed in `c3a41f8` (the refused start, as APP-9) and `829eefd` (the closed sheet) |
| UI-10 | low | Start on the heard-request row stays enabled above the 300-character limit and then throws the text away | fixed in `829eefd` |
| UI-11 | low | Tasks of a workflow that was cut off by the app's end appear nowhere in Activity | fixed in `829eefd` |
| UI-12 | low | The run view does not say that a paired device asked, and its Run again turns the device's words into the owner's | fixed in `829eefd`, as APP-11 |
| UI-13 | low | The result card promises 'Saved as a learned flow' for runs that are never learned | fixed in `c3a41f8`, as APP-8 |
| UI-14 | low | A workflow that starts while a finished run's result is still open is shown as a plain run with New task and Run again | fixed in dea7dee, as WF-1 |
| UI-15 | low | The workflow's yes/no sheet has one fixed height and no scrolling: a long question hides its beginning and then its buttons | fixed in `829eefd` |
| UI-16 | low | Run now on a skill's page does nothing and says nothing when the start is refused | fixed in `829eefd` |
| UI-17 | low | After Forget on the controller screen the list of phones on this Wi-Fi stays empty until the screen is opened again | fixed in b35202c |
| UI-18 | low | An unused pairing code that ran out is reported as Done when another device is already paired | fixed in b35202c |
| UI-19 | low | The connection tiles keep saying Connected about the old server after the runner kind or a URL was changed | fixed in `829eefd` |

## UI-1. Every refresh parses the whole memory once per finished task and per learned flow, on the main thread: the app freezes for seconds, and longer with every week of use

`Shell/App/Jarvis/AppModel.swift:826`, high

**Scenario.** 1. After some weeks of use memory.json holds 50 learned flows and 100 log entries (154 KB), and history.json holds 80 successful tasks with different words. 2. The owner opens the app, or a task or workflow ends, or the owner opens Activity or pulls it down. Each of these calls AppModel.refresh(). 3. refresh() ends in refreshPromotable(). For each of the 80 records it calls SkillLibrary.learnedFlowID, which makes a new scratch store and promotes all 50 flows into it. Every promote parses the full memory JSON again: 4,000 parses in a row on the main actor.

**What happens.** Measured with the core in release mode on this shared machine (3 records timed, total extrapolated): 20 flows and 30 records 0.7 s; 50 and 80 15.5 s; 100 and 120 51.7 s; at the caps (200 and 200) 348 s. A phone core may be a few times faster (not measured), which still means seconds. During that time the app takes no touch: no Stop, no approval, no scrolling. It happens at every launch, grows with use, and no button in the app clears history or learned flows.

**What should happen.** Opening the app or Activity never blocks on this. The work grows with the number of flows, not flows times tasks, and does not run on the main thread.

**Proposed fix.** Shell/Sources/JarvisKit/Skills/SkillLibrary.swift:413: take all texts at once (learnedFlowIDs(forTasks:memoryJSON:flowIDs:)) with one scratch store, promote each open flow once, then match every distinct text against it, so a text without a flow is also looked up only once. Call it from refreshPromotable off the main actor and publish the result. Better still is one core call that parses the memory once.

**Test.** JarvisKit test with 50 flows and 80 distinct tasks that counts the promoteFlow calls of one refresh: at most 50, today 4,000. (Count, do not time.)

**Trace.** refresh() AppModel.swift:1325-1333 is called from JarvisApp.swift:103 (launch), AppModel.swift:733 (task ended), 741 (workflow ended) and ActivityView.swift:125-126 (screen shown, pulled). refreshPromotable is 822-832: loop at 826, lookup at 827; only texts that have a flow are remembered. learnedFlowID SkillLibrary.swift:413-423: new JarvisSkills, then promoteFlow(memoryJson:) for each flow id. core/jarvis-ffi/src/skills.rs:224-243: MemoryStore::from_json on the full text in every promote_flow. AppModel is @MainActor (72-73) and learnedFlowID is synchronous. Caps: history 200 (TaskHistory.swift:137), flows 200 (core/jarvis-memory/src/store.rs:16). The result is used only at ActivityView.swift:80 and AppModel.swift:805. Output of my timing test in the scratch copy: 'flows 20 log 40 memory 49 KB: one history record 23.2 ms, 30 records 0.7 s'; 'flows 50 log 100 memory 154 KB: one history record 194 ms, 80 records 15.5 s'; 'flows 100 ... 430 ms, 120 records 51.7 s'; 'flows 200 ... 1.74 s, 200 records 348.0 s'.

## UI-2. A second tap on Stop starts the task again: Run again appears under the finger

`Shell/App/Jarvis/Views/RunView.swift:116`, high

**Scenario.** 1. A task runs; Stop is one full-width button at the bottom. 2. The owner taps its right half and taps again a quarter of a second later, or taps Stop just as the task ends by itself. 3. The first tap cancels the session. The result arrives almost at once, and the same place now holds two buttons: New task on the left half, Run again on the right half. 4. The second tap lands on Run again.

**What happens.** The task that was just stopped, or had just finished (for example by sending a message), starts again from the beginning as a new run. The approval rules still apply, but everything that needs no question is done again.

**What should happen.** A repeated tap on Stop never starts anything.

**Proposed fix.** RunView.controls, line 101 ff.: keep both buttons disabled for about 0.7 s after the result appears (a @State flag set by .task(id: live.result != nil) after a short sleep), or move Run again out of Stop's place, for example into the result card. The UI test that taps run.newTask (JarvisUITests/ControllerUITests.swift:171) must then wait until it is enabled.

**Test.** UI test: start a task that stays at an approval, close the question, tap the right half of run.stop twice 0.2 s apart. run.status must read Stopped and stay, with no new run. No test touches run.stop or run.runAgain today.

**Trace.** RunView.swift:89-100 (Stop) and 112-124 (the two buttons) are the same container at the same place. stop() AppModel.swift:633-639 -> center.cancelSession -> SessionDriver.cancel (SessionDriver.swift:172-175, IO in flight is abandoned) -> .finished sets live.result (LiveRun.swift:190-192) -> controls switches. Run again: dismissRun() AppModel.swift:642-648, runAgain 539-541, startRun 569-579 -> center.start(origin: .owner). The only guard is that the centre is still busy, which holds just until the finished session is recorded. Traced by reading; the UI cannot be run on Linux.

## UI-3. On the controller, Approve answers whatever question is current when the tap lands, so a second question can be approved unread

`Shell/App/Jarvis/Views/ControllerView.swift:509`, medium

**Scenario.** 1. Device B controls phone A and is allowed to approve. It starts a task that sends a message. 2. Phone A asks the first-use question (request 7), and B shows the card. 3. The owner double-taps Approve on B. The first tap approves 7. 4. The core answers that approval directly with the risk question of the same action (request 8, send a message), with no IO in between. One network round trip later the card on B shows request 8 in the same place. 5. The second tap lands on the new card's Approve.

**What happens.** Request 8 is approved from B without having been read, and the message goes out. The same happens when 7 was answered on phone A just before the tap on B and 8 took its place. Payments, purchases, credentials, account changes, deletions and unverified controls can never be approved from a device and are not affected; messages, public posts, calls and system settings are.

**What should happen.** A tap answers only the question the owner could read when they tapped.

**Proposed fix.** ControllerView.swift:42: give the card .id(question.requestId), and in QuestionCard keep both buttons disabled for about 0.7 s after the card appears. Passing the id alone does not stop the double tap, because the redrawn card already holds the new id. Also pass question.requestId to RemoteControllerModel.answer (RemoteControllerModel.swift:555) and refuse it when it is not the current one, for a question replaced between drawing and tap.

**Test.** RemoteControllerModelTests: with two questions in a row, an answer carrying the first id after the second arrived throws and the phone's prompt stays pending. UI test: two taps on controller.approve 0.2 s apart on a task with a first use and a risk; the phone's second question must still be open.

**Trace.** The closures at ControllerView.swift:506 and 509 call controllerAnswer(approved:) (AppModel.swift:1101) -> RemoteControllerModel.swift:555-562, which sends state.question.requestId as it is now. .confirmPending (963-968) replaces the question in place. Core: on_confirm approved with a follow-up request calls ask_confirm at once (core/jarvis-agent/src/session.rs:1423-1433; the pair is built at 3297-3319). The phone accepts it: hub.rs:2424-2466 checks the id, which is the new valid one, and RemoteControlService.swift:764-787 finds that prompt on screen. RemoteControllerModelTests answers one question only; ControllerBreakitTests tests a stale id only with a hand-made message. The phone's own sheet is bound to the prompt id and is safe.

## UI-4. A run that starts while a sheet is open is invisible: no run view, no question, no Stop

`Shell/App/Jarvis/JarvisApp.swift:66`, medium

**Scenario.** 1. The owner writes a new skill or workflow in the editor sheet (the pairing sheet, the skill chooser and the Save as a skill alert behave the same). 2. A schedule becomes due (checked every 20 s), or a paired device, Siri or Hey Jarvis starts a run. 3. Jarvis opens another app and then needs an approval. 4. The owner comes back to Jarvis.

**What happens.** The editor is still there and nothing else shows. The run cover cannot be presented over a sheet, and the root question sheet is switched off because a run is on. The approval waits up to 10 minutes and then counts as declined; a workflow's yes/no question waits with no limit. There is no Stop on screen. Only closing the sheet, which loses the draft, brings up the run and its question.

**What should happen.** A running task, its question and Stop can be reached from every screen, without losing a draft.

**Proposed fix.** Put .ownerPrompts(active: model.showingRun || model.showingWorkflowRun) and a small 'Jarvis is working' bar with Stop on the content of those sheets (WorkflowEditorView, SkillEditorView, PairingSheet, SkillChoiceSheet). At the least, do not let a schedule start while a sheet is open.

**Test.** UI test: open the workflow editor (workflow.edit.name on screen), let the in-process QA device start a task that asks. The question (confirm.title) and a Stop must appear, and the typed name must still be there afterwards.

**Trace.** Covers on the root: JarvisApp.swift:66-79. Root questions are active only without a run: line 80. The editors are sheets inside the tabs: SkillsView.swift:100-107 and 368-375, WorkflowsView.swift:65-72 and 389-396. A start sets showingRun (AppModel.swift:714) or showingWorkflowRun (738). RunView's own prompts (RunView.swift:85) and the workflow run view's (WorkflowsView.swift:882) are not mounted. The code itself says that a cover cannot start while a sheet is up or leaving (JarvisApp.swift:57-59, 110-112). Schedules: AppModel.swift:922-934 with no check for an open sheet. Waiting: DriverConfiguration.swift:74 (600 s), SessionDriver.swift:376-393 (no answer is a decline), WorkflowRunner.swift:204-213 (no limit). Traced by reading, not run.

## UI-5. The owner's correction of a heard request is silently replaced by the misheard words after leaving Ask

`Shell/App/Jarvis/Views/AskView.swift:424`, medium

**Scenario.** 1. Push to talk; Jarvis hears 'Tell Anna I land at five'. 2. The owner corrects the field to 'at nine'. 3. They open Activity from the header, or tap another tab, and come back. 4. They tap Start.

**What happens.** Coming back runs .onAppear again, which sets the field to the original transcript: it says 'five' again, with no sign that the correction is gone. Start then runs the misheard words as the owner's own words (origin Phone), so typing them is not asked about for being someone else's words.

**What should happen.** The corrected text stays until Start or Discard, or until a new transcript arrives.

**Proposed fix.** VoiceTranscriptRow: remember which transcript the text came from (@State private var shown: VoiceService.Transcript?) and set text in onAppear and onChange only when transcript differs from shown.

**Test.** UI test with the scripted long transcript: edit voice.transcript.text, switch to Skills and back; the field must hold the edited text. VoiceUITests never leaves the tab.

**Trace.** Line 424 .onAppear { text = transcript.text }, line 425 .onChange(of: transcript). The row is mounted at 101-105 while the core waits for the confirmation; Activity is pushed at 119 and 37. The @State text lives on, but onAppear runs again when the tab is selected again or the pushed screen is popped; the app relies on that itself at SkillsView.swift:98 and WorkflowsView.swift:64. The core stays in Confirming (core/jarvis-voice/src/session.rs: left only by Start, Discard, a new push to talk or a stop word). Start: line 409 -> AppModel.swift:606 -> on_confirmed session.rs:671-693 -> TaskOrigin::Phone.

## UI-6. A swipe down closes the skill and workflow editors and throws away everything typed

`Shell/App/Jarvis/Views/WorkflowsView.swift:630`, medium

**Scenario.** 1. The owner taps New workflow, types a name and adds five steps with their texts. 2. The keyboard covers a new step, so they drag the form down to put it away (the way the code provides). The form is already at its top. 3. The drag moves the sheet instead and closes it. The skill editor behaves the same, with its long guidance text.

**What happens.** The editor closes without a question and the draft is gone. Opening the editor again starts empty, or with the last saved version.

**What should happen.** An editor with unsaved changes does not close on a swipe. Cancel and Save are there for that.

**Proposed fix.** Add .interactiveDismissDisabled(draft != initial) to WorkflowEditorView (line 630) and to SkillEditorView (Shell/App/Jarvis/Views/SkillsView.swift:749), and keep the initial draft in the view. Both draft types are Equatable.

**Test.** UI test: open the editor, type a name, swipe the sheet down. The editor and the name must still be there. Today the sheet is gone.

**Trace.** The draft is only @State (WorkflowsView.swift:545, SkillsView.swift:605). The sheets at WorkflowsView.swift:65-72 and 389-396 and SkillsView.swift:100-107 and 368-375 set editing = nil on dismissal. interactiveDismissDisabled occurs nowhere in Shell/App (searched). The comment at WorkflowsView.swift:613-615 describes dragging the form down as the way to put the keyboard away.

## UI-7. Try one on Ask offers a finished workflow's name, and a tap runs the name as a plain task

`Shell/App/Jarvis/Views/AskView.swift:16`, medium

**Scenario.** 1. The owner has a workflow 'Evening commute' (schedule or Run now) and it runs. 2. On Ask, Try one now lists 'Evening commute'. 3. The owner taps it to run the workflow again.

**What happens.** The workflow does not run. The words 'Evening commute' go to the model as a free task, and it acts on the phone on its own reading of them. The list also offers, unmarked, the words of paired devices and of tasks heard by voice; a tap starts them as the owner's own words.

**What should happen.** A workflow entry is either not offered or starts that workflow. Words that were not the owner's are not offered as theirs.

**Proposed fix.** AskView.suggestions: skip records with isWorkflow == true, isWorkflowSession, requestedBy != nil or heardByVoice == true, similar to the filter at AppModel.swift:826.

**Test.** Move the choice into JarvisKit; a history with a workflow entry, a remote task and a voice task must yield none of the three.

**Trace.** A workflow's entry carries task: name (TaskHistory.swift:101-108). suggestions takes every record (AskView.swift:13-21). The tap at 128-129 -> start -> ask (AppModel.swift:534-536, 435-446) -> workflows.resolve -> core resolve_utterance (core/jarvis-skills/src/utterance.rs:46-70) matches workflows only by a phrase trigger (workflow_store.rs match_phrase), not by name -> NoMatch -> startRun(text, origin .owner). In playground mode the list is fixed, so no UI test sees this.

## UI-8. Changing the skill of a workflow step keeps the old skill's values out of sight, and the step then always fails

`Shell/App/Jarvis/Views/WorkflowsView.swift:829`, medium

**Scenario.** 1. A workflow step runs the skill 'Text someone' with who = Sam. 2. The owner edits the step and picks another skill, 'Leaving work', which has no parameters. 3. Save is accepted. 4. The workflow runs. The same happens when a parameter of the step's skill was renamed or removed later.

**What happens.** The step still carries who = Sam. The editor warns that the new skill has no parameter 'who', but shows no field for it, so nothing can be cleared there. When the workflow runs, the step fails every time, and with 'Stop' the run ends there. The only ways out are to go back to the first skill and empty its fields, or to delete the step.

**What should happen.** Choosing a skill leaves only the values that skill has, and the step works.

**Proposed fix.** Line 829: when a skill is chosen keep only its own values: step.wrappedValue.args = step.wrappedValue.args.filter { arg in skill.params.contains { $0.name == arg.key } }. Do the same when an editor opens on a skill whose parameters have changed.

**Test.** JarvisKit: a StepDraft with args [who: Sam] switched to a skill without parameters must give .runSkill with empty args and no warning from WorkflowLibrary.warnings(for:).

**Trace.** Line 829 sets only skillId; the fields at 833-842 are drawn only for the chosen skill's params. StepDraft.core (Shell/Sources/JarvisKit/Workflows/WorkflowDraft.swift:250-254) sends every non-blank arg. Saving gives only a warning (core/jarvis-skills/src/workflow_store.rs:167-187). At run time skill.context fails with UndeclaredArg (skill.rs:392-418, called at run.rs:587), and the module docs in run.rs state that this fails the step. If the kept and new values are more than 8, Save itself is refused (workflow.rs:385).

## UI-9. Ask empties the text field before the start is accepted, so the request is lost when nothing starts

`Shell/App/Jarvis/Views/AskView.swift:202`, low

**Scenario.** Three ways: a) The owner types a long request that fits a skill with missing values and swipes the values sheet away or taps Cancel. b) The rules file is damaged, so the start is refused. c) A run holds the phone while Ask is visible (see the finding about covers) and the owner presses Return on the keyboard.

**What happens.** The field is already empty, nothing runs, and the request must be typed again. In case c there is not even a message, because ask returns silently.

**What should happen.** The text leaves the field only when something has started.

**Proposed fix.** AppModel.ask returns whether something started or a chooser opened; AskView.send clears the field only then, as ControllerView.send (lines 349-355) does. When the chooser is cancelled, put its task text back into the field.

**Test.** UI test: type a request that opens the values sheet, tap skill.args.cancel; ask.composer must still hold the request.

**Trace.** send() 198-204: text = "" at 202, model.ask at 203. ask() returns without a word when busy (AppModel.swift:437). A refused start only sets setupError (574-577). Cancel sets skillChoice = nil (AskView.swift:350), and skillSheetDismissed does nothing without a pending start (AppModel.swift:495-496). The field is never disabled (155-164), only the send button is (187).

## UI-10. Start on the heard-request row stays enabled above the 300-character limit and then throws the text away

`Shell/App/Jarvis/Views/AskView.swift:411`, low

**Scenario.** 1. Push to talk gives a transcript of 250 characters. 2. The owner adds a sentence; the row says '310 of 300 characters'. 3. Start is still enabled and they tap it.

**What happens.** The core refuses the request, clears the row and says 'That was too long.' The whole edited text is gone.

**What should happen.** Start is disabled above the limit and the text stays, so it can be shortened.

**Proposed fix.** Line 411: also disable when text.unicodeScalars.count > Self.maxChars, and use the same count at 399-402, because the core counts scalars and Swift's count counts graphemes.

**Test.** UI test with the scripted transcript: extend the text past 300 characters; voice.transcript.start must be disabled and the text unchanged.

**Trace.** The count only changes colour (399-404); Start's condition at 411 does not look at it. confirmVoiceTranscript (AppModel.swift:606) -> on_confirmed (core/jarvis-voice/src/session.rs:685-686) -> end_exchange(TOO_LONG) (759-773) -> ClearTranscript -> the row goes away.

## UI-11. Tasks of a workflow that was cut off by the app's end appear nowhere in Activity

`Shell/App/Jarvis/Views/ActivityView.swift:16`, low

**Scenario.** 1. A workflow runs: step 1 sends 'On my way' to Anna and succeeds, step 2 waits 20 minutes. 2. Jarvis is ended during the wait (iOS ends it in the background, the owner swipes it away, it crashes). 3. The owner opens Jarvis and looks at Activity.

**What happens.** Nothing of that run is listed, not even the message that was sent, although its record is in history.json. The workflow's own page does not show a last run either.

**What should happen.** What Jarvis did is listed. A session whose workflow entry is missing is shown on its own.

**Proposed fix.** ActivityView.days: hide a workflow session only when the history holds the entry of its run (a record with isWorkflow == true and id == workflowRunId); otherwise list it like a task.

**Test.** Move the grouping into JarvisKit; a history with one session record (workflowRunId r1) and no entry r1 must give one row, today none.

**Trace.** Each session is recorded when it ends (JarvisCoordinator.swift:386) with workflowRunId set (TaskHistory.swift:95). The run's entry is written only in WorkflowRunner.finish (WorkflowRunner.swift:260-266), after the last step. isWorkflowSession is true for any such session (TaskHistory.swift:119), ActivityView.swift:16 filters them all out, and they are listed only under an entry (84-88). Nothing at launch repairs an open run (searched for workflowRunId and TaskHistoryStore). The log inside the memory is not shown anywhere.

## UI-12. The run view does not say that a paired device asked, and its Run again turns the device's words into the owner's

`Shell/App/Jarvis/Views/RunView.swift:103`, low

**Scenario.** 1. A paired iPad starts 'Write to Tom: the code is 4711'. 2. The run view comes up on the phone and shows the text with no sign of who asked. 3. The task ends, and the owner taps Run again.

**What happens.** The same words now run as the owner's own (origin Phone): typing them is no longer asked about, and the run teaches a learned flow. For a task heard by voice the view warns about exactly this; for a device it says nothing.

**What should happen.** The run view names the device, as the workflow run view and Activity do, and says beside Run again that the words become the owner's, or keeps the strict origin.

**Proposed fix.** Add requestedBy to LiveRun, set from session.origin.remoteDeviceName at AppModel.swift:711; show 'From <name>' under the title and a mark like voiceMark above the buttons.

**Test.** LiveRun built for a session with a remote origin has a mark that names the device; today only heardByVoice has one (LiveRun.swift:92-94).

**Trace.** Marks exist only for voice (RunView.swift:42-54, 103-111). LiveRun is built with heardByVoice only (AppModel.swift:711-712). WorkflowsView.swift:890-892 and ActivityView.swift:158-161 do name the device. Run again -> AppModel.swift:539-541 -> startRun(origin: .owner). Only Phone counts as the owner's words (core/jarvis-proto/src/task.rs:34-38), and flows are learned only then (core/jarvis-agent/src/session.rs:5262-5280). ARCHITECTURE.md:696 names the open decision for voice only, and the test runAgainOnAVoiceTasksResultIsTheOwners covers voice only.

## UI-13. The result card promises 'Saved as a learned flow' for runs that are never learned

`Shell/App/Jarvis/Views/RunView.swift:253`, low

**Scenario.** 1. A paired device or Hey Jarvis starts a task, or the owner's task calls a tool, asks the owner something or taps a coordinate. 2. It succeeds with at least one model call.

**What happens.** The card says 'Saved as a learned flow. Next run skips the model and still asks you at the same step.' Nothing was saved, and the next run uses the model again.

**What should happen.** The line appears only when the core really kept a flow.

**Proposed fix.** Let the core say whether it kept a flow (a flag in the finish effect, passed on in RunResult) and show the line only then, instead of success && result.modelCalls > 0.

**Test.** A successful remote task and a successful task with a tool call: the card must not contain 'Saved as a learned flow'.

**Trace.** Condition at RunView.swift:253. The core keeps a flow only for the owner's words, without an uncertain lock, and when the recorder has one (core/jarvis-agent/src/session.rs:5262-5281). The recorder gives none for tool calls, questions to the owner, coordinate taps or a run without steps (core/jarvis-memory/src/recorder.rs:119-133, 223-241).

## UI-14. A workflow that starts while a finished run's result is still open is shown as a plain run with New task and Run again

`Shell/App/Jarvis/AppModel.swift:738`, low

**Scenario.** 1. A task ends and the owner leaves its result on screen. 2. A scheduled workflow starts. 3. Its first session ends and the workflow waits or asks.

**What happens.** The old run view stays. It first shows an empty title, then the workflow's session, then 'New task' and 'Run again' while the workflow is still running. The step chain and Stop workflow are not visible until New task is tapped.

**What should happen.** The workflow's own view comes up, with its steps and Stop workflow.

**Proposed fix.** In .workflowStarted leave the finished run view first (showingRun = false) and show the workflow view from that cover's onDismiss, because one cover cannot start while another is still leaving.

**Test.** UI test: finish a task, stay on the result, start a workflow from the QA device; workflow.run.title and workflow.run.stop must appear.

**Trace.** AppModel.swift:734-738 resets live and sets showingWorkflowRun but leaves showingRun true. The workflow cover's condition is showingWorkflowRun && !showingRun (JarvisApp.swift:73). RunView then shows the workflow's sessions, because live is set for every session (AppModel.swift:711), and switches to the two buttons at each session's end (RunView.swift:89, 112-124).

## UI-15. The workflow's yes/no sheet has one fixed height and no scrolling: a long question hides its beginning and then its buttons

`Shell/App/Jarvis/Views/OwnerSheets.swift:279`, low

**Scenario.** 1. The owner writes an Ask you step of 450 characters (the core allows 500). 2. The workflow reaches it.

**What happens.** The sheet has only the .medium height. By my estimate (font sizes, not measured), above about 190 to 240 characters the question's beginning is cut off, and above about 370 to 460 the No and Yes buttons are outside the sheet. Swiping the sheet away means No, so this workflow can never get a yes.

**What should happen.** The whole question can be read and both buttons are always reachable.

**Proposed fix.** YesNoSheet: put the question into a ScrollView between the chip and the buttons, and offer [.medium, .large]. The chooser's title at AskView.swift:255-258 has the same problem with a long request.

**Test.** UI test with a 500-character question: yesno.yes exists and is hittable.

**Trace.** OwnerSheets.swift:259-279: a VStack with .fixedSize text at the 26 pt question font, no scroll view, .presentationDetents([.medium]). The core's limit is 500 characters (core/jarvis-skills/src/workflow.rs:24). A swipe is answered with no (AppModel.swift:755-759).

## UI-16. Run now on a skill's page does nothing and says nothing when the start is refused

`Shell/App/Jarvis/Views/SkillsView.swift:494`, low

**Scenario.** 1. The settings file with the owner's rules cannot be used (damaged, still to be reviewed). 2. The owner opens Skills, a skill, and taps Run now; the button is enabled.

**What happens.** Nothing happens and no text appears. The reason stands only on Ask and Workflows.

**What should happen.** The reason appears under the switches on this page, like the page's other errors.

**Proposed fix.** AppModel.runNow (AppModel.swift:531): return submitArguments(...) ?? setupError. The start runs synchronously there and resets setupError first.

**Test.** With an unusable settings file, runNow of a skill without parameters returns the refusal text, today nil.

**Trace.** SkillsView.swift:494 shows only what runNow returns. runNow -> submitArguments returns nil (AppModel.swift:517-518) -> finishChoice -> startRun puts the refusal into setupError (574-577). setupError is shown only at AskView.swift:76-86 and WorkflowsView.swift:46-48. The button is disabled only for a disabled skill or a running task (503).

## UI-17. After Forget on the controller screen the list of phones on this Wi-Fi stays empty until the screen is opened again

`Shell/App/Jarvis/Views/ControllerView.swift:61`, low

**Scenario.** 1. The device is paired with a phone. 2. On Control another phone the owner taps Forget and confirms, to pair again. 3. The pairing card appears.

**What happens.** The 'On this Wi-Fi' list never appears, although the phone advertises itself. The owner has to type address and port, or leave the screen and come back.

**What should happen.** The search for phones starts as soon as the pairing card is shown.

**Proposed fix.** Line 61-63: in onChange(of: state.isPaired) also start the search again when paired becomes false (outside playground mode).

**Test.** Give the view a browser protocol; after isPaired goes from true to false, start() must have been called.

**Trace.** browser.start() is called only in onAppear and only when not paired (55-59). Pairing stops it, and stop() empties names (RemoteControllerAdapters.swift:176-180). Forget (65) -> forget() sets a new state with isPaired false (RemoteControllerModel.swift:510-523). onChange handles only paired == true (61-63).

## UI-18. An unused pairing code that ran out is reported as Done when another device is already paired

`Shell/App/Jarvis/Views/RemoteControlView.swift:420`, low

**Scenario.** 1. A Mac is paired. 2. The owner opens Pair a device for an iPad and lets the five minutes pass, or removes the waiting iPad in the sheet.

**What happens.** The sheet says 'Done. The code no longer works.' although nothing new was paired.

**What should happen.** 'The code expired.' (or that the device was removed). 'Done' only after a new device was confirmed.

**Proposed fix.** PairingSheet: remember the ids of model.remoteDevices when the sheet opens, and say Done only when an id is there that was not there before.

**Test.** UI test or a small JarvisKit function: one paired device, an expired offer, nothing pending; the text must be 'The code expired.' No test uses remote.pair.ended.

**Trace.** Line 420 decides by model.remoteDevices.isEmpty alone. That branch is reached when the offer is gone or out of time and nothing is pending (405-419). remoteDevices holds all paired devices (AppModel.swift:951).

## UI-19. The connection tiles keep saying Connected about the old server after the runner kind or a URL was changed

`Shell/App/Jarvis/Views/AppsView.swift:94`, low

**Scenario.** 1. At launch the text runner and the model answer; both tiles say Connected. 2. Under Endpoints the owner switches to the Jarvis runner, or types another model URL with a mistake in it.

**What happens.** The tiles still say Connected with the old server's details, although the new one was never asked. The mistake shows only when the next task fails.

**What should happen.** After such a change the tile says Not checked, or checks again.

**Proposed fix.** Where the settings are saved (AppModel.settings didSet): when runnerKind or runnerBaseURL changed set runnerStatus = .unknown; when modelBaseURL or modelName changed set modelStatus = .unknown.

**Test.** Set runnerStatus to reachable, change settings.runnerKind; the status must be .unknown.

**Trace.** The pickers and fields at AppsView.swift:94-102 write model.settings directly. runnerStatus and modelStatus are written only in checkConnections (AppModel.swift:1335-1358, searched), which runs at launch (JarvisApp.swift:105) and on Check again (AppsView.swift:56).

## Suspicions that turned out to be handled

- Double tap on Approve or Decline on the phone, or an answer to a question that was replaced: bound to the prompt id (HumanPromptBroker.swift:230-251).
- Prompt changes that arrive out of order: the mirror always reads the broker's current prompt (AppModel.swift:200-205).
- Double tap on a suggestion on Ask: the centre is busy synchronously after the first start.
- The element line on the approval sheet showing an earlier step: a session never goes from the model back to a replay (session.rs:1096, 3073), and a new prompt clears the chosen element (LiveRun.swift:120-125).
- The editor sheets rebuilding while the owner types: the sheet item's id is stable (draft id or 'new').
- Rows removed in the phrase and step editors being read once more: guarded; moving steps keeps their identity.
- Chooser followed by the values sheet: the second replaces the first, and onDismiss without a pending start does nothing; the chosen run starts only after the sheet is gone.
- 'Save as a skill' reading its record after the alert closed: the action runs before the dismissal.
- Add as Guarded overwriting a Denied app: an app that is already listed is left as it is (AppModel.swift:1370).
- Long approval question: at most 480 characters, fits at the large height (estimate); the model's question is cut to 300.
- Long task text on the run view: the title truncates, Stop stays visible.
- The real screen in the app switcher: not drawn while the app is not active, in the Live view and on the approval sheet.
- Real-screen frames of a workflow run or an unwatched run: dropped when the run ends.
- The enlarged approval picture staying up after the question is gone: it belongs to the sheet and goes with it.
- Away mode when a run or workflow starts, and after Control Centre: left, or restored and dimmed again.
- Late speech results after the end of listening: dropped by id.
- A push-to-talk transcript that is itself too long: refused by the core before a row is shown.
- Pair a device tapped twice: the second offer replaces the first and the sheet reads the live one.
- Two permission switches of a device in quick succession: the model refreshes in between.
- Pair tapped twice on the controller screen: the button is disabled while pairing.
- The controller's question after a lost connection: it goes with the connection; categories that can never be approved remotely get no Approve button.
- Editing a workflow losing its run count and last outcome: kept by the core's update.
- Landscape layouts: the app is portrait only.
