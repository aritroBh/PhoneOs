# Screens: second reader, 2026-12-24

Somebody who did not write `views.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `views.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| UI-20 | high | The owner is locked in the run view: a workflow that starts no task runs while an old result is open; only ending the app helps | fixed in dea7dee, as WF-1 |
| UI-21 | medium | Renaming or removing a {slot} in a skill's phrase keeps the old one as a required value for good | fixed in dea7dee, as WF-5 |
| UI-22 | low | A rule that could not be saved is reported only on Ask and Workflows; on Control and Apps the switch looks set | fixed in `8ee18aa` |
| UI-23 | low | The approval sheet opens at half height without scrolling: a long question pushes both buttons out of sight | fixed in `2cd9537` |
| UI-24 | low | The controller empties its field before the phone has accepted the task; a refusal loses the text | fixed in 7ecc22f, as REM-18 (the composer 20d1b5a) |
| UI-25 | low | A heard and corrected request is lost when its start is refused because the rules cannot be used | fixed in `b19667b4`, as APP-13 |
| UI-26 | low | The switch in the workflow list hides that turning a workflow off failed | fixed in `8ee18aa` |
| UI-27 | low | An app set to Denied later stays in a skill without being shown, so it cannot be removed there | fixed in `8ee18aa` |
| UI-28 | medium | Approve comes up exactly under a finger that is about to tap Stop (depends on how iOS treats the touch) | fixed in `829eefd` |
| UI-29 | medium | A run that starts from outside while a workflow's end or the Away screen is up changes two covers at once and may stay invisible (depends on iOS) | fixed in dea7dee (a workflow's end) and 4a3b39c (the Away screen) |
| UI-30 | low | A second tap on Save stores a new skill or workflow twice; a second tap in the chooser starts the run under the leaving sheet (depends on iOS) | fixed in `8ee18aa` |

**UI-20.** HIGH, traced and tested: Shell/App/Jarvis/AppModel.swift:734-741 with Views/RunView.swift:89-100 and JarvisApp.swift:66-79: the owner is locked in the run view. 1. A task has ended and its result is still open (showingRun stays true, the normal state when the owner just leaves the app). 2. A workflow that starts no session runs, by schedule, Siri/Shortcuts or from a paired device: one Notify step, an 'Ask you' step answered No, a Wait as first step that the owner stops, or a skill step that fails before its session (finding 8). 3. .workflowStarted sets live = LiveRun() (result nil) and leaves showingRun true; .workflowFinished does not touch live. 4. RunView shows an empty title and only Stop, because live.result == nil. Stop does nothing (stop() 633-639: no workflow, no session). showingRun becomes false only in dismissRun (644), which only New task and Run again call, and a full-screen cover cannot be swiped away. Only ending the app, or another run started from outside, gets the owner out. My Rust test shows that a workflow with only a Notify step is valid and never asks for a session. Fix: as for finding 14 (one cover, showingRun = false on .workflowStarted), and in RunView show Stop only while model.isRunning, otherwise always New task.

**UI-21.** MEDIUM, traced and tested: Shell/Sources/JarvisKit/Skills/SkillLibrary.swift:302-305: renaming or removing a {slot} in a skill's phrase keeps the old one as a required parameter for good. 1. The owner changes 'text {who} goodnight' to 'text {contact} goodnight' and saves. 2. 'text Mom goodnight' now matches with 'who' missing: every use on Ask and every Run now asks for a value that nothing uses. In a workflow the step fails ('the skill "goodnight" needs who.'), and Siri runs the words without the skill (AppModel.swift:550-558). The editor (SkillsView.swift:617-750) shows no parameters, so only deleting the skill helps; after 8 such names Save is refused. SkillTests.swift:55 pins only that the parameter is kept. Fix: drop a parameter (or make it optional) whose slot was in the old phrases and is in none of the new ones, and adjust that test.

**UI-22.** LOW, traced: Shell/App/Jarvis/AppModel.swift:78-89: a rule that could not be saved is reported only on Ask and Workflows. 1. The storage is full, or the rules file cannot be read yet. 2. On Control the owner turns on 'Never do: Paying', or on Apps sets an app to Denied. 3. The save throws; the text goes into setupError, which only AskView.swift:76 and WorkflowsView.swift:46 show and which the next start clears (438, 570, 587, 882). The switch looks set, and after the next launch (or once the file can be read) the old rule is back without a word. Fix: a separate 'not saved' state shown on Control and Apps until a save worked, and another attempt when the app becomes active.

