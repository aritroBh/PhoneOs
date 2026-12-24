# Skills and workflows: second reader, 2026-12-24

Somebody who did not write `skills-workflows.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `skills-workflows.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| WF-17 | medium | "Only continue if" below "Ask you" is preset to the last task, not to the answer: the owner says No and the task runs | reported |
| WF-18 | high | A single character is never part of a learned routine's key: "offset to -5" replays "offset to 5", "Search for C++" replays "Search for C" | reported |
| WF-19 | medium | Symbols at the edge of a value are lost without a question: 5% becomes 5, @sam becomes sam, €15 becomes 15 | reported |
| WF-20 | medium | An emoji is not in the key: the request with another emoji replays the first one | reported |
| WF-21 | medium | Phrases that differ only in a sign are the same phrase: "volume +" also runs for "volume -" | reported |
| WF-22 | low | With the proposed fix alone a clock that was ahead by exactly the time to the next run still loses that run | reported |
| WF-23 | low | A workflow saved while the clock was ahead never runs until that date, while the list says "Next run tomorrow" | fixed in `1be5a9d` ("saved" later than now is no reason to skip a minute) |
| WF-24 | medium | A run that starts while an editor is open is probably invisible, and so is its question (needs a check on the Mac) | reported |

**WF-17.** Shell/Sources/JarvisKit/Workflows/WorkflowDraft.swift:202 (form: Shell/App/Jarvis/Views/WorkflowsView.swift:577 and 807-815), medium: a new "Only continue if" step is preset to "That worked", also directly below an "Ask you" step, where it reads as if it meant the answer. It means the last task (core/jarvis-skills/src/run.rs:353-356 and 535). Steps [Task "Check the weather", Ask you "Text Sam that I walk?", Only continue if (preset), Task "Text Sam I'm walking"]: the owner taps No and the last task starts anyway (a send still asks). With the question as the first step the owner taps Yes and the run stops with "the last step succeeded" did not hold. Ran both in the core; warnings are empty. Fix: preset "You said yes" when the step before is Ask you, and warn about a result condition with no task or skill step before it and a yes condition with no question before it.

**WF-18.** core/jarvis-memory/src/intent.rs:153-165 with 255-258, as serious as the replay finding: a single character is never a slot, so its sign is simply lost from the exact key. "Set the offset to 5" is learned, then "Set the offset to -5" replays it and types "5": no model call, no question, "Done (saved routine).". In the same way "Search for C" is replayed for "Search for C#" and "Search for C++". Ran it.

**WF-19.** core/jarvis-memory/src/intent.rs:127-150 and 369: other symbols at the edge of a value are lost without a question: "5%" is typed as "5", "@sam" as "sam", "€15" (after learning "$15") as "15", "are you home?" as "are you home"; "Search for C#" after "Search for C++" types "C"; "Convert 50 $ to €" after "Convert 50 € to $" types "50 $ to". Ran them all. A fix limited to signs and currency before digits leaves most of these.

**WF-20.** core/jarvis-memory/src/intent.rs:127-150: text without a letter or digit is not in the key at all. After "Write (thumbs-up emoji) in the note" the request "Write (heart emoji) in the note" finds the same key "write in note" and replays the thumbs-up. One question comes, saying the text is not from the request; with Yes the wrong emoji is written and the run ends as a success. Ran it.

**WF-21.** core/jarvis-skills/src/text.rs:28-69 and core/jarvis-skills/src/workflow_store.rs:191-207: phrases that differ only in a sign are the same phrase. A workflow with the phrase "volume +" also runs for "volume -" and "volume", one with "freezer -20" runs for "freezer 20"; skills behave the same. The match counts as exact, so nothing is asked; only when both phrases exist does the app ask which one. Ran it. A lone + or - does not stand before a digit, so the tokeniser change proposed for the replay finding does not cover it: a lone sign at the end of a phrase must count as a word.

