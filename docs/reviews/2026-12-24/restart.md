# Ended, full, damaged: what survives a restart: second wave, 2026-12-24

One reviewer attacked what landed on 24 December in this area, across the borders of the single crates and screens; a second reader ran or traced every finding, tried to refute it and added what was missed. The line numbers are of the state of about 21:00 UTC. Where the second reader corrects a fix, the correction counts.

| Id | Severity | Finding | State |
|---|---|---|---|
| START-1 | medium | A stricter rule that the owner sets while the storage is full is gone after the next start of Jarvis, and Control, where it was set, never says so | fixed in `8ee18aa` (kept, said on Control and Apps, saved when Jarvis is in front again) and `f1b9f689` (tried every 20 seconds) |
| START-2 | medium | When Jarvis is ended just as a finished model gets its name, the whole model (up to about 2.7 GB, over mobile data if that was agreed once) is fetched again behind a row that says Installed, and no other model can be downloaded | fixed in `0a8a0b53` (the same as LLM-2) |
| START-3 | low | When iOS has ended Jarvis in the middle of a task, the notification says 'Open it to go on.', but nothing goes on, and the screen that opens does not say that the task was cut off | fixed in `f1b9f689` |
| START-4 | low | After the rules file could not be read once, a single change on Control replaces all of the owner's rules with the defaults, and Jarvis goes on working under them without a word | fixed in `f1b9f689` |
| START-5 | low | 'Scheduled workflows are on hold' stays on the screen for days although there is room again and nothing is on hold | fixed in `f1b9f689` |
| START-6 | low | When the record of scheduled runs is found damaged and Jarvis is ended (or the storage is full) right then, a workflow that ran minutes ago runs a second time at the next start | fixed in `f1b9f689` |
| START-7 | low | A model file whose record was lost is deleted without a word when it could not be read once, also a file the owner brought and Jarvis cannot download again | fixed in `0a8a0b53` |
| START-8 | low | When the list of models is found damaged, everything that had arrived of a running download (up to gigabytes) is thrown away and nobody tells the owner | fixed in `0a8a0b53`: told, and the download comes back paused with what had arrived |
| START-9 | low | When the saved list of paired devices cannot be used (for example after going back to this build from a later one), remote control can never be switched on again and nothing in the app gets the owner out of it | fixed in `e5b4f579` (the page offers to start again without the devices; the old list is kept) |
| START-10 | medium | Cancel or Pause of a model download is forgotten when the storage is full at that moment: at its next start Jarvis fetches the model again by itself, after a Cancel from the first byte, also over mobile data if that was agreed before, and nobody is told | fixed in `0a8a0b53` |
| START-11 | low | 'Jarvis keeps trying.' is not true: a finished task that could not be added to Activity is tried again only when Activity is opened or another task ends, and if iOS ends Jarvis before that, the finished task stands there as interrupted | fixed in `f1b9f689` |
| START-12 | low | When Jarvis's list of alarms is damaged, nobody tells the owner, and a repeating alarm that Jarvis set can no longer be cancelled by Jarvis | fixed in `f1b9f689` (the notice) and `b134270f` (cancelling them: TOOL-18) |

## START-1. A stricter rule that the owner sets while the storage is full is gone after the next start of Jarvis, and Control, where it was set, never says so

`Shell/App/Jarvis/AppModel.swift:102`, medium

**Scenario.** 1. settings.json on disk says deny_categories [] and relaxed_categories [send_message] (the owner had switched off the question before messages). 2. The phone's storage is full. 3. On Control the owner switches 'Always ask before: Sending a message' on again and 'Never do: Paying' on (or sets the bank app to Denied in Apps, or switches Remote control off). The switches move and look saved. 4. The write fails with 'No space left on device'. 5. Later there is room again; the owner changes no other setting. 6. iOS ends Jarvis in the background, as it does at any time. 7. Jarvis starts again and a task runs.

**What happens.** The failed save only sets setupError ('Your change could not be saved ... The saved rules apply again the next time Jarvis reads them.'). That text is drawn on Ask and on Workflows only, not on Control or Apps, and the next request wipes it. Nothing tries the save again when there is room, although Jarvis looks at its storage problems every 20 s. At the next start the old file is loaded without a word: messages are sent without the question, paying is only asked about instead of refused, the bank app is allowed, remote control listens again.

**What should happen.** The change is tried again until it is on the disk (as finished tasks are: 'Jarvis keeps trying.'), and as long as it is not, the owner is told so, also on the screen where the rule was changed.

**Proposed fix.** Shell/Sources/JarvisKit/App/JarvisSettings.swift:666, SettingsGate.save: when the write fails for another reason than an unreadable file, keep the new settings as 'unsaved' together with the message, and add retrySave(). In AppModel.refreshStorage() (line 1402, every 20 s) call retrySave() and add the gate's message to storageProblems until it is written. Show StorageCard on Control (and Apps) too; today it is only on Ask (AskView.swift:93).

**Test.** SettingsGate over FaultyFiles: save the loose rules, let every write fail with .full, gate.save(strict) throws; let writes succeed again and call what the 20 s check calls; a new SettingsGate on the same file must have the strict rules (or a refusal). Today it has the loose ones and no refusal. Written and run as 'a stricter rule that could not be saved is not forgotten by the gate' in (scratch copy)