**UI-23.** LOW, estimated from the sizes in Theme.swift, not measured: Shell/App/Jarvis/Views/OwnerSheets.swift:52-127 (relative of finding 15): the approval sheet opens at half height without scrolling. The comment at 9-10 says Decline and Approve stay where they are; that holds only as long as the picture can give way. On an 852 pt phone about 70 pt are left for the question. The core's own example payment question (240 characters, five rows, core/jarvis-safety/tests/fixtures/thirteenth_questions.txt:14) needs about 210 pt, so about half of each button is below the edge; from about 260 pt (a longer message plus a 'Read earlier' row) both buttons are out of sight and the chip and title are cut at the top. Dragging the sheet up shows everything. The UI tests use only the short first-use question. Fix: open at .large when the question does not fit, and pin the buttons below a ScrollView.

**UI-24.** LOW, traced: Shell/App/Jarvis/Views/ControllerView.swift:349-355 (relative of finding 9): the controller empties its field as soon as the request was sent. When the phone then refuses it (another task just started there, or the text is over 2,000 characters: core/jarvis-remote/src/hub.rs:2313-2323), only a refusal line appears (RemoteControllerModel.swift:984-991) and the text is gone. Fix: clear the field on .taskStarted, or put the text back on a refusal.

**UI-25.** LOW, traced: core/jarvis-voice/src/session.rs:941-951 with Shell/Sources/JarvisKit/Voice/VoiceService.swift:453-458 (relative of findings 9 and 10): when Start on the heard-request row is refused because the owner's rules cannot be used, the core goes to Idle and the row disappears, so the corrected words are lost although nothing ran. Fix: on StartRefused go back to Confirming with the text, or put it into Ask's field.

**UI-26.** LOW, traced: Shell/App/Jarvis/Views/WorkflowsView.swift:151: the on/off switch in the workflow list throws the error away (_ = model.setWorkflowEnabled). When saving is refused the switch springs back without a word, so an owner who wanted to turn off a scheduled workflow is not told that it is still on; the workflow's own page shows the error. Fix: show the returned text in the list, as the page does.

**UI-27.** LOW, traced: Shell/App/Jarvis/AppModel.swift:1181 with Views/SkillsView.swift:697 (relative of finding 8, a value kept out of sight): the skill editor lists only apps whose screen is open. An app that the owner later sets to Denied stays in the skill but is not in the list, so it can be neither seen nor removed there. Fix: also list the apps the draft already names, marked as denied.

**UI-28.** PLAUSIBLE, depends on how iOS treats a touch while a sheet comes in: Shell/App/Jarvis/Views/OwnerSheets.swift:104-111 over RunView.swift:89-100 (relative of findings 2 and 3): Approve comes up exactly over the right half of Stop (both 52 pt high, 12 pt above the same edge), and nothing on the sheet waits. 1. The owner sees something wrong, goes back to Jarvis and taps Stop at the lower right. 2. The question arrives at that moment and the sheet comes up. 3. The tap lands on Approve and approves, unread, what they wanted to stop. Yes in YesNoSheet (271-273) lies over 'Stop workflow' in the same way. Fix: keep Approve and Yes disabled for about 0.5 to 0.7 s after the sheet appeared; Decline and No stay usable.

**UI-29.** PLAUSIBLE, depends on iOS: Shell/App/Jarvis/JarvisApp.swift:66-89 with AppModel.swift:708, 714 and 735-738: a run that starts from outside while a finished workflow's view or the Away screen is up changes two covers in one update: one must leave and the other must come. By the code's own rule a presentation cannot start while another is leaving. If iOS drops the second one, the run goes on without view, question or Stop, because the root's questions are off during a run (line 80). The UI tests only enter and leave Away mode. Fix: one cover whose content switches (see finding 14), and a UI test that starts a task from the QA device in both states.

**UI-30.** PLAUSIBLE, depends on whether a button of a sheet that is already leaving still takes a tap: Shell/App/Jarvis/Views/WorkflowsView.swift:686-694, Views/SkillsView.swift:752-760 and AppModel.swift:485-492. A second tap on Save stores a new workflow or skill twice, because draft.id is still nil. A second tap in the chooser finds skillChoice == nil and starts the run at once while the sheet is still leaving, so the run cover cannot come up (JarvisApp.swift:57-59). Fix: ignore further taps after the first successful Save, and in finishChoice return when pendingStart is already set.