**WF-22.** Shell/Sources/JarvisKit/Workflows/WorkflowScheduler.swift:156: with the fix proposed for the clock finding alone, a clock that was ahead by exactly the time to the next run still loses that run. Daily 07:35, the date set one day ahead, the workflow fires, the date is set back: the next day at 07:35 firedSlot equals that day's slot and the run is refused. Drop the slot together with the clamped minute.

**WF-23.** Shell/Sources/JarvisKit/Workflows/WorkflowScheduler.swift:159: a workflow that was saved or switched on while the clock was ahead has updatedMs in the future. After the clock is corrected, every run counts as "saved after that minute" and is refused until that date, while the list says "Next run tomorrow". Unlike the clock finding, saving it again heals it. Fix: compare with the smaller of updatedMs and now, or treat an updatedMs later than now as unknown.

**WF-24.** Shell/App/Jarvis/JarvisApp.swift:66-80, plausible, depends on SwiftUI and needs a check on the Mac: a schedule, Siri or a paired device starts a run while an editor or another sheet is open in a tab (WorkflowsView.swift:65 and 389, SkillsView.swift:100 and 368). The root's cover probably cannot appear over the sheet, and the root's question sheets are switched off as soon as showingRun or showingWorkflowRun is true, so a confirmation or question stays invisible until the owner closes the editor: a task's question is declined after 600 s, a workflow's question blocks everything. Fix: close open sheets first, or show questions from the topmost presented view.

## The findings in `skills-workflows.md`

**WF-1. The run view cannot be left when a workflow without a task starts while a finished task's result is still on screen** confirmed, high.

Traced to the end, no guard found. `.workflowStarted` (AppModel.swift:734-738) replaces `live` with an empty LiveRun and sets showingWorkflowRun, but leaves showingRun true; `.workflowFinished` (739-741) touches neither. RunView.swift:89 then shows only Stop because `live.result == nil`, and stop() (AppModel.swift:633-639) has nothing to stop. dismissRun() has two callers, both in the other branch (RunView.swift:113 and 119). The workflow's cover waits for `!showingRun` (JarvisApp.swift:72-75), and a full-screen cover cannot be swiped away. TaskCenter.beginWorkflow (TaskCenter.swift:249-257) refuses only while a session or workflow runs, not while a result is open. A workflow with a task step escapes, because `.sessionStarted` fills `live` and a result follows; Notify, Wait and Ask-you workflows do not. I also checked the other way into this state: every session ends with a `.finished` or `.notStarted` result, so the workflow is the only door. No test starts a workflow over an open result. Ways out today: kill the app, or start a task from Siri or a paired device.

Fix: RunView.swift:89: show Stop while `live.isRunning || model.isRunning`, otherwise New task, with Run again only when `!live.task.isEmpty`. Put the decision into JarvisKit (`LiveRun.canLeave(isBusy:)`) so Linux can test it. In `.workflowStarted` reset `live` and the viewer only when showingRun is false: today the unread result of the finished task is thrown away; if it is kept, the owner can still read it, and New task leads to the workflow's view because showingWorkflowRun is still true. I would not set `showingRun = false` in `.workflowStarted`: that closes one cover and opens another in the same update, and JarvisApp.swift:57-59 says a cover cannot start while a sheet is still closing. New task causes the same swap, so check on the Mac that the workflow view really comes up, or show both from one `fullScreenCover(item:)`.

**WF-2. Looking for learned flows parses the whole memory once per finished task and per flow on the main thread: the app freezes longer the more it has learned** confirmed, high.