**Trace.** All files under . AppModel.swift:96-110 (didSet: settingsGate.save, catch only sets setupError, line 104) -> JarvisSettings.swift:666-669 (save throws, nothing is remembered) and 673-675 (the message). setupError is drawn only at AskView.swift:82-92 and WorkflowsView.swift:43 (searched all of Shell/App) and is cleared by the next request at AppModel.swift:499, 627, 644, 944. The 20 s loop AppModel.swift:984-997 -> refreshStorage 1402-1407 looks only at coordinator.storageProblems (JarvisCoordinator.swift:318-320: history and memory) and scheduler.problem; didSet is the only caller of settingsGate.save, so the only repair is that the owner happens to change another setting in the same launch. Next launch: AppModel.swift:371 and 389 -> JarvisSettings.swift:634-639 -> 679-681 (.loaded, problem nil, so TaskCenter refuses nothing); AppModel.swift:464 starts remote control from the old value. The pattern that does it right: TaskLedger.swift:88-101. Run output: 'REVIEW unsaved: refusal none, problem nil, on disk deny []' and 'REVIEW relaunched: refusal none, deny []' (test failed). The screens were read, not run (SwiftUI does not compile here).

**Second reader: confirmed, medium.** Traced to the end, no guard found. Every change goes through AppModel.swift:96-110 to SettingsGate.save (JarvisSettings.swift:666-669). When the write fails nothing is remembered; the only word is setupError. That is drawn on Ask (AskView.swift:82) and Workflows (WorkflowsView.swift:43), not on Control or Apps, and the next request clears it (499, 627, 644, 944). The 20 s check (994-997, 1402-1407) looks only at history, memory and the schedule. didSet is the only caller of save.

The stricter rule holds until Jarvis ends, because TaskCenter reads AppModel.settings. The next launch loads the old file with no problem set (371, 389, apply 679-681), so no task is refused, and remote control starts from the old value (464). The first reviewer's run shows it: 'relaunched: refusal none, deny []'.

The same path carries more than the risk rules. If the owner chooses the model on the phone instead of a server (AppModel+OnDeviceModel.swift:148-151), the next start sends the screen text to the server again.

Medium: it needs a really full storage, but a safety rule then gets looser without a word.

**Second reader on the fix.** As proposed, with three points added.

1. SettingsGate.save keeps the new settings as 'unsaved', with the message, only when the write itself failed. It must not do so while `problem` is .unreadable, or the defaults could be written later (see the finding about the rules file that could not be read).
2. retrySave() runs in AppModel.refreshStorage() (every 20 s) and when Jarvis leaves the front. Its message is part of storageProblems until the write worked.
3. StorageCard is also shown on Control and Apps.

The schedule record, the history ledger and the list of models have the same hole: nothing tries again when there is room. One 'write what is unsaved' step in refreshStorage() for all four closes them together.

## START-2. When Jarvis is ended just as a finished model gets its name, the whole model (up to about 2.7 GB, over mobile data if that was agreed once) is fetched again behind a row that says Installed, and no other model can be downloaded

`Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:318`, medium

**Scenario.** 1. The owner downloads a model and agreed to use mobile data for it. 2. All pieces have arrived; check() joins them (each piece is deleted once it is in the whole file) and the SHA-256 is right. 3. store() renames the file to <id>.gguf. 4. Jarvis is ended before the list models.json is written (line 643), or between that write and the second one (line 614). On the disk the list still names a running download, and its pieces are gone. 5. Jarvis is opened again.

**What happens.** recover() finds the file and records it as installed, but leaves the download in the list. The row says Installed, without progress and without Pause. Another model is refused: 'Small is being downloaded. Pause it first: one model downloads at a time.' At the next change of the network, or at the latest at the next start, every piece of the installed model is asked for again, with the old consent to mobile data and without the check for free space. Touching Delete on the installed model turns its row into a running download.

**What should happen.** What the comments at lines 631-632 and 811-812 promise: ended in between, the next start finds the file, the model is installed and the download is over. Nothing is fetched again and other models can be downloaded.

**Proposed fix.** In store() set index.downloads[entry.id] = nil and arrived[entry.id] = nil before its save(), so that one write says both. In recover() do the same where the file is accepted (lines 317-318). In takeUp() drop downloads whose id is already in index.installed, and give the order .goOn for an id in `lost` only after recover() has deleted a wrong file.

**Test.** ModelLibraryTests: finish a download, put back the models.json from before the end (what is on the disk when the write did not come through), reopen twice. Expect: installed, no piece asked for in either launch, download of another model .started, list without downloads. Written and run as 'the file has its name, the list was not written ...' and 'without the pause: the list the first launch leaves behind' in (scratch copy) The existing tests lostRecord (ModelLibraryTests.swift:670) and closedWhileJoining (511) cover a lost list without a download and an end before the rename.

**Trace.** ModelLibrary.swift: checked 605-616 -> store 633-645 (635 rename, 641 installed, 643 save = try? writeIndex, 813) -> 612-614 download removed and saved a second time -> 615. Next launch: takeUp 265-291: adoptFiles 295-305 returns the id as lost; 289 orders .goOn for the download; 290 recover 311-327 sets installed (318), never touches index.downloads, saves (325). carryOut(.goOn) 454-466 looks at paused and checking, not at installed, and starts all missing pieces with download.mayUseLimitedNetwork; networkChanged 481-488 gives the same order later. state(of:) 817 shows installed before it looks at downloads; download() 374-376 refuses other models; delete() 751-754 leaves the download, so 819-825 shows it as downloading. Run output: first launch 'state installed, pieces asked for: []' (the order came while the file was being checked) and 'download of the other model: refused("Small is being downloaded. Pause it first: one model downloads at a time.")'; 'list after the first launch: installed ["small"], downloads ["small": false]'; 'the launch after: state installed, item arrived 0, pieces asked for: [0, 1, 2, 3]'; 'after Delete: state downloading(bytes: 0, total: 3500)'. The fetch after a network change in the first launch is read, not run. Honest about the odds: the window is two small synced writes, well under a second per model, so this is rare; it is reported because gigabytes of mobile data are at stake and because the code says this very case is handled.