## The findings in `views.md`

**UI-1. Every refresh parses the whole memory once per finished task and per learned flow, on the main thread: the app freezes for seconds, and longer with every week of use** confirmed, high.

Traced and measured. refresh() (AppModel.swift:1325-1333) runs at launch (JarvisApp.swift:103), after every task and also after every session inside a workflow (AppModel.swift:733), at a workflow's end (741), and when Activity is shown or pulled (ActivityView.swift:125-126). promote() runs the lookup too (811). refreshPromotable (822-832) is synchronous on the main actor and remembers only texts that have a flow. SkillLibrary.learnedFlowID (413-423) makes a new JarvisSkills and calls promoteFlow for each open flow; every call runs MemoryStore::from_json on the whole text (core/jarvis-ffi/src/skills.rs:224-243). There is no cache and no guard. My own Rust test in a scratch copy (release build, this shared machine): 10 flows and 15 texts = 150 parses, 0.06 s; 20 and 30 = 600 parses, 0.38 s; 50 and 80 = 4,000 parses, 7.2 s; 100 and 120 = 12,000 parses, 33 s. That is about half of the reviewer's times with the same growth. One scratch store for all texts: 50 parses, 0.09 s. One parse for everything: 0.003 s. The answers were identical in all three. Not measured on a phone.

Fix: SkillLibrary: learnedFlowIDs(forTasks:memoryJSON:flowIDs:) with one scratch store, each open flow promoted once, each distinct text matched once (texts without a flow are remembered too). Call it from refreshPromotable off the main actor and drop a result that is older than the latest refresh. Better: one core call that parses the memory once. Test by counting promoteFlow calls (at most one per open flow), not by time.

**UI-2. A second tap on Stop starts the task again: Run again appears under the finger** confirmed, high.

Traced. stop() (AppModel.swift:633-639) -> TaskCenter.cancelSession (238-241) -> SessionDriver.cancel (172-175) abandons the IO in flight -> .finished sets live.result (LiveRun.swift:190-192) -> RunView.controls replaces the full-width Stop (89-100) by New task | Run again (112-124) in the same place. The guards hold only for the few milliseconds until sessionEnded sets session = nil: dismissRun (643) and the busy refusal in TaskCenter.start (181). After that a tap on the right half runs dismissRun plus startRun with origin .owner. One single tap on Stop is enough when the task ends by itself just before it lands. No test touches run.stop or run.runAgain. The reverse (a second tap on Run again hitting Stop) is harmless.

Fix: Keep both buttons disabled for about 0.7 s after the result appears (@State flag set by .task(id: live.result != nil) after a sleep), and better also move Run again out of Stop's place, for example into the result card. Show Stop while model.isRunning, not while live.result == nil (see the first missed defect). ControllerUITests.swift:171-174 must then wait until run.newTask is enabled.

**UI-3. On the controller, Approve answers whatever question is current when the tap lands, so a second question can be approved unread** confirmed, medium.

Traced. ControllerView.swift:506/509 -> AppModel.controllerAnswer (1101) -> RemoteControllerModel.answer (555-562) sends state.question.requestId as it is at the tap; .confirmPending (963-968) replaces the question in place, and QuestionCard at ControllerView.swift:42 has no id and no delay. The core really asks twice in a row for one action (session.rs:1423-1433; test a_first_pay_tap_in_a_new_app_asks_twice, core/jarvis-agent/tests/first_use.rs:120). The phone accepts it, because the id sent is the new valid one (hub.rs decide, RemoteControlService.swift:764-787). It needs the device permission 'Approve for you' (off by default), and payments, purchases, credentials, account changes, deletions and unverified controls can never be approved remotely; messages, public posts, calls and system settings can. The phone's own sheet answers by prompt id (AppModel.swift:748-751) and is safe against this.

Fix: Give the card .id(question.requestId), keep Approve and Decline disabled for about 0.7 s after a card appears, and pass the shown id: answer(approved:requestId:) throws when it is not the current one. All three are needed: the id alone does not stop a double tap, the delay alone does not cover a question replaced between drawing and tap.

**UI-4. A run that starts while a sheet is open is invisible: no run view, no question, no Stop** confirmed, medium.