Traced and measured. AppModel is on the main actor and refreshPromotable (AppModel.swift:822-832) is synchronous. refresh() (1325-1333) runs at launch (JarvisApp.swift:103), after every task (733) and workflow (741) and from Activity; promote runs the search once more (811). learnedFlowID (SkillLibrary.swift:413-423) calls promoteFlow for every flow that is not a skill yet, and core/jarvis-ffi/src/skills.rs:224-243 parses the whole memory in every call. A task text without a flow is searched again for every repeat, because `result[record.task]` stays nil. My own run of the same core calls (release build, Linux, small six-tap flows): 10 flows and 10 records 33 ms per refresh, 25 and 25 0.44 s, 50 and 50 3.3 s (2,500 parses, extrapolated from 5 records). The reviewer's flows were twice as large and took about four times as long. The cost grows with the third power; only the caps of 200 flows and 200 records bound it. An iPhone was not measured. The session driver runs elsewhere, so a task goes on acting while Stop and the confirmation sheet do not react.

Fix: One core call that parses the memory once and answers for all texts, for example `learned_flows(memory_json, flow_ids, tasks)` beside promote_flow, called off the main actor; only assign the result there. Pass the distinct task texts, so that texts without a flow are searched once as well. The test should count parses (or calls through an injected promoter), not milliseconds: CONTRIBUTING asks for counted work, never wall-clock time.

**WF-3. A replayed flow types a number without its sign: the second "Text +491701234567 saying hello" goes to 491701234567, and "20C" replays the flow learned for "-20C"** confirmed, high.

Ran it through whole agent sessions (scripted phone with a plain value field; learn once, then ask again with an empty model script). "Set the freezer to -20 degrees" asked again types "20", asked with -18 it types "18": no model call, no question, Success "Done (saved routine).". "-20C" followed by "20C" types "-20" after one question. "Call me back at +491701234567 on the form" followed by +4915112345678 types the number without the +, and the question does not show the number. "Set the alarm offset to +5 minutes" followed by -5 types "5" without a question. The cause is as described: core/jarvis-memory/src/intent.rs:127-150 makes every symbol a separator, 153-165 drops it from the key, 369 cuts the value from word to word, and recorder.rs:306-311 forgives the difference because `outer` trims both sides. tests/intent.rs:98-103 pins only a dropped "!" and quotes. Tasks inside a workflow count as the owner's words (JarvisCoordinator.swift:273), so a daily workflow sets the wrong value from the second day on with nobody watching. Scratch tests: (scratch copy) and verify_symbols.rs.