**Second reader: confirmed, medium.** Traced in ModelLibrary.swift: store 633-645, checked 605-616, takeUp 265-291, recover 311-327, networkChanged 481-488, carryOut 454-466. I also ran my own test (wave2-restart-verify/ReviewRestartVerifyTests.swift, run1.log). It is worse than reported in two ways.

1. On a phone already the first launch fetches everything. The real transfer.running() suspends (URLSession.getAllTasks). Meanwhile the network's first report reaches networkChanged, which orders .goOn before recover() has put the id into `checking`. With a transfer whose running() takes 50 ms: 'first launch: state installed, pieces asked for [0, 1, 2, 3]'. The fake used by the first reviewer does not suspend, so their first launch looked clean.
2. Ended between the two writes (list names both), the first launch also fetches at once: 'between the writes: state installed, pieces asked for [0, 1, 2, 3]'.

The Installed row has only Delete and Use (ModelView.swift:436-448), so the owner sees no download and cannot pause it.

The kill window is a few milliseconds per download. The same state also arises without a kill when both writes fail because the storage is full, since save() drops the error (813). Rare, but it can cost gigabytes of mobile data without a new question, so medium.

**Second reader on the fix.** In ModelLibrary.swift:

1. store(): set index.downloads[entry.id] = nil and arrived[entry.id] = nil before its save(), so one write says both.
2. recover(), where the file is accepted (317-318): the same, and call onInstalled?(id). Today it is never called there (my run: 'onInstalled []'), so a first model found this way is installed but not chosen, and tasks are refused with 'No model is chosen'.
3. takeUp(): before removeStrays, drop downloads whose id is in index.installed.
4. Keep the ids in `lost` in a set that carryOut(.goOn) refuses until recover() has decided; then order .goOn for those that still are downloads.

Changing only the order at line 289, as proposed, is not enough: on the phone the order comes from networkChanged (484) first. The regression test needs a transfer whose running() suspends (SlowListTransfer in my test file).

## START-3. When iOS has ended Jarvis in the middle of a task, the notification says 'Open it to go on.', but nothing goes on, and the screen that opens does not say that the task was cut off

`Shell/Sources/JarvisKit/Background/OwnerNotices.swift:19`, low

**Scenario.** 1. The owner starts 'Order the usual groceries' and goes on in another app; Jarvis works behind it. 2. At step 9 iOS ends Jarvis for memory (docs/research/iphone/memory.md, item 12: 'Expect a kill at any step'). 3. Within 60 s the notification that waited ahead appears: 'Jarvis was interrupted. Open it to go on.' 4. The owner taps it.

**What happens.** Jarvis starts anew on Ask. Nothing runs and nothing goes on (by design). Ask shows no word about the interruption; at most the task's own words stand under 'Try one' without a reason. The notification is taken away by opening. Only Activity, behind the clock button, has the entry 'Interrupted, Jarvis was closed' with the text '... nothing goes on by itself.', the opposite of the notice. An owner who believes the notice waits for an order that is never finished.

**What should happen.** Words that are true in both cases (suspended: it does go on; ended: it does not), and after a start that found a run cut off, Ask says which task it was, that it stopped and that nothing goes on by itself, with 'Run again' and 'OK'. The research asks for the same: 'at the next launch ... tell the user the real reason and offer to continue'.

**Proposed fix.** OwnerNotices.swift:19: a text like 'Jarvis was interrupted. Open it to see how far it got.' (and docs/ARCHITECTURE.md:763, KeepAliveTests.swift:383). TaskCenter.swift:155: keep what coordinator.ledger.recover() returns instead of dropping it, and show it on Ask as one card until the owner taps OK or starts something.

**Test.** Kill the harness in the middle of a task (as RestartTests.swift:51 does), build a new TaskCenter on the same folder and expect it to offer the cut-off run (task, steps) for Ask; today recover()'s result is dropped and there is nothing to ask for. And OwnerNoticesTests.words must not pin a text that promises to go on.

**Trace.** KeepAlive.swift:310-324 followNotice posts .interrupted 60 s ahead and moves it every 20 s; its comment (312-313) and docs/ARCHITECTURE.md:763 say that it is meant to appear 'also when iOS has ended it'. Tap: AppModel+Background.swift:108-119 noticeTapped -> showWhatRuns: center.workflow and center.session are nil in a new process, so nothing is opened. TaskCenter.swift:153-155 calls coordinator.ledger.recover() ('Nothing of it is started again') and drops the returned records. AskView.swift:42-104 draws settingsProblem, setupError, StorageCard and the suggestions (13-22, from the history), nothing else. BackgroundRunning.swift:74 and KeepAlive.swift:314 remove the notice when Jarvis is in front. The truth is only in Activity: TaskHistory.swift:127 and TaskLedger.swift:179-180. KeepAliveTests.swift:383 pins the sentence. Not named as open in docs/QA.md (R1 even demands 'nothing runs by itself afterwards'), docs/CHECKLIST.md or the review files. Read only, nothing run.