Traced; the last link is the iOS rule that the app's own comments state and work around (JarvisApp.swift:57-59 and 110-112): a cover cannot start while a sheet is up or leaving. The covers hang on the root (JarvisApp.swift:66-79), the root's questions are off during a run (80), the editors, pairing and chooser are sheets. The scheduler ticks every 20 s and when the app comes back, with no check for an open sheet (AppModel.swift:922-934, 1239); devices, Siri and voice start runs too. An unanswered approval is a decline after 600 s (DriverConfiguration.swift:74, SessionDriver.swift:389-393); a workflow's yes/no question has no limit (WorkflowRunner.swift:204-213). Closing the sheet (Save or Cancel) brings the run up, so the way out exists but costs the draft or needs a guess.

Fix: Put .ownerPrompts(active: model.showingRun || model.showingWorkflowRun) and a small 'Jarvis is working' bar with Stop on the content of WorkflowEditorView, SkillEditorView, PairingSheet and SkillChoiceSheet. Holding back schedules while a sheet is open is not enough by itself, because devices, Siri and voice also start runs.

**UI-5. The owner's correction of a heard request is silently replaced by the misheard words after leaving Ask** confirmed, medium.

Traced. AskView.swift:424 sets text = transcript.text in .onAppear; the row stays mounted (101-105) because the core stays in Confirming and VoiceService keeps the transcript until the phase changes (VoiceService.swift:453-458). The app itself relies on onAppear running again after a tab change or a pop (SkillsView.swift:98, WorkflowsView.swift:64). Start (409) -> confirmTranscript -> on_confirmed (core/jarvis-voice/src/session.rs:671-693) starts with TaskOrigin::Phone, that is as the owner's own words. VoiceUITests never leaves the tab.

Fix: In VoiceTranscriptRow keep @State private var shown: VoiceService.Transcript?; set text and shown only when transcript != shown, in both onAppear and onChange.

**UI-6. A swipe down closes the skill and workflow editors and throws away everything typed** confirmed, medium.

Traced. The draft lives only in @State (WorkflowsView.swift:545, SkillsView.swift:605); interactiveDismissDisabled occurs nowhere in Shell (searched); the sheets' setters set editing = nil on dismissal (WorkflowsView.swift:65-72 and 389-396, SkillsView.swift:100-107 and 368-375). The code itself tells the owner to drag the form down to put the keyboard away (WorkflowsView.swift:613-615), which at the top of the form is the gesture that closes the sheet. No draft is kept anywhere.

Fix: Keep the initial draft in both views and add .interactiveDismissDisabled(draft != initial) at WorkflowsView.swift:630 and SkillsView.swift:749 (both draft types are Equatable). Cancel and Save stay the ways out.

**UI-7. Try one on Ask offers a finished workflow's name, and a tap runs the name as a plain task** confirmed, medium.

Traced and tested. AskView.suggestions (13-21) takes every history record; a workflow's entry carries task: name (TaskHistory.swift:101-108). The tap (128-129) -> ask -> workflows.resolve -> core resolve_utterance, which matches workflows only by a phrase trigger (core/jarvis-skills/src/workflow_store.rs:191-207). My Rust test: the name of a workflow with a schedule or manual trigger gives NoMatch, so the name goes to startRun as a plain task of the owner. The same list also offers sessions of workflows, tasks of paired devices and tasks heard by voice, unmarked, and a tap makes them the owner's own words. Playground mode has a fixed list, so no UI test sees it.

Fix: In suggestions skip records with isWorkflow == true, isWorkflowSession, requestedBy != nil or heardByVoice == true. If a workflow should be offered, mark it as one and start it by its id.

**UI-8. Changing the skill of a workflow step keeps the old skill's values out of sight, and the step then always fails** confirmed, low.

Traced and tested. WorkflowsView.swift:829 sets only skillId, the fields (833-842) are drawn only for the chosen skill's parameters, WorkflowDraft.swift:250-254 sends every non-blank value. My Rust test: Save is accepted with the warning 'step 1: the skill "leaving-work" has no parameter "contact"', and the run ends Failed with 'Step 1 failed: the skill "leaving-work" has no parameter "contact".' (run.rs:579-593, 524-529). Low, because the editor and the workflow's page both say 'Will fail when it runs' with the reason, and removing the step and adding it again helps. Correction: the second route (a parameter renamed or removed later) does not hide a value, because SkillLibrary.save keeps old parameters (SkillLibrary.swift:305, SkillTests.swift:55) and the field stays visible; only a skill that was deleted and written anew under the same id has fewer. That behaviour has its own defect, see missed.