Fix: The proposal is right for signs but too narrow, and one part of it is wrong. (1) In words() of intent.rs and of jarvis-skills/src/text.rs together (text.rs:307-318 tests that they agree): a symbol at the outer edge of a word, or standing alone (+ - − % $ € £ # @, emoji), belongs to the text, in the span and in the normal form. A dash between two words and sentence punctuation stay separators. A rule for signs before digits alone leaves 5%, @sam and C++ (see missed). (2) recorder.rs:306-311: compare exactly, and when the key cannot give the typed text back, learn no flow at all. Storing it unslotted, as proposed, puts the literal under a key without the symbol, which is exactly how the -20C flow answers for 20C. (3) Drop stored flows whose typed literal holds a sign or symbol that their key lacks.

**WF-4. A scheduled workflow runs twice when something other than the scheduler started it at that time (the Shortcuts automation the app itself recommends, or Run now)** confirmed, medium.

Traced. Only tick() marks a minute as fired (WorkflowScheduler.swift:206-211). due() (145-162) looks at fired, firedSlot, firedThrough and updatedMs, never at the last run; record_run changes only runs, last_run_ms and last_outcome (core/jarvis-skills/src/workflow_store.rs:150-165). Run now (AppModel.swift:881-890), Shortcuts (895-917; RunJarvisWorkflowIntent.swift:13 does not open the app) and paired devices (RemoteControlService.swift:681-686) all call the runner directly. The 20-second loop, or the check when Jarvis becomes active, then starts it again within the 15-minute window. The advice to add the automation stands in the workflow list, on the workflow's page and in its form (WorkflowsView.swift:97, used at 56, 433 and 676), so owners who follow it hit this every time Jarvis is open or is opened within 15 minutes. The test waitsWhileBusy uses another workflow as the blocker and does not pin it.

Fix: As proposed: `markStarted(id:at:)` takes the due entry of that id and marks it, called from AppModel.taskEvent(.workflowStarted(slot)) with slot.workflowId. It covers every kind of start, does nothing extra for tick()'s own start, and a start before the minute rightly marks nothing. The other order needs its own check: Jarvis is open, the scheduler runs a short workflow at 08:00:02, it ends, and the automation starts it again at 08:00:05. In runExternal, answer that it has already run when the scheduler fired this workflow within the last minute or two.

**WF-5. Renaming or removing a {slot} in a skill's phrase leaves the old value required for ever: the skill asks for it on every use and no screen can remove it** confirmed, medium.

SkillLibrary.swift:302-305 adds every old parameter again. Ran the core: "lights out" matches with score 1000, exact, missing ["who"]; context() gives MissingParams. WorkflowLibrary.swift:244 turns that into askArguments; the values sheet offers only Cancel and Run (AskView.swift:349-356) and the form has no field for parameters. Any text gets past the sheet, but it then stands in the prompt. From Siri the words run without the skill (AppModel.swift:550-557), so without its guidance and its app limit. SkillTests.swift:36-55 runs exactly this edit and expects the old parameter to stay ("a declared parameter without a slot is kept"), so the test pins the data but not that the owner is stuck with it. A second way in: two phrases that name the same value differently ("text {contact} {message}", "tell {person} {message}") ask for both names, and renaming one to match does not help.

Fix: In SkillLibrary.save, a Written skill gets exactly the slots of its new phrases as parameters (a name that is still there keeps its description and requiredness); drop line 305 for that kind. Comparing with the old phrases, as proposed, does not heal a skill already in this state, because its present phrases no longer contain the slot. Nothing else is lost: parameters come only from slots or from promoting a flow, and only Written skills can be edited (SkillsView.swift:361). Change the expectation in SkillTests.swift:55. Do it together with the finding about choosing another skill, or a saved step keeps a value for a parameter that is gone.

**WF-6. An "Ask you" step waits for ever: everything else is refused meanwhile, and after one hour even a Yes ends the run as failed** confirmed, medium.

askYesNo (HumanPromptBroker.swift:116-125) has no limit and WorkflowRunner.swift:207 adds none; questions inside a task end after 600 s (DriverConfiguration.swift:74, SessionDriver.swift:380 and 400). Ran the core: a Yes after 3,600,000 ms starts the next task, after 3,600,001 ms or 8 hours the run ends Failed, steps_run 1, "The workflow ran out of time." (run.rs:342-346). Until then TaskCenter refuses tasks and workflows (TaskCenter.swift:181-184, 249-251), and tick() returns nil at every check until the other workflow's 15-minute window is over. The owner is not trapped: No, swiping the sheet away and Stop workflow all end it (WorkflowsView.swift:938-949).

Fix: As proposed: run the question in a child task and race it against the smaller of 600 s and what is left of the hour, using the runner's injected sleep and clock so the test needs no real time. When the limit passes, cancel the child: the broker withdraws the prompt by its id, and the existing catch (WorkflowRunner.swift:210-212) already turns that into a No, because the run itself is not cancelled.

**WF-7. Slot values of a skill lose their sign and symbols: "+49 170 1234567" becomes "49 170 1234567", "-5" becomes "5"** confirmed, low.

Ran the matcher: "call +49 170 1234567" gives number "49 170 1234567"; "set the thermostat to -5" gives "5", also when the slot stands in the middle ("to -5 in the kitchen"); "$20" gives "20", "C++" gives "C", "text mom are you home?" gives "are you home". matcher.rs:425-427 cuts from the first word's start to the last word's end. The task line keeps the owner's words, so the prompt contradicts itself (Task against Details, core/jarvis-agent/src/prompt.rs:334-362). Values typed into the values sheet or a workflow step are not cut. Low, because the model still sees the right text above.

Fix: The same tokeniser change as for the replay finding covers +, -, $, % and ++ for every slot, not only the first and the last. For the last slot also keep a "?"; the dropped "!" is pinned by tests/matcher.rs:78-81.

**WF-8. A save, switch-off or delete that could not be written stays in force until the app restarts and then reverts; a second Save makes a second copy that also runs** confirmed, low.

Read through. mutate changes the live store before it writes and never restores it (WorkflowLibrary.swift:330-351, SkillLibrary.swift:445-461), and refreshWorkflows() then shows that state. The switch in the list drops its error (WorkflowsView.swift:151). The delete error is drawn only inside the workflow's content (479-481) while the page already says "This workflow is gone." (369-376). The form keeps draft.id == nil (686-694), so the second Save finds "morning" taken in memory and picks "morning-2" (WorkflowLibrary.swift:270-275). One correction: the change does not always revert at the next launch. The next change that can be written, for example the run count after any workflow, writes the refused one too, so a delete that was reported as failed can become final. Low because it needs a full disk or a write error.

Fix: As proposed in both mutate functions: take the store's JSON before the change and put the old store back when the write fails, or change a copy and make it the live store only after the write. Show the switch's error, and draw the delete error outside the content. Test with a library whose folder cannot be created.

**WF-9. A workflow whose waits add up to an hour is saved without a word and then always fails at the wait** confirmed, low.

Ran the core: validate Ok, warnings empty. The second 30-minute wait is accepted only if no time at all has passed; one millisecond later the run ends Failed at step 3, "the wait would run past the workflow's time budget", failed_step Some(2). [Wait 29 min, a 3-minute task, Wait 29 min] fails in the same way, and a sum of the waits would not catch that one. warnings() (workflow_store.rs:171-187) looks at skill steps only; the hour is run.rs:77-86, the refusal 460-469. With "Go on" the wait is skipped and the steps after it run too early.

Fix: Better than a warning: do not count the waits the owner wrote against the hour (add the workflow's own Wait steps to max_total_ms when the run is created). Then both examples work. If the hour is meant to bound how long other tasks are refused, keep it and warn from the step where the waits up to and including it reach `RunLimits::default().max_total_ms`, and also when a task or question stands between waits and only a few minutes are left. The list is headed "Will fail when it runs" (WorkflowsView.swift:524), which fits.

**WF-10. Choosing another skill for a step keeps the old skill's values: the step always fails and the form has no field to clear them** confirmed, low.

The chip sets only skillId (WorkflowsView.swift:827-831), the fields shown are those of the chosen skill (833-842), and WorkflowDraft.swift:253-254 sends every value that is not empty. Ran the core: the warning is "step 1: the skill \"lights-out\" has no parameter \"who\"", and the run fails at that step with the same text. The form does warn, but only choosing the old skill again or removing the step helps.

Fix: `StepDraft.choose(skill:)` in JarvisKit sets skillId and keeps only values whose name is a parameter of that skill; call it from the chip. Do the same pruning when the form opens a saved step, because a skill edited later (see the slot finding) leaves such values behind too.

**WF-11. A switched-off workflow hides the one that is on with the same name from Shortcuts** confirmed, low.

find() (WorkflowLibrary.swift:203-209) skips disabled workflows only for the external key; for the id and the name it returns the first one in id order, switched off or not. The run then starts and ends at once with "The workflow is disabled." (run.rs:409-410), and finish() writes a failed run to Activity each time. The answer in AppModel.swift:903, "There is no workflow ... (or it is off)", shows that a switched-off one was meant to count as not there. No test covers find().

Fix: Look only among enabled workflows for the id and the name. A name that belongs only to a switched-off workflow then gets the existing answer from AppModel.swift:903 and leaves no failed run behind.

**WF-12. A phrase like "turn {state} the lights" can be saved but never matches "turn off the lights" or "turn on the lights"** confirmed, low.

Ran the matcher: no match for "turn off the lights", "turn on the lights" and "switch on wifi" (phrase "switch {state} wifi"); "turn {device} off" and "turn the lights {state}" do match. The phrase is compiled chunk by chunk between the slots (skill.rs:239-246), so it keeps the word "turn", while in the request "turn off" becomes "disable" (text.rs:78-106), and matcher.rs:355-357 rejects it. The form accepts the phrase without a hint.

Fix: Smaller than matching unmerged words: when a slot directly follows a word that begins a two-word EQUIVALENT_PHRASES entry, also compile the phrase with the slot filled by that entry's second word, and remember the value ("turn off the lights" with state = off, "turn on the lights" with state = on). The phrase itself stays, so "turn {device} off" works as before.

**WF-13. With "go on after a failure" a failed step is shown as done in the workflow's result** confirmed, low.

Ran the core: for [A switched off, B missing, Notify] the first effect is Notify at step index 2, then CompletedWithFailures, steps_run 3, failed_step Some(0). moveTo (WorkflowRunner.swift:274-286) marks both passed steps done, and finish() corrects only failedStep (248-250). For [Notify, A, B] the outcome is steps_run 3, failed_step Some(1), and B stays pending, shown as "not run" (WorkflowsView.swift:278). The summary line is right, only the chain is wrong.

Fix: As proposed: a passed step without its own mark becomes done only when it is a stopUnless step, otherwise failed; the same in finish() for steps below outcome.stepsRun that are still pending. Also call markCurrent(.failed) where TaskCenter refuses the session (WorkflowRunner.swift:195-197): that branch sets no mark, so with "Go on" a refused task is shown as done too.

**WF-14. After the phone's clock was ahead for a moment, a scheduled workflow stays silent until that date** confirmed, low.

Traced. mark() never replaces a later minute (WorkflowScheduler.swift:79-83), due() refuses while the stored minute is later or equal (154), and entries go only when another workflow fires after theirs was removed (177-194). Switching off and on or saving again changes nothing. Deleting it and making it again under the same name gives the same id and so the same entry. The list still shows a next run, because that text does not look at the scheduler. clockSetBackDoesNotRefire (WorkflowTests.swift:505-526) checks only that nothing fires a second time on the same day.

Fix: In due() and tick(), set a stored minute (and firedThrough) that lies after now to now, as proposed, and also drop that entry's firedSlot. Otherwise a clock that was ahead by exactly the time to the next run (one day for a daily workflow) still loses that run, because line 156 finds the same local slot. The existing test stays green: 07:35 of that day is still not after 07:40.

**WF-15. "Next run" is an hour off across a daylight-saving change** confirmed, low.

core/jarvis-skills/src/schedule.rs:53-69 counts minutes on the wall clock; NextRunText.format (WorkflowsView.swift:168-170) adds them as elapsed seconds. Checked by hand: 7 March 2026, 20:00 EST plus 690 minutes is 08:30 EDT, while the scheduler compares local hour and minute and runs it at 07:30. Only the text is wrong, in the list (137-138) and on the workflow's page (426-427).

Fix: As proposed: take the day offset from (local minute now + minutes) / 1440, format the schedule's own hour and minute through Calendar on that day, and move NextRunText into JarvisKit so that Linux tests it with a New York calendar.

**WF-16. With a Buddhist or Japanese system calendar 29 February and 1 March share one schedule slot: the second day's run is skipped** confirmed, low.

LocalTime.init(date:calendar:) (WorkflowLibrary.swift:387-396) passes the calendar's own year to the Gregorian daysFromCivil (411-419), and AppModel.swift:933 uses the default `.current`. Checked the arithmetic: (2571, 2, 29) and (2571, 3, 1) both give 219570. The slot of 1 March then equals the one that fired the day before, and WorkflowScheduler.swift:156 refuses it for the whole window. I found no other date arithmetic on the calendar's year in the shell.

Fix: As proposed: take year, month and day from `Calendar(identifier: .gregorian)` with `calendar.timeZone`. Weekday, hour and minute may stay as they are.