**Second reader: confirmed, low.** Confirmed for the words of the notification only. KeepAlive.swift:310-324 posts it 60 s ahead, and docs/ARCHITECTURE.md:763 says it is meant to appear 'also when iOS has ended it'. After such an end the launch starts nothing by design (TaskCenter.swift:153-155 only writes the history entry), and that entry says 'nothing goes on by itself'. So 'Open it to go on.' (OwnerNotices.swift:19, pinned by the test in KeepAliveTests.swift) is false in that case. It is true only for a suspended Jarvis.

The second half, that the screen says nothing, is openly in work, so it is no finding of its own. docs/QA.md:94 has B7 'After iOS ended Jarvis, the next start says so and why' as running; docs/PLAN.md:379 and docs/PHONE-TEST.md:46 (Q24) name it too. The claim that it is not named as open in docs/QA.md is wrong.

Low: a wrong sentence; Activity has the truth. Read only.

**Second reader on the fix.** Change the text to one that is true both for a suspended and for an ended Jarvis, for example 'Jarvis was interrupted. Open it to see how far it got.' It stands in OwnerNotices.swift:19, docs/ARCHITECTURE.md:763 and the words test in KeepAliveTests.swift.

For whoever builds B7: TaskCenter.swift:155 drops the records that ledger.recover() returns. They are what the first screen needs (task, steps) for 'stopped at step N, nothing goes on by itself'.

## START-4. After the rules file could not be read once, a single change on Control replaces all of the owner's rules with the defaults, and Jarvis goes on working under them without a word

`Shell/Sources/JarvisKit/App/JarvisSettings.swift:666`, low

**Scenario.** 1. settings.json holds deny_categories [payment] and the bank app as Denied. 2. At launch, and when Jarvis comes to the front, reading the file fails with an I/O error; the gate says 'Jarvis cannot read your rules yet. Unlock the phone and try again.' and holds the defaults. 3. The read would work again now. 4. The owner opens Control, which shows the defaults and disables nothing, and moves 'Stop a task after' to 20 steps.

**What happens.** The save succeeds: the file now holds the defaults plus 20 steps. The denied category and the denied bank app are gone from the disk. At the next activation or launch the file loads normally, no review is asked for, and tasks run with the looser rules. The end of a model download can do the same without a touch, because the defaults name no model and modelInstalled then writes one.

**What should happen.** As the class says ('Unreadable: settings are the defaults (shown, never saved: the store refuses)') and as skills and workflows do: while the rules in use are not the owner's rules, nothing is written. The file is read again first, and the owner sees their real rules before a change counts.

**Proposed fix.** SettingsGate.save (line 666): 'if case .unreadable(let reason) = problem { throw StoredFileError.unreadable(file: store.fileURL.lastPathComponent, reason: reason) }' before store.save. The app then calls reloadSettings() and shows the real rules.