Fix: When another skill is chosen, keep only the values it declares: args = args.filter { arg in skill.params.contains { $0.name == arg.key } }. Do the same when an editor opens on a skill that no longer declares them.

**UI-9. Ask empties the text field before the start is accepted, so the request is lost when nothing starts** confirmed, low.

Traced. AskView.send (198-204) clears the field before model.ask. ask() returns silently when something runs (AppModel.swift:437), and .onSubmit (160) is not disabled, only the button is (187). A refused start only sets setupError (576). Cancelling or swiping away the chooser or the values sheet starts nothing (skillSheetDismissed 495-496), and the task text in skillChoice is dropped. Nothing puts the text back.

Fix: ask() returns whether something started or a chooser opened; send() clears the field only then. When the chooser closes without a start, put its task text back into the field. Say something when the phone is busy.

**UI-10. Start on the heard-request row stays enabled above the 300-character limit and then throws the text away** confirmed, low.

Traced. The Start condition (AskView.swift:411) does not look at the count that 399-404 shows. The core refuses in on_confirmed (core/jarvis-voice/src/session.rs:671-693) with end_exchange(TOO_LONG), which clears the transcript and goes to Idle, so the edited text is gone and only a spoken line remains. No guard in between.

Fix: Disable Start when text.unicodeScalars.count > Self.maxChars and use the same count in the label (the core counts characters as Unicode scalars, Swift's count counts graphemes). Safer still: let the core stay in Confirming when the confirmed text is too long.

**UI-11. Tasks of a workflow that was cut off by the app's end appear nowhere in Activity** confirmed, medium.

Traced. Every session is written to the history with workflowRunId (TaskHistory.swift:95, JarvisCoordinator.swift:386); the run's own entry is written only in WorkflowRunner.finish (WorkflowRunner.swift:260-266). isWorkflowSession (TaskHistory.swift:119) is true for any such session, ActivityView.swift:16 filters all of them out, and they are listed only below an entry (84-88). Nothing repairs this at launch. I judge it medium, not low: the Control screen promises 'Everything Jarvis did' (ControlView.swift:60), a workflow that waits while the app is in the background is exactly the one iOS ends, and an owner who does not see the message that was sent will run the workflow again.

Fix: ActivityView.days: hide a session only when the history holds the entry of its run (isWorkflow == true and id == workflowRunId); otherwise list it on its own, with the workflow's name (workflowName is in the record). Move the grouping into JarvisKit and test it with one session without an entry.

**UI-12. The run view does not say that a paired device asked, and its Run again turns the device's words into the owner's** confirmed, low.

Traced. LiveRun knows only heardByVoice and voiceMark (LiveRun.swift:53-56, 92-94), AppModel.swift:711-712 passes only that, and RunView marks only voice (42-54, 103-111). Run again -> startRun with origin .owner; only Phone counts as the owner's words (core/jarvis-proto/src/task.rs:34-44), so typing them is no longer asked about and a flow is learned. The workflow run view (WorkflowsView.swift:890-892) and Activity do name the device. ARCHITECTURE.md:696 names the open decision for voice only.

Fix: Add requestedBy to LiveRun, set it from session.origin.remoteDeviceName at AppModel.swift:711 and keep it in LiveRun.apply(.started), which builds the struct anew (140-144). Show 'From <name>' under the title and a mark like voiceMark above the buttons.

**UI-13. The result card promises 'Saved as a learned flow' for runs that are never learned** confirmed, low.

Traced. The condition is success && result.modelCalls > 0 (RunView.swift:253). The core stores a flow only for the owner's words, without an uncertain lock and only when the recorder has one (core/jarvis-agent/src/session.rs:5242-5284); the recorder gives none for tool calls, questions to the owner, coordinate taps, targets it cannot resolve and runs without real steps (core/jarvis-memory/src/recorder.rs:112-140, 222-246). So a device's, a voice or a tool task gets a promise that is not kept: the next run calls the model again.

Fix: Let the core say in the finish effect whether it kept a flow, pass it on in RunResult and show the line only then.

**UI-14. A workflow that starts while a finished run's result is still open is shown as a plain run with New task and Run again** confirmed, high.

Traced. .workflowStarted (AppModel.swift:734-738) replaces live and sets showingWorkflowRun but leaves showingRun true; the workflow cover needs !showingRun (JarvisApp.swift:73). RunView therefore shows the workflow's sessions, and New task and Run again after each of them, while the workflow goes on. A result that is still open is the normal state after a task, because the owner simply leaves the app. I raise it from low to high because the same line locks the owner in when the workflow starts no session at all (first entry under missed).

Fix: Use one cover for both views: isPresented = showingRun || showingWorkflowRun, content chosen inside, and set showingRun = false on .workflowStarted. That needs no hand-over between two covers. With two covers the workflow cover must wait for the run cover's onDismiss, and the root's questions must stay off in between. UI test: finish a task, stay on the result, start a workflow from the QA device; workflow.run.title and workflow.run.stop must appear.

**UI-15. The workflow's yes/no sheet has one fixed height and no scrolling: a long question hides its beginning and then its buttons** confirmed, low.

Traced; the lengths are an estimate from the sizes in Theme.swift, not measured. YesNoSheet (OwnerSheets.swift:253-283) is a VStack with a .fixedSize text at 26 pt, no scroll view and only .medium; the core allows 500 characters (core/jarvis-skills/src/workflow.rs:24). My estimate for an 852 pt phone: the beginning is cut above about 180 to 190 characters, both buttons are outside above about 350. A swipe counts as No (AppModel.swift:755-759), so such a step never gets a yes. QuestionSheet is not affected in the same way: it has .large, and the core cuts its question to 300 characters.

Fix: Put the question into a ScrollView between the chip and the buttons and offer [.medium, .large]. Do the same for the chooser's title (AskView.swift:255-258): a long request there pushes the choices and 'Just do what I said' out of the sheet.

**UI-16. Run now on a skill's page does nothing and says nothing when the start is refused** confirmed, low.

Traced. SkillsView.swift:494 shows only what runNow returns. runNow (AppModel.swift:525-532) -> submitArguments returns nil (517-518) although startRun was refused (575-577) and put the reason into setupError, which only AskView.swift:76-86 and WorkflowsView.swift:46-48 show. The button is disabled only for a disabled skill or a running task (503). A skill with parameters is just as silent: there the start happens after the values sheet is gone.

Fix: runNow: return submitArguments(...) ?? setupError (startRun clears setupError first, so nil still means started). For skills with parameters show model.setupError on the skill's page as well.

**UI-17. After Forget on the controller screen the list of phones on this Wi-Fi stays empty until the screen is opened again** confirmed, low.

Traced. browser.start() is called only in onAppear and only when not paired (ControllerView.swift:58); onChange handles only paired == true (61-63). stop() cancels the search and empties the names (RemoteControllerAdapters.swift:176-180). forget() sets a new state with isPaired false (RemoteControllerModel.swift:510-523), and nothing starts the search again. Relative (plausible, needs a device): the NWBrowser has no state handler (156-174), so a search that iOS ended while the app was away is never started again either; the app does this for its listener (AppModel.swift:1240-1241).

Fix: onChange(of: state.isPaired): stop when paired, else start (outside playground mode). Also restart the search (stop, then start) when the app becomes active while the pairing card is shown.

**UI-18. An unused pairing code that ran out is reported as Done when another device is already paired** confirmed, low.

Traced. RemoteControlView.swift:420 decides by model.remoteDevices.isEmpty alone; the branch is reached whenever the offer is gone or out of time and nothing is pending (405-419), and remoteDevices holds all paired devices (AppModel.swift:951). So an expired code, or a removed waiting device, reads 'Done. The code no longer works.' as soon as any older device exists.

Fix: PairingSheet remembers the ids of model.remoteDevices when it opens and says Done only when an id is there that was not there before; else 'The code expired.', or that the device was removed.

**UI-19. The connection tiles keep saying Connected about the old server after the runner kind or a URL was changed** confirmed, low.

Traced. AppsView.swift:94-102 write model.settings directly; runnerStatus and modelStatus are written only in checkConnections (AppModel.swift:1335-1358), which runs at launch and on Check again; settings.didSet (78-89) does not touch them. The tile shows the old server's words until the owner checks by hand or a task fails.

Fix: In settings.didSet: runnerKind or runnerBaseURL changed -> runnerStatus = .unknown; modelBaseURL or modelName changed -> modelStatus = .unknown. Also drop a probe result whose address is no longer the current one, or a slow old answer writes Connected again.