**Test.** SettingsGate over FaultyFiles(.ioError, at: 0) (only the launch's read fails), then gate.save of the shown settings with maxSteps 20: it must throw, and the file must still have deny [payment] and the bank as denied. Written and run as 'the rules could not be read once at launch; one change on Control must not replace all of them' in (scratch copy) gateUnreadable (StoredFileTests.swift:129) only tests a save while the file is still unreadable.

**Trace.** JarvisSettings.swift:685-687 (unreadable: settings = defaults) -> AppModel.swift:389 and 1358-1371 hand them to the screens; ControlView writes model.settings directly (e.g. 196, 211-212, 240-250) -> AppModel.swift:102 -> JarvisSettings.swift:666-668 (never looks at `problem`) -> SettingsStore.save 560-567, which only checks whether the file can be read at this moment (requireWritable(read())). Then refresh() 647-652 or the next launch: .loaded, unfinishedReview() nil, no refusal. Second way in: AppModel+OnDeviceModel.swift:143-146. The other stores refuse while blocked (SkillLibrary.mutate, WorkflowLibrary.mutate). Run output: 'REVIEW save after a failed read: refused no'; 'on disk: deny [], trust of the bank nil, problem unreadable(... Input/output error)'; 'after refresh: refusal none, deny []'. Low because activation and the first unlock both read the file again (AppModel.swift:438-447, 1296-1303), so the read has to fail there too and work at the change.

**Second reader: confirmed, low.** SettingsGate.save (JarvisSettings.swift:666-669) never looks at `problem`. SettingsStore.save (560-567) only checks whether the file can be read at that moment. The class comment (621) promises 'shown, never saved'.

The existing test gateUnreadable saves only while the file is still unreadable, so it does not contradict. The first reviewer's run shows 'save after a failed read: refused no', then 'on disk: deny []', then 'after refresh: refusal none'.

Low, because the realistic case is covered. Before the first unlock, the rules are read again when protected data becomes available (AppModel.swift:438-447) and when Jarvis comes to the front (sceneBecameActive calls reloadSettings first). Both reads must fail with an I/O error, and the one at the change must work.

**Second reader on the fix.** As proposed. SettingsGate.save throws StoredFileError.unreadable while `problem` is .unreadable. AppModel's didSet then calls reloadSettings(), so the owner sees the real rules before a change counts.

modelInstalled (AppModel+OnDeviceModel.swift:143-146) writes a setting without a touch and is covered by the same refusal. It has to choose the model again once the rules are read.

## START-5. 'Scheduled workflows are on hold' stays on the screen for days although there is room again and nothing is on hold

`Shell/Sources/JarvisKit/Workflows/WorkflowScheduler.swift:145`, low

**Scenario.** 1. One workflow is scheduled for Monday 07:30. 2. On Monday at 07:30 the storage is full; the record that it ran cannot be written, so it waits (right) and the problem is set. 3. The owner makes room at 08:00, after the 15 minutes in which a missed run is caught up. 4. They look at Ask on Monday noon and on Wednesday.

**What happens.** Ask still says 'Scheduled workflows are on hold: Jarvis cannot save which of them ran (... No space left on device), and could run one twice.' until the next scheduled run, here the following Monday; if the workflow is removed or switched off, until Jarvis is closed. The owner looks for storage that is not missing.

**What should happen.** The message goes as soon as the record can be written again.

**Proposed fix.** In due(at:) (or at the start of tick): while g.unsaved != nil, try persist(state) again and set g.unsaved = nil when it works. tick runs every 20 s.

**Test.** Let the write of the schedule record fail at Monday 07:30, let writes work again, tick at 07:46, 12:00 and two days later: scheduler.problem must be nil. Written and run as 'the storage has room again: the schedule no longer says that it is on hold' in (scratch copy) ScheduleRecoveryTests.swift:28 only looks inside the 15 minutes.

**Trace.** WorkflowScheduler.swift:247-251 sets g.unsaved; the only place that clears it is 252, in a markFired that succeeds; markFired is called only by tick (273-277) for a workflow that is due; due() 200-213 returns nothing once the window is over. problem (145) -> AppModel.swift:1402-1407 -> StorageCard on Ask (AskView.swift:93). Run output: 'REVIEW schedule two days after there is room: Scheduled workflows are on hold: Jarvis cannot save which of them ran (.workflow-schedule.json.saving: No space left on device), and could run one twice., runs []'.

**Second reader: confirmed, low.** g.unsaved is set in markFired (WorkflowScheduler.swift:248) and cleared only by a markFired that succeeds (252). markFired runs only for a workflow that is due (272-281), so after the 15 minutes nothing clears it until the next scheduled run.

`problem` (145) goes through AppModel.refreshStorage to StorageCard on Ask. ScheduleRecoveryTests.recordNotSaved looks only inside the window. The first reviewer's run still has the text two days later.

**Second reader on the fix.** In due(at:), under the lock: while g.unsaved != nil and g.state is there, try persist(state) again and set g.unsaved = nil when it works. This writes only what is on the disk already, so it cannot mark anything as run. tick calls due every 20 s.

The history ledger has the same fault; see the missed finding about 'Jarvis keeps trying.'

## START-6. When the record of scheduled runs is found damaged and Jarvis is ended (or the storage is full) right then, a workflow that ran minutes ago runs a second time at the next start

`Shell/Sources/JarvisKit/Workflows/WorkflowScheduler.swift:176`, low

**Scenario.** 1. 'Daily' (for example: send a message to the team) runs at 07:30 as scheduled. 2. workflow-schedule.json is damaged. 3. Jarvis starts at 07:32: the file is renamed to workflow-schedule.json.corrupt-<ms>, and everything up to 07:32 counts as done, in memory. 4. Writing the new record fails (storage full), or Jarvis is ended before it. 5. Jarvis starts again at 07:33.

**What happens.** There is no record file now, which reads as 'first use': nothing has ever run. 07:30 lies inside the 15 minutes for missed runs, so 'Daily' is due and runs again. Nothing is said about it; the notice about the damaged file states the opposite: 'Times missed before it was found are not caught up.'

**What should happen.** What the class promises (lines 53-55): a missed catch-up is better than a workflow running twice. Minutes up to the moment the damage was found stay treated as done, also over a restart.

**Proposed fix.** loadIfNeeded, case .missing (156-158): when a file workflow-schedule.json.corrupt-<ms> lies beside it, take its newest <ms> as firedThrough instead of an empty state. Or (line 176): when the new record cannot be written, keep g.state = nil with the issue, so nothing fires until it can be; that covers the full storage but not the kill.

**Test.** Run 'Daily' at 07:30, damage the record, open a scheduler whose write fails with .kill and with .full at 07:32, then a third one at 07:33: due must be empty. Written and run as 'a damaged record was set aside and Jarvis ended ...' in (scratch copy)

**Trace.** WorkflowScheduler.swift:162-171 (damaged: renamed by StoredFile.read, firedThrough = now only in `loaded`) -> 176 'if write { try? persist(loaded) }' (failure ignored) -> next launch 152-158 .missing -> State() -> due 193-213: no fired, no firedThrough, since = 3 minutes, inside catchUpMinutes = 15 -> tick 272-281 starts it. The notice: SetAsideNotices.swift:109. Run output: 'REVIEW damaged record, kill: due again ["daily"], issue nil' and 'REVIEW damaged record, full: due again ["daily"], issue nil'. Low: it needs a damaged file and an end or a full storage at the same start, inside 15 minutes.

**Second reader: confirmed, low.** StoredFile.read renames the damaged file at once. 'Everything up to now counts as done' then exists only in memory, and its write is `try?` (WorkflowScheduler.swift:167-176). The next launch finds .missing (156-158), an empty state, and the run is due again inside 15 minutes.

The first reviewer's run: 'damaged record, kill: due again ["daily"]', and the same for a full storage. No guard found. The existing damaged-record tests let the write succeed.

It can send a message twice, but it needs a damaged file, a failed write and a restart inside 15 minutes, so low.

**Second reader on the fix.** Take the first variant. In the .missing case, look for the newest workflow-schedule.json.corrupt-<ms> beside the file, use its minute as firedThrough and write that record. An old one does no harm, and one from a clock that ran ahead is already not believed (203-204).

Do not take the second variant as written (keep g.state = nil when the write fails). The damaged file is already renamed, so the next check 20 s later reads .missing, starts with an empty state and runs the workflow twice in the same launch. Today the state in memory prevents exactly that.

## START-7. A model file whose record was lost is deleted without a word when it could not be read once, also a file the owner brought and Jarvis cannot download again

`Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:323`, low

**Scenario.** 1. The owner imported their own model file (3 GB) months ago and deleted the original. 2. models.json is found damaged and is set aside; Jarvis reads every model file again to recognise it. 3. One read of the 3 GB ends in an I/O error (or the file is changed while it is read, for example its date).

**What happens.** The error becomes nil (try?), the code takes the way for 'a file that is not a model Jarvis knows', deletes it and shows 'not installed', or no row at all for the owner's own file. No message.

**What should happen.** A file that could not be read is kept, the owner is told, and the next start tries again. Only a file that was read whole and is the wrong one is deleted. This is the rule for every other file of Jarvis: unreadable is never overwritten or removed.

**Proposed fix.** recover (311-327): 'do { read = try await worker.run ... } catch { checking.remove(id); notice = "A model file could not be read, so Jarvis kept it and tries again at the next start."; publish(); return }'; delete only after a complete read that matches nothing, and say that too.

**Test.** A file without a record whose reading throws: after start() it must still be there and a message must be set. Written and run as 'a model file that cannot be read for a moment is not deleted' in (scratch copy) (a folder stands in for the unreadable file, because the tests run as root).

**Trace.** ModelLibrary.swift:253-259 (damaged list: empty Index) -> takeUp 266 adoptFiles -> 290 recover -> 315 'let read = try? await worker.run { try ModelFile.digest(...) }' -> 317 and 319 need `read` -> 322-323 else: removeItem. ModelFile.digest throws on open and read errors and when the stamp changed (ModelFile.swift:61-70). Run output: 'REVIEW unreadable: still there false, state notInstalled'. Checked that a cancelled task is no further trigger: start() and reloadIfBlocked() run in tasks nobody cancels (AppModel+OnDeviceModel.swift:71, 79). Low: it needs a lost record and a read error at the same start.

**Second reader: confirmed, low.** ModelLibrary.swift:315 turns every read error into nil, and 322-323 then deletes the file as 'not a model Jarvis knows'. ModelFile.digest throws on open errors, on read errors and when the file changed meanwhile (ModelFile.swift:61-70). No message is set. The first reviewer's run: 'still there false, state notInstalled'.

Checked for more triggers. Before the first unlock the list itself is unreadable, so nothing is deleted (load 249-252). The reading task is not cancelled by anybody. So it needs a lost list and a read error at the same start.

**Second reader on the fix.** As proposed: do/catch around the read. On an error keep the file, take the id out of `checking`, set `notice` and try again at the next start. Delete only after a complete read that matches nothing, and say so in `notice`.

The same branch deletes without a word in one more case (read, not run). A later version of Jarvis writes a chat template this build does not know (LocalChatTemplate is a strict enum, LocalModelCatalog.swift:6). After going back, the whole list counts as damaged, and the model only the later version offers is deleted, because this catalog has no such id. Keep such a file or name it in `notice`.

## START-8. When the list of models is found damaged, everything that had arrived of a running download (up to gigabytes) is thrown away and nobody tells the owner

`Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:259`, low

**Scenario.** 1. A 2.7 GB model is being downloaded; 2.4 GB have arrived, part of it over mobile data. 2. models.json is damaged. 3. Jarvis starts.

**What happens.** The damaged list is set aside and replaced by an empty one. The clean-up that follows deletes the folder with the 2.4 GB, the system's running requests are stopped, and the row says 'not installed' as if the download had never been started. No notice: the text for damaged files knows no models.json and only looks into Jarvis's main folder, not into Models/.

**What should happen.** The owner is told that the list was damaged and that the download has to be started again; better, what has arrived is kept (each folder is named <model id>-<run>) and the model stands there as a paused download. The final SHA-256 check protects against a wrong piece either way.

**Proposed fix.** In load(), case .damaged with a file set aside (line 259): set notice = 'The list of models was damaged. Installed models are being looked for; a download that was running has to be started again.' (the screen already draws `notice`). Optionally, before removeStrays (274), take folders whose name begins with a catalog id back as paused downloads.

**Test.** Two of four pieces arrived, models.json damaged, reopen: library.notice (or the row) must say something. Written and run as 'a damaged list: what arrived of a download is not thrown away without a word' in (scratch copy) damagedList (ModelLibraryTests.swift:690) covers only an installed model.

**Trace.** ModelLibrary.swift:253-260 (.damaged -> index = Index()) -> takeUp 274 files.removeStrays(keeping: []) deletes the run's folder -> 282-288 stops the system's pieces -> 279 publish: state(of:) 819 .notInstalled. No text: SetAsideNotices.swift:94-116 returns nil for models.json, and setAsideNames (77-81) lists only the main folder. Run output: 'REVIEW before: ["small-6b2f7200"]', then 'REVIEW after: incoming [], state notInstalled, notice nil, set aside []'.

**Second reader: confirmed, low.** load() puts an empty Index in place of the damaged list (ModelLibrary.swift:253-260). takeUp then deletes every folder in incoming (274) and stops the system's requests (282-288), and the row reads 'not installed'.

SetAsideNotices has no text for models.json and looks only into the main folder, not into Models/. ModelLibraryTests.damagedList covers installed models only. The first reviewer's run: 'incoming [], state notInstalled, notice nil, set aside []'.

Nothing the owner made is lost and nothing is fetched by itself, so low.

**Second reader on the fix.** Set `notice` in the damaged branch, for example: 'The list of models was damaged. Installed models are being looked for; a download that was running has to be started again.' ModelView already draws it (23, 151-164).

Say the same where takeUp drops a running download because an update of Jarvis changed the model's file (268-273); that also deletes what arrived without a word.

Optional: before removeStrays, take folders named <catalog id>-<run> back as paused downloads. The final SHA-256 check makes that safe.

## START-9. When the saved list of paired devices cannot be used (for example after going back to this build from a later one), remote control can never be switched on again and nothing in the app gets the owner out of it

`Shell/Sources/JarvisKit/Remote/RemoteControlService.swift:322`, low

**Scenario.** 1. A later build writes the device list in the Keychain with schema version 3, or with one field more. 2. The later build has a fault and the owner installs this build again over it. 3. They open Remote control and switch it off and on, tap 'Pair a device', and in the end delete Jarvis and install it anew.

**What happens.** The status line shows only that the store cannot be used ('unsupported version 3'). Switching off and on fails the same way every time. 'Pair a device' is offered and answers that remote control is off. 'No devices paired yet.' stands below. There is no button to begin anew and no document names a way; an item in the Keychain stays when an app is deleted, so installing anew does not help either. Only the launch argument -jarvis-reset, which an owner cannot give on the phone, deletes it.

**What should happen.** The saved state is still never overwritten by itself, but the owner can decide: 'Remove all paired devices and start again', after a question. The other side (this phone as controller) has such a way out: 'Forget the phone and pair again.'

**Proposed fix.** RemoteControlService: a function forgetDevices(), allowed only while status is .storeProblem, that deletes Self.secretKey from the secret store and calls start(); in RemoteControlView, while the status is .storeProblem, a button for it with a confirmation in place of pairSection.

**Test.** RemoteControlService with a secret store holding {"schema_version":3,"nonce_lease":0,"devices":[]}: setEnabled(true) gives .storeProblem; after forgetDevices() the status is .starting or .listening and openPairing() gives an offer. Today no such call exists.

**Trace.** core/jarvis-remote/src/store.rs:244-255 (any version other than 2 is refused) and 126, 137 (deny_unknown_fields) -> core/jarvis-ffi/src/remote.rs:46-49 (the words) -> RemoteControlService.swift:311-327 loadHub: hub stays nil, .storeProblem -> start 234-236 returns -> stop 329-333 keeps the status -> openPairing 374-375 throws .off. RemoteControlView.swift:50-55 and 125-142 draw the status, pairSection and 'No devices paired yet.', and no other action. Only AppModel.swift:357-364 (-jarvis-reset) deletes the item. The controller's way out: RemoteControllerModel.swift:137, 622. Read only, not run. Low: this build itself never writes a list that it refuses to load; it takes a later format, or a damaged Keychain item.

**Second reader: confirmed, low.** Traced: core store.rs:244-257 refuses any version but 2 and any unknown field. loadHub (RemoteControlService.swift:319-324) sets .storeProblem and leaves hub nil. start (234-236) returns there each time; stop (329-333) keeps the status; openPairing (375) throws .off.

RemoteControlView shows the reason, 'Pair a device' and 'No devices paired yet.', and no other action. Only the launch argument -jarvis-reset deletes the Keychain item (AppModel.swift:357-364). The phone used as the controller has a way out: forgetting the phone.

Whether the Keychain item survives deleting the app cannot be checked here, but the finding does not depend on it. Low: only a later format or a damaged Keychain item leads there. Read only.

**Second reader on the fix.** As proposed, but keep the two causes of .storeProblem apart.

1. The core refused the saved state (loadHub 319-324): offer 'Remove all paired devices and start again', with a confirmation that every device has to be paired again. It deletes Self.secretKey, writes an audit entry and calls start().
2. The Keychain could not be read (313-318): this may pass, so offer only 'Try again' (start()), never the deletion.

In both cases hide 'Pair a device' and 'No devices paired yet.', which are wrong there.

# Found by the second reader

## START-10. Cancel or Pause of a model download is forgotten when the storage is full at that moment: at its next start Jarvis fetches the model again by itself, after a Cancel from the first byte, also over mobile data if that was agreed before, and nobody is told

medium

Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:813 (`save()` is `try? writeIndex()`), 422-432 (cancel), 435-444 (halt, used by Pause), 289 (takeUp).

Scenario: a model download fills the storage. The owner taps Cancel to make room. The write of models.json fails with 'No space left on device' and the error is dropped. Right afterwards the pieces are deleted, so there is room again, but nothing writes the list a second time. The row says 'not installed'. iOS ends Jarvis later. At the next start the list still names the download as running, and takeUp orders every piece again, with the old consent to mobile data.

Run (wave2-restart-verify/ReviewRestartVerifyTests.swift, run1.log): 'cancel: state notInstalled, problem nil, notice nil', 'the list on the disk still names ["small"]', 'next launch: state downloading, pieces asked for [0, 1, 2, 3], over mobile data [true, true, true, true]'. After a Pause: 'pieces asked for [1, 2, 3]'.

The comment at 811-812 ('the files themselves say what is here') does not hold for what the owner decided. It needs a really full storage at that moment, and a model download is what fills it.

Fix:
1. In takeUp, drop a download whose folder incoming/<id>-<run> is gone. download() makes that folder before it writes the list, so a missing folder means cancelled. askForWholeFile then has to make the folder of its new run too.
2. In carryOut(.discard), call save() again after the pieces are deleted.
3. Remember in save() that a write failed, try again at every later event and with the app's 20 s check, and say so in `notice` until it worked (needed for Pause).

## START-11. 'Jarvis keeps trying.' is not true: a finished task that could not be added to Activity is tried again only when Activity is opened or another task ends, and if iOS ends Jarvis before that, the finished task stands there as interrupted

low

Shell/Sources/JarvisKit/App/TaskLedger.swift:88-101 (flush, called only from close and records()), Shell/App/Jarvis/AppModel.swift:1402-1407 (the 20 s check only reads `problem`), 1390 (refresh, the only caller of records() after launch: ActivityView.swift:125-126 and the end of a run).

Scenario: the storage fills up during a task. The task ends with success, but neither the history nor the run's own file can be written. Ask says 'The last task could not be added to Activity (...). Jarvis keeps trying.' The owner makes room and leaves Jarvis. Nothing is tried, and the message stays on Ask. iOS ends Jarvis in the background. The next start finds only the file from the beginning of the run and records 'Interrupted, Jarvis was closed'. An owner who trusts that may start the order or message a second time.

Run (same file and log): with room again the message is still there; next launch: '[interrupted] Jarvis was closed before the end of this was saved.' for a task that ended with success.

Fix: give TaskLedger a retry() that calls flush, and call it in AppModel.refreshStorage() before the problems are read. This is the same place as the retry for the rules and the schedule.

## START-12. When Jarvis's list of alarms is damaged, nobody tells the owner, and a repeating alarm that Jarvis set can no longer be cancelled by Jarvis

low

Shell/Sources/JarvisKit/Store/SetAsideNotices.swift:98-114 (no case for alarms.json, so the notice is left out), Shell/Sources/JarvisKit/Tools/Native/AlarmTools.swift:119-138 and 142-154 (cancel looks only at the alarms in Jarvis's own list).

Scenario: Jarvis has set a daily alarm at 07:00. alarms.json is damaged and is set aside at the next use. The owner asks Jarvis to cancel the alarm.

Run (same file and log): alarm_cancel answers 'Nothing was cancelled: Jarvis has set no alarms or timers. Those of the Clock app it cannot see.', by title and by time, while iOS still has 1. alarms_list does say 'iOS has 1 more of Jarvis whose title and time are lost.', but no tool can act on it. Notices: none. The alarm rings every day, and the answer points to the wrong app.

The iPhone adapter for alarms is not in this copy yet (only the port and the in-memory phone), so this bites once it lands.

Fix: add alarms.json to the texts in SetAsideNotices. In alarm_cancel, when nothing in the list matches and iOS has alarms the list does not know, say how many there are and offer to cancel those (with the same confirmation as any cancel) instead of saying that there are none.

# Suspicions that turned out to be handled

- Damaged rules file and an end before the review: the set-aside file is found in the folder again and tasks stay refused until the owner has reviewed.
- An unknown value or wrong type in a safety field of settings.json makes the file damaged; it never falls back to the default silently. Unknown runner or connection values fall to the stricter side.
- Rules unreadable before the first unlock: tasks are refused, and the file is read again at the unlock and at every activation.
- End between writing the history and removing the run's own file: the entry is not doubled.
- End between the temporary file and the rename, or a full disk in any step of a save: the old or the new content is there, and leftovers go at launch.
- A save racing with setting a damaged file aside: one lock per file.
- A scheduled run is written down before its first step; when that cannot be written, it does not start.
- A failed save of a skill or workflow is undone in memory and reported; both libraries refuse every write while their file cannot be read.
- Learned memory that cannot be read: the run does not start. A newer schema or damage: set aside and told. An ended run only makes Jarvis ask again.
- A single writer of the memory file and one run at a time, so app and scheduler do not overwrite each other.
- An interrupted workflow gets its finished sessions in Activity; an interrupted run is shown as 'Interrupted, Jarvis was closed'.
- A clock that is far ahead and set right: the schedule corrects itself; saves dated in the future run only at their own minute.
- Unreadable list of models (before the first unlock): nothing is deleted or fetched, and it is read again later.
- Ended while the pieces of a model are being joined: the next start goes on from any point, and the SHA-256 decides in the end.
- Requests of a cancelled or older download that iOS still runs are stopped at the next start, and their folders are removed.
- An import that was cut off leaves only a stray file, which is removed.
- A cancelled task cannot make the recovery delete a good model file: nobody cancels those tasks.
- Screenshots are held in memory only; an end leaves none on the disk.
- An unreadable Keychain is never overwritten with a fresh hub, and the hub cannot write a device list that it would refuse itself.
- A connection counter whose new block was not saved: fresh random bytes and the clock are mixed into every nonce, and a failed save closes all connections.
- A device waiting for confirmation is never loaded as confirmed after a restart.
- Keys are 'this device only': a backup on another phone brings the rules along, but no pairing and no runner key.
- A failed Keychain write of the runner key keeps it for this launch, and 'Open Jarvis' in the runner hands it over again.
- A restarted runner with its kept key brings a running Jarvis to the front instead of ending it.
- The runner's port after a kill: tried again after 1 to 10 s, never shared with a second runner.
- A command that may have reached the runner is never sent twice, and a late one is refused by its deadline.
- After a suspension no command that was decided before it is sent; the core takes a fresh look first.
- A left-over Live Activity, 'needs your OK' and 'Unlock to continue' are removed at launch; Stop on an old Live Activity starts nothing.
- App and widget extension share no file, app group or Keychain group, so there are no two writers of one file.
- A schedule that comes due while iOS wakes Jarvis for a finished download runs as designed and asks for background time.
- A paired device's removal that was not saved before Jarvis ended is a documented rest, not reported.
