# Ways into Jarvis: Siri, Shortcuts, voice, paired devices: second wave, 2026-12-24

One reviewer attacked what landed on 24 December in this area, across the borders of the single crates and screens; a second reader ran or traced every finding, tried to refute it and added what was missed. The line numbers are of the state of about 21:00 UTC. Where the second reader corrects a fix, the correction counts.

| Id | Severity | Finding | State |
|---|---|---|---|
| ENT-1 | medium | A workflow set to start "By hand" can be started by anyone who says its name to Siri, also at the locked phone, and by any shortcut, although its form says only a tap on Run now or a paired device starts it | fixed in `2a39a9ba` |
| ENT-2 | medium | The phrase of a workflow or a skill does not start it when the owner says it with the microphone on Ask: the words go to the model as a plain task, although Jarvis tells the owner to say it there | fixed in `2a39a9ba` |
| ENT-3 | low | Two workflows with the same word for Shortcuts: the automation only ever starts one of them, and nothing says so | fixed in `611cf63d` |
| ENT-4 | low | A shortcut that uses Jarvis's answer goes on with an excuse as if it were the answer: a refusal, a failure or "Jarvis is still working on it." is returned as the successful value of the action | fixed in `611cf63d` |
| ENT-5 | low | Stopping a task while the model is still loading is reported as a failure: voice says "I could not do that." instead of "Stopped.", and the result card, the Live Activity and a paired device say "Failed" | fixed in `611cf63d` |
| ENT-6 | low | When iOS started Jarvis before the first unlock after a restart, "Run Jarvis workflow" goes on being refused with "Jarvis cannot read its models yet. Unlock the phone and try again." on the unlocked phone, until Jarvis is opened once | fixed in `611cf63d` |
| ENT-7 | medium | The automation that the app recommends as the one that "always works" runs Jarvis without bringing it to the front, which the project's own research says must not be done | fixed in `2a39a9ba`; whether iOS then lets the run go on behind other apps is on the owner's list in docs/PHONE-TEST.md |
| ENT-8 | low | Siri reads a task's or a workflow's answer aloud although "Read answers aloud" is on Never, which is the default | fixed in `611cf63d` |
| ENT-9 | low | The red line on Ask and Workflows stays after its reason is gone: "Jarvis is already running a task." when that task is long over, "No model is installed yet." when the model is there | fixed in `611cf63d` |
| ENT-10 | low | "Ask Jarvis" with a blank text answers "Jarvis is already running a task." although nothing runs | fixed in `611cf63d` |
| ENT-11 | low | "Run Jarvis workflow" with a name can start another workflow that was once called that | fixed in dea7dee |
| ENT-12 | low | Started in the background by a Shortcut, voice believes that Jarvis is in front and tries to switch the microphone on | fixed in `611cf63d` |

## ENT-1. A workflow set to start "By hand" can be started by anyone who says its name to Siri, also at the locked phone, and by any shortcut, although its form says only a tap on Run now or a paired device starts it

`Shell/Sources/JarvisKit/Workflows/WorkflowLibrary.swift:206`, medium

**Scenario.** 1. The owner makes the workflow "Order lunch" (two task steps) and leaves When on By hand. The form says: "Starts only when you tap Run now, or from a device you paired."
2. The phone lies on the desk, either locked with Siri allowed on the lock screen, or unlocked and dark in Away mode.
3. Somebody in the room says "Hey Siri, run a Jarvis workflow". Siri asks "Which workflow?", they say "Order lunch". A shortcut the owner took from somebody can do the same with "Run Jarvis workflow" and that name.

**What happens.** The intent finds the workflow by its name whatever its trigger is and starts it with the owner's authority: the texts of its steps count as the owner's words and are typed without a question. On an unlocked phone Jarvis starts driving at once. On a locked phone the run waits and goes on by itself when the owner unlocks it to do something else. Only the actions that always ask still ask.

**What should happen.** A by-hand workflow starts only by a touch on the phone or from a paired device, as the form says and as the core documents its trigger ("Only when the owner starts it.").

**Proposed fix.** In WorkflowLibrary.find, leave workflows whose trigger is .manual out of the lookups by id and by name (lines 205-206), and let AppModel.runExternal answer that this one starts only by hand. Keys keep working, and so do schedule and phrase workflows by name (ScheduleNote tells the owner to use them that way). If starting by name is wanted for all, the sentence at WorkflowsView.swift:640 has to name Siri and Shortcuts instead.

**Test.** WorkflowTests: save a draft "Order lunch" with trigger .manual and one task step; expect library.find("Order lunch") == nil and library.find(saved.id) == nil. Both return the workflow today. No test calls WorkflowLibrary.find.

**Trace.** Root: (scratch copy) By reading, nothing run.
Promise: Shell/App/Jarvis/Views/WorkflowsView.swift:639-640; core/jarvis-skills/src/workflow.rs:107-109.
Entrance: Shell/App/Jarvis/Intents/RunJarvisWorkflowIntent.swift:13 (openAppWhenRun = false), 15-17 ("Which workflow?"), 20-21 (runExternal), no authenticationPolicy; the Siri phrase "Run a Jarvis workflow" in AskJarvisIntent.swift:35-37. docs/research/iphone/live-activity-free.md:105 and speech.md:111: the default policy lets such an intent run on the locked phone.
Then Shell/App/Jarvis/AppModel.swift:957-967 (runExternal) -> WorkflowLibrary.swift:201-206 (key, id, name; the trigger is never looked at) -> AppModel.swift:970-971 -> WorkflowRunner.swift:131 (origin defaults to .owner) and 208-210 -> JarvisCoordinator.swift:366 (remote and voice are false) -> core/jarvis-agent/src/session.rs:884-898 (the step's text counts as the owner's words).
No guard on the way: TaskCenter.beginWorkflow (273-279) checks only the rules, the slot and the model.
The intent's parameter text says "key, name or id", but no document says that by-hand workflows may be started by name (PLAN.md:151 keeps manual and external key apart). Known WF-11 is the same function and another defect (a switched-off namesake). Not tried on a phone.

**Second reader: confirmed, medium.** By reading, no test run. RunJarvisWorkflowIntent.swift:13 (openAppWhenRun false, no authenticationPolicy) and 19-22 hand any text to AppModel.runExternal (AppModel.swift:957-968). That checks only that rules and workflows can be read. WorkflowLibrary.find (WorkflowLibrary.swift:201-207) then returns a workflow by id or name without looking at its trigger. WorkflowRunner.start(id:) (131) runs it with origin .owner, so the texts of its steps count as the owner's words (core/jarvis-agent/src/session.rs:884-898). TaskCenter.beginWorkflow (273-279) looks only at rules, slot and model.

Broken promise: WorkflowsView.swift:640. Line 77 also lists "by hand" and "from Shortcuts" as two different ways. By hand is what a new workflow starts with (WorkflowDraft.swift:67), and the Siri phrase "Run a Jarvis workflow" (AskJarvisIntent.swift:35-37) is registered by the app without the owner setting anything up.

Against it: the intent's parameter text and Shell/README.md say "key, name or id" without exception, so app and form contradict each other. That does not refute it.

How bad: sending, paying, deleting, calling, posting, passwords and account changes still ask for a touch (core/jarvis-safety/src/gate.rs:16-21, 57-92). Unasked is that Jarvis starts driving the phone, opens apps and types the owner's own words. On a locked phone the run waits up to 30 minutes (core/jarvis-proto/src/policy.rs:212) and goes on by itself when the owner unlocks for something else. That the intent may run on a locked phone is Apple's documented default (docs/research/iphone/live-activity-free.md:105), not tried here.

**Second reader on the fix.** In WorkflowLibrary.find keep the lookup by key. For id and name leave out workflows with trigger .manual, together with the fix for WF-11 (only enabled ones). When the only match is a by-hand workflow, runExternal says so and names the way out ("“Order lunch” starts only by hand. Tap Run now, or let it start from Shortcuts."). Schedule workflows must stay reachable by name, because ScheduleNote (WorkflowsView.swift:94) tells the owner to use them that way and they have no key. Decide about phrase workflows in the same change: they can also be started by name at the locked phone, while their form (line 646) names only Ask and "Ask Jarvis". Correct Shell/README.md and the parameter's description. Test in WorkflowTests: find by name and by id gives nil for .manual, and still the workflow for .schedule and for a key.

## ENT-2. The phrase of a workflow or a skill does not start it when the owner says it with the microphone on Ask: the words go to the model as a plain task, although Jarvis tells the owner to say it there

`Shell/App/Jarvis/AppModel.swift:645`, medium

**Scenario.** A. 1. The owner makes a workflow with the phrase "goodnight". The form says "Type or say it on Ask, or tell Siri “Ask Jarvis”." and the card says "When you say “goodnight”".
2. The owner taps the microphone on Ask, says "goodnight", reads the row and taps Start.
B. The owner has the skill "Text Mom" with "Stay inside these apps" set to Messages ("While this skill runs, Jarvis does nothing in any other app."), says its phrase the same way and taps Start.

**What happens.** A. The workflow does not run. The model gets the one word "goodnight" as an order with the owner's authority and does what it makes of it. B. The words run as a plain task: neither the skill's instructions nor its limit to Messages apply. The same words typed on Ask, or given through Siri's "Ask Jarvis", start the workflow or the skill.

**What should happen.** A phrase the owner said and confirmed by touch does what the app says it does: it starts the workflow or the skill. Otherwise the app must not tell the owner to say it on Ask.

**Proposed fix.** In AppModel.confirmVoiceTranscript (line 663, the owner's touch on Start): when workflows.resolve(text) gives anything but .plain, call voice.discardTranscript() and ask(text), so the confirmed words take the same way as typed ones. The smallest alternative is to correct the sentences (WorkflowsView.swift:178 and 646, ActivityView.swift:115, SkillsView.swift:411 and 633). Hands-free requests stay plain words, as documented.

**Test.** VoiceUITests: with a seeded workflow whose phrase equals the scripted transcript, tap the microphone, then Start, and expect the workflow's run view. Today the plain run view with that task opens. If the choice moves into AskDesk, a JarvisKit test can check the same without a Mac.

**Trace.** Root: (scratch copy) By reading.
What the owner is told: WorkflowsView.swift:178 and 646; ActivityView.swift:115 ("Say “…” on Ask to run it."); SkillsView.swift:411, 633 ("Say"), 722-723.
Way: AskView.swift:421 (Start) -> AppModel.swift:663-664 -> core/jarvis-voice/src/session.rs:702-726 (on_confirmed, origin Phone) -> VoiceService.swift:506-513 (.phone becomes .owner) -> AppModel.swift:643-645: center.start(text, skill: nil, origin: origin, ...). Nothing between calls workflows.resolve.
Typed: AppModel.swift:497-500 -> AskDesk.swift:38-58 (resolve, then the workflow or the skill). Siri: AppModel.swift:604-614 resolves too.
docs/ARCHITECTURE.md:694 documents "plain words: skills and workflows are not matched for voice", so the screens contradict the design. VoiceUITests has two tests and neither is about a phrase. Not among VOICE-1..25; APP-6/UI-7 ("Try one") is another place.

**Second reader: confirmed, medium.** By reading. Start on the row (AskView.swift:421) -> AppModel.confirmVoiceTranscript (AppModel.swift:663-665) -> core on_confirmed (core/jarvis-voice/src/session.rs:702-726, origin Phone) -> VoiceService.swift:506-513 (.phone becomes .owner) -> startVoiceRun (AppModel.swift:643-653), which calls center.start(text, skill: nil, ...). Nothing on the way calls workflows.resolve. Typed words go through AskDesk (497-500) and Siri's through runAndWait (607-614); both resolve.

The screens promise the opposite: WorkflowsView.swift:178 and 646, ActivityView.swift:115, SkillsView.swift:411 and 633. docs/ARCHITECTURE.md:694 and the comment at AppModel.swift:640 write "the words run as they were heard" down as a decision, so code and design agree and the app's own texts mislead the owner. That does not refute it.

Medium: after a touch on Start the owner gets a model run with one word as its order instead of the workflow, and a skill's "Stay inside these apps" does not hold in that run. Risky steps still ask.

**Second reader on the fix.** In confirmVoiceTranscript resolve the text first.
1. A workflow, a choice or missing values: ask(text), and take the row away only when the answer does not keep the words (AskDesk.Answer.keepsWords), so a refusal loses nothing (compare VOICE-21).
2. A skill with everything filled in: pass its context with the voice start (center.start(text, skill: context, origin: .owner, voiceRequest:)), so "On it." and "Done." stay.
3. Do not start a workflow from inside startVoiceRun: voice would wait for a start that never comes and say "I could not do that." after 10 s (core/jarvis-voice/src/session.rs:889-903).
Hands-free requests stay plain words. Correct docs/ARCHITECTURE.md:694 afterwards. The "Talk to Jarvis" control takes the same way and is covered. Put the choice into AskDesk so that a JarvisKit test can check it, plus the proposed UI test.

## ENT-3. Two workflows with the same word for Shortcuts: the automation only ever starts one of them, and nothing says so

`Shell/Sources/JarvisKit/Workflows/WorkflowLibrary.swift:204`, low

**Scenario.** 1. The owner makes "Heating on" with When = Shortcuts and the word "arrive-home" (the example the field itself shows).
2. The owner makes "Lights on" with the same word. Both are saved without a word and both cards say "From Shortcuts: arrive-home".
3. In Shortcuts, the automation "When I arrive home" runs "Run Jarvis workflow" with "arrive-home".

**What happens.** Every time only "Heating on" starts (its id comes first in the alphabet). "Lights on" never starts; its page goes on telling the owner to make an automation with "arrive-home", which already exists, and says "Not run yet".

**What should happen.** Both run one after the other, or the owner is told when saving that the word is taken. For two equal phrases the core asks the owner which one is meant, and it hands back all workflows of a key for that reason.

**Proposed fix.** In WorkflowLibrary.warnings(for:) (line 161; the editor and the workflow's page both show it) add a line when forExternal(key:) holds another workflow than this one: “Heating on” uses the word “arrive-home” too, and only one of them starts. Or refuse it in save (line 264).

**Test.** WorkflowTests: save two enabled workflows with trigger .external and the key "arrive-home"; expect warnings(for: the second) not to be empty (or save to throw). Today it is empty and find("arrive-home") always gives the first.

**Trace.** Root: (scratch copy) By reading.
AppModel.swift:964 -> WorkflowLibrary.swift:204 (forExternal(key:).first). core/jarvis-skills/src/workflow_store.rs:209-224 returns every enabled workflow of the key, ordered by id.
No check when saving: WorkflowLibrary.swift:264-280 -> workflow_store.rs:110-140 -> workflow.rs:339-367 (looks at one workflow by itself); workflow_store.rs:171-187 (warnings only about skills).
Equal phrases: core/jarvis-skills/src/utterance.rs:5-7 and 58-69 (the owner's choice).
Texts: WorkflowsView.swift:180, 416, 432-433, 677-678. Not in docs/reviews: WF-11 is about a switched-off namesake, WF-21 about phrases that differ in a sign.

**Second reader: confirmed, low.** By reading. AppModel.swift:964 -> WorkflowLibrary.swift:204 takes forExternal(key:).first. The core returns every enabled workflow of the key ordered by id (core/jarvis-skills/src/workflow_store.rs:211-224), so it is always the same one. Saving checks each workflow by itself (WorkflowLibrary.swift:264-280, workflow_store.rs:91-141), and the warnings look at skill steps only (171-187). The second workflow's page goes on explaining the automation (WorkflowsView.swift:432-438). For two equal phrases the core asks the owner (core/jarvis-skills/src/utterance.rs:5-7, 58-69). The example in the field, "arrive-home" (WorkflowsView.swift:677), invites the collision. Nothing wrong is done; one workflow just never starts, hence low.

**Second reader on the fix.** A warning in both warnings(for:) overloads (WorkflowLibrary.swift:161 and 169) when forExternal(key:) holds a workflow other than this one. Compare with workflow.id, and for a draft with draft.id, not with the stand-in "draft". FormProblem.warning (FormProblem.swift:28-30) passes a line that does not begin with "step " through as a sentence, so it can be in the owner's words: “Heating on” uses the word “arrive-home” too, and only one of them starts. The page and the editor show warnings already (WorkflowsView.swift:440-443, 605-608). Give the same line for two workflows with the same name, because find() takes the first there too.

## ENT-4. A shortcut that uses Jarvis's answer goes on with an excuse as if it were the answer: a refusal, a failure or "Jarvis is still working on it." is returned as the successful value of the action

`Shell/App/Jarvis/AppModel.swift:619`, low

**Scenario.** 1. The owner builds a shortcut: "Ask Jarvis: when does my next train leave?", then "Send Message" with the result of that action to Mom.
2. The owner runs it. The task needs six steps with the model on the phone, several seconds each, so it takes more than 25 seconds; or Jarvis is busy with another task; or the task fails.

**What happens.** The action ends as a success with the value "Jarvis is still working on it." (or "Jarvis is already running a task.", or the sentence of the failed run), and Shortcuts sends that text to Mom. An automation with "Run Jarvis workflow" that was refused also ends as a success. The next actions of the shortcut run while Jarvis is still using the phone.

**What should happen.** When there is no result, the action ends with an error that shows the same words, so the shortcut stops there. The run in Jarvis goes on.

**Proposed fix.** Let AppModel.runAndWait and runExternal say whether there is a result, and let perform() in both intents throw an error with the same words (CustomLocalizedStringResourceConvertible) for a refusal, a timeout and an outcome other than success.

**Test.** Put the choice into JarvisKit as a small type (a value, or a problem) and test a refused start, a run past the limit and a failed run: each must be a problem. Today all three are the value. The intents themselves compile only on a Mac.

**Trace.** Root: (scratch copy) By reading.
AppModel.swift:604-622: 615-616 the refusal, 618-619 the limit of 25 s, 621 the summary whatever its status; 957-981: 962, 965, 973, 978, 979 the same for workflows.
Intents/AskJarvisIntent.swift:14-16 and Intents/RunJarvisWorkflowIntent.swift:20-22: every string becomes .result(value: summary, dialog: ...) of an intent with ReturnsValue<String>; neither ever throws.
Shell/README.md:480-483 and the comment at RunJarvisWorkflowIntent.swift:8-9 document that the intents answer "still running". That suits Siri's spoken reply; no document or review looks at the value that is passed on. Not tried on a phone.

**Second reader: confirmed, low.** By reading. AskJarvisIntent.swift:14-17 and RunJarvisWorkflowIntent.swift:20-23 turn every string into .result(value:dialog:) and never throw. The strings are a refusal (AppModel.swift:616, 962, 965, 973), "Jarvis is still working on it." (619), "... is still running in Jarvis." (978), or the summary whatever the status (621, 979). An automation whose workflow was deleted or switched off (965) therefore also ends as a success every day. Shell/README.md documents "still running" as the reply, but nobody decided that a next action may take it for the result. Harm needs a shortcut that passes the result on, hence low.

**Second reader on the fix.** Let runAndWait and runExternal return a small JarvisKit value (answer, refused, failed, still running) instead of a String. In both intents a refusal and a failed, blocked or cancelled run throw an error with the same words (CustomLocalizedStringResourceConvertible).

Two corrections of the proposal:
1. The time limit throws only in "Ask Jarvis", whose value is the answer. In "Run Jarvis workflow" it stays a success, because nearly every workflow with a task takes longer than 25 s, and an error would report a failure for every healthy automation and stop the shortcut although the workflow goes on.
2. "An outcome other than success" is too wide for workflows. One that ended at its own "Only continue if" step (Stopped, core/jarvis-skills/src/workflow.rs:215), or that went on after a failed step because the owner set it so (CompletedWithFailures), is a normal end and no error.
Test on the JarvisKit value.

## ENT-5. Stopping a task while the model is still loading is reported as a failure: voice says "I could not do that." instead of "Stopped.", and the result card, the Live Activity and a paired device say "Failed"

`Shell/Sources/JarvisKit/App/TaskCenter.swift:294`, low

**Scenario.** 1. The owner says "Hey Jarvis, turn off Wi-Fi". The model on the phone has to be checked and loaded first, which takes a while.
2. During that time the owner says "Jarvis, stop", or taps Stop in the run view or in the Live Activity, or stops it on a paired device.

**What happens.** The task stops, but it is reported as failed. Voice says "I could not do that."; the result card shows the red "Failed" with "Stopped before it began."; the Live Activity ends with the red "Failed"; the device shows "Failed: Task failed"; Ask keeps the red line "Stopped before it began.".

**What should happen.** The same as for a stop one moment later: "Stopped." from voice (ARCHITECTURE: "Stopped." is said when it has stopped), "Stopped" in the run view, the Live Activity and on the device, and no error on Ask.

**Proposed fix.** Give the stop its own case in TaskRunOutcome (or one named constant for its words at JarvisCoordinator.swift:409) and map it to Outcome(status: .cancelled) at TaskCenter.swift:294. In AppModel.swift:779-786 use that outcome instead of building .failed by hand, and set no setupError for it.

**Test.** PhoneModelsTests, in "Stop while the model is loading ends the task before it began" (line 499): add #expect(outcome.outcome.status == .cancelled). Today it is .failed.

**Trace.** Root: (scratch copy) By reading.
Cause: TaskCenter.swift:252-255 cancels the session -> JarvisCoordinator.swift:389 throws CancellationError -> 408-409 .notStarted("Stopped before it began.") (pinned by PhoneModelsTests.swift:511) -> TaskCenter.swift:294 .failed.
Voice: VoiceService.swift:389-391 and 421-427 -> core/jarvis-voice/src/session.rs:1021-1030 (only Stopped says "Stopped."). Rule: docs/ARCHITECTURE.md:678.
Run view: AppModel.swift:779-786 -> RunView.swift:246-251 and 272 -> Design/Components.swift:318 and 337. Ask: AskView.swift:82-91.
Live Activity: RunActivity.swift:102-106 and 125-131 -> RunLiveActivity.swift:65-68.
Device: RemoteControlService.swift:829-833 -> core/jarvis-remote/src/hub.rs:1445-1453 and 3030 -> RemoteControllerModel.swift:317 and 978.
A workflow stopped at that moment is right already (WorkflowRunner.swift:190).

**Second reader: confirmed, low.** By reading. cancelSession (TaskCenter.swift:252-255) cancels the task. While the model is being prepared, JarvisCoordinator.swift:408-409 turns the CancellationError into .notStarted("Stopped before it began."), and TaskCenter.swift:294 maps every .notStarted to .failed. PhoneModelsTests.swift:499-511 pins the words, not the status, so no test shows the opposite.

Voice gets .failed (VoiceService.swift:389-391, 421-427) and the core says "I could not do that." (core/jarvis-voice/src/session.rs:1021-1030; docs/ARCHITECTURE.md:678 says "Stopped." is said when it has stopped). The run view and the Live Activity show Failed (RunView.swift:246-272, RunActivity.swift:102-131). A paired device gets "Task failed" (RemoteControlService.swift:829-833).

AppModel.swift:779-786 also writes the words into setupError. They stand in red on Ask (AskView.swift:82) and, not in the report, on the Workflows tab (WorkflowsView.swift:43), also when the stopped session was a step of a workflow. The workflow itself is reported right (WorkflowRunner.swift:190). Activity gets no entry for such a run, so nothing wrong is kept. Low: the stop itself works.

**Second reader on the fix.** As proposed, but with a case of its own (for example TaskRunOutcome.stoppedBeforeStart) instead of comparing words. Its outcome is Outcome(status: .cancelled, ...). AppModel.taskEvent uses outcome.outcome for the run view instead of building .failed by hand, and sets setupError only for a real .notStarted. Extend the test at PhoneModelsTests.swift:499 with outcome.outcome.status == .cancelled (fails today), and check that voice's task end for it is .stopped.

## ENT-6. When iOS started Jarvis before the first unlock after a restart, "Run Jarvis workflow" goes on being refused with "Jarvis cannot read its models yet. Unlock the phone and try again." on the unlocked phone, until Jarvis is opened once

`Shell/App/Jarvis/AppModel.swift:1369`, low

**Scenario.** 1. The phone restarts at night. Before the owner unlocks it, iOS starts Jarvis in the background (for an automation, or because a model download ended).
2. Jarvis cannot read its list of models and notes the problem. iOS suspends it; it stays in memory.
3. The owner unlocks the phone and uses it without opening Jarvis.
4. At 8:00 a Shortcuts automation runs "Run Jarvis workflow" for a workflow with a task step.

**What happens.** The rules, the skills and the workflows are read again, but the list of models is not. The workflow is refused with "Jarvis cannot read its models yet. Unlock the phone and try again.", although the phone is unlocked, and every later automation in that process too, until the owner opens Jarvis.

**What should happen.** docs/PLAN.md:212: "after the first unlock everything works again without restarting the app". The comment in runExternal shows that this very case is meant to work ("The first unlock may have happened since the files were last read.").

**Proposed fix.** In runExternal, right after reloadSettings(), await phoneModels.library.start() (it does nothing the second time) and phoneModels.library.reloadIfBlocked() before the workflow is looked up and started; call reloadIfBlocked() from reloadSettings() as well, so the protected-data notification covers it.

**Test.** JarvisKit: open a ModelLibrary while its list cannot be read (as ModelLibraryTests.swift:701-708 does), make it readable, run what runExternal runs before a start, and expect PhoneModels.refusal(for:) == nil. The existing test (710-712) calls reloadIfBlocked() by hand, which in the app only happens when Jarvis comes to the front.

**Trace.** Root: (scratch copy) By reading.
AppModel.swift:474 -> AppModel+OnDeviceModel.swift:71 (library.start()) -> ModelLibrary.swift:229-232 and 249-252 (problem = unreadable, line 116).
After the unlock: the observer (AppModel.swift:438-444) and runExternal (957-959) call reloadSettings() (1358-1371), which re-reads the rules and, at 1369, skills and workflows only.
The one caller of ModelLibrary.reloadIfBlocked() outside the tests is AppModel+OnDeviceModel.swift:76-80, called only from sceneBecameActive (AppModel.swift:1310). The intent does not open Jarvis (RunJarvisWorkflowIntent.swift:13).
Refusal: WorkflowRunner.swift:143 -> TaskCenter.swift:273-275 -> AppModel+OnDeviceModel.swift:112-115 -> PhoneModels.swift:157.
Only Shortcuts is hit: the schedule needs a scene (JarvisApp.swift:104-106) and "Ask Jarvis" opens the app.
Not proven here: how often iOS starts Jarvis before the first unlock. Related: at a cold start the list of models is read in a Task and not in init like the other files, so awaiting it in runExternal also removes any dependence on whether the intent runs first.

**Second reader: plausible, low.** The code path holds, by reading. ModelLibrary reads its list once in start() (ModelLibrary.swift:229-252) and notes "unreadable". reloadSettings (AppModel.swift:1358-1371), called by the unlock notification (438-447) and by runExternal (959), reads rules, skills and workflows again but not the models. The only caller of library.reloadIfBlocked() in the app is phoneModelsBecameActive (AppModel+OnDeviceModel.swift:76-80), when Jarvis comes to the front. beginWorkflow then refuses (TaskCenter.swift:275, PhoneModels.swift:157). It is the only store that does not heal by itself, against docs/PLAN.md:212.

Not checkable here: whether iOS starts Jarvis (for an automation, or for ended downloads, JarvisAppDelegate.swift:7-17) before the first unlock. The research files do not say.

A relative without a restart of the phone: the list is read in a queued Task (AppModel+OnDeviceModel.swift:71), all other files in init. If the intent itself is the first to touch AppModel.shared, runExternal reaches the refusal without one suspension, before that Task has run, and answers "<model> is not installed. Download it ..." (PhoneModels.swift:167-184) although it is. Whether SwiftUI has created the model before that (JarvisApp.swift:7, a @StateObject value is made when first needed) cannot be checked here either. If not, every automation that finds Jarvis closed fails, and that would be medium.

**Second reader on the fix.** Do not await library.start() in the intent. After the list it also waits for the network state, the system's downloads and, for a file without a record, for reading several gigabytes (ModelLibrary.swift:265-291, 311-327), and an intent has about 30 s.

Read the list itself synchronously like the other stores (it is one small JSON file): split load() with a publish() out of start(), call it in startPhoneModels() before the Task, and again from reloadSettings() while problem != nil, with the rest (takeUp) in a Task. That covers the unlock notification, runExternal and the cold start.

Tests: ModelLibraryTests.swift:701-712 without the manual reloadIfBlocked() call, and refusal(for:) == nil right after the library was made, without awaiting anything.

# Found by the second reader

## ENT-7. The automation that the app recommends as the one that "always works" runs Jarvis without bringing it to the front, which the project's own research says must not be done

medium

Shell/App/Jarvis/Views/WorkflowsView.swift:94 with Shell/App/Jarvis/Intents/RunJarvisWorkflowIntent.swift:13 (openAppWhenRun = false). By reading; how it ends depends on the phone.

Scenario: 1. The owner follows the note and makes a time-of-day automation. Jarvis is not open and another app is in front. 2. iOS starts Jarvis in the background for the intent. runExternal answers after 25 s "... is still running in Jarvis." (AppModel.swift:978) and the intent's time is over. 3. From then on only the silent sound keeps Jarvis awake, and it was claimed from the background (KeepAlive.swift:147-167, 242-263).

What the project knows: docs/research/iphone/audio-keepalive.md ("What Jarvis must do", 2) says a task started from a Shortcut "must bring Jarvis to the front first", quoting Apple's engineer "ONLY activate your audio session in the foreground". continued-task.md rules 14 and 19 say the same.

What happens: when iOS refuses the session, Jarvis is suspended about half a minute later in the middle of the workflow and goes on only when the owner opens it after the notice "Jarvis was interrupted. Open it to go on." With notifications off, nothing is shown. The same research file also has reports where a mixing session could be started from behind, and docs/PHONE-TEST.md Q18 measures only a restart of the silence, not a first start from the background.

Fix: let the intent bring Jarvis to the front when the phone is unlocked and the workflow has a task in it (a foreground mode decided at run time), add this case to the phone test, and take "always" out of the sentence until it is measured.

## ENT-8. Siri reads a task's or a workflow's answer aloud although "Read answers aloud" is on Never, which is the default

low

Shell/App/Jarvis/Intents/AskJarvisIntent.swift:16 and RunJarvisWorkflowIntent.swift:22 give the summary as the dialog, which Siri speaks.

Scenario: 1. "Read answers aloud" stands on Never (ControlView.swift:137-148, default in JarvisSettings.swift:325). 2. The owner, or somebody in the room with the unlocked phone, says "Hey Siri, ask Jarvis" and "What did the doctor write?". The run ends within 25 s (a server or Apple's model, or two or three steps on the phone). 3. Siri says the answer, which can hold text from the screen. A workflow's answer is "Done." plus the last step's answer (core/jarvis-skills/src/run.rs:557-561).

What should happen: docs/ARCHITECTURE.md:680 rule 5 decides that what is spoken goes to the room. The answer is read only with the setting on, the phone unlocked and Jarvis in front (core/jarvis-voice/src/session.rs:1067-1084). On a locked phone nothing is read here, because a task waits there.

Fix: the dialog is a fixed sentence ("Done. The answer is in Jarvis.", for a problem its own words) and holds the answer only under rule 5's conditions. The value keeps the summary for Shortcuts. If Siri's spoken reply is wanted, the setting's text has to say so.

## ENT-9. The red line on Ask and Workflows stays after its reason is gone: "Jarvis is already running a task." when that task is long over, "No model is installed yet." when the model is there

low

Shell/App/Jarvis/AppModel.swift:134 (setupError). It is cleared only by the next start (499, 627, 644, 944) and shown in AskView.swift:82-91 and WorkflowsView.swift:43.

Scenario A: 1. A task runs. 2. The owner asks Siri for a second one; startRun (633) puts the refusal into setupError and the intent returns it as well. 3. The first task ends and the owner taps New task. dismissRun (699-705) leaves setupError, so both tabs say in red "Jarvis is already running a task." although nothing runs.

Scenario B, in the first hour: 1. The first request on Ask is refused with "No model is installed yet. Choose one in Control, On-device model." 2. The owner downloads and installs a model there. modelInstalled (AppModel+OnDeviceModel.swift:143-146) does not touch setupError. 3. Back on Ask the red line still says that no model is installed. ModelUITests.swift:134-151 goes this way but does not look at the line.

The same holds for "Your change could not be saved" (104) after a later save has worked.

Fix: runAndWait takes the words from the refusal itself, and a refusal given back to Siri is not put into setupError. Keep the refusal as a value instead of its text, and drop it when its reason is gone (sessionFinished and workflowFinished for busy, mirrorModels for the model, a successful save for the settings).

## ENT-10. "Ask Jarvis" with a blank text answers "Jarvis is already running a task." although nothing runs

low

Shell/App/Jarvis/AppModel.swift:615-617 with 633.

Scenario: a shortcut passes a dictation or clipboard text that holds only spaces or line breaks to "Ask Jarvis". center.start refuses with .emptyTask (TaskCenter.swift:191-192). startRun does not put that one into setupError (633), so runAndWait falls back to TaskCenter.Refusal.busy.description (616).

What happens: Siri and the shortcut say that a task is running. The owner looks for a task to stop and there is none.

Fix: return the refusal's own description ("There is nothing to do."), in the same change as the red line above, where runAndWait gets the refusal instead of reading setupError.

## ENT-11. "Run Jarvis workflow" with a name can start another workflow that was once called that

low

Shell/Sources/JarvisKit/Workflows/WorkflowLibrary.swift:205-206: the id is looked up before the name. An id is the lower-case form of the first name (SkillLibrary.swift:472-489) and stays when the workflow is renamed (WorkflowLibrary.swift:268-269). It concerns names of one word, because an id has hyphens where a name has spaces.

Scenario: 1. The workflow "Lights" (id lights) is renamed "Lights off". 2. The owner makes a new workflow "Lights" (id lights-2). 3. An automation or Siri runs "lights" in small letters.

What happens: "Lights off" starts. With a capital L no id matches and the right one starts. No screen shows an id, so the owner cannot see why. The fix noted for WF-11 (only enabled ones) does not cover it.

Fix: after the key look for the name first, and for the id only when no name matches. Test in WorkflowTests with these two workflows: find("lights") gives the one that is called Lights now.

## ENT-12. Started in the background by a Shortcut, voice believes that Jarvis is in front and tries to switch the microphone on

low

Shell/Sources/JarvisKit/Voice/VoiceService.swift:113 starts with scene = .active. AppModel.init tells voice the lock state (AppModel.swift:472) but not the scene, which comes only from RootView (JarvisApp.swift:97-99). For the rest of the app startBackground reads applicationState for exactly this start (AppModel+Background.swift:58-66: "A Shortcut or the Live Activity's Stop can start Jarvis in the background, and then there is no scene to report one.").

Scenario: 1. "Listen for Hey Jarvis" is on (it is off by default) and the phone is unlocked with another app in front. 2. An automation runs "Run Jarvis workflow" while Jarvis is closed. 3. voice.start() (AppModel.swift:473) tells the core "active", and it arms the wake word (core/jarvis-voice/src/session.rs:1299-1358).

What happens: the shared audio session is switched to play and record and back (AudioSessionCoordinator.swift:219-228, 322-348) in the moment the run needs it to stay awake. iOS refuses the microphone from the background (docs/PLAN.md:18), and Control then shows "The audio session could not start (...). Voice is paused." (VoiceService.swift:535), which stays (VOICE-12).

Fix: set voice's scene in the same switch in startBackground(). voice.start() runs later in its Task, so that is in time.

# Suspicions that turned out to be handled

- Two starts in the same second (schedule, device, Siri, Ask): the slot is taken synchronously on the main actor, the second one is refused with words.
- A start between two steps of a workflow: refused, the workflow keeps its slot until its end.
- A start during a question or confirmation: refused as busy, the open prompt is not touched.
- A start in the moment a task ends: the slot is held until memory is saved and every event was delivered, and open prompts are withdrawn before a new start is possible.
- A stop that comes while a start is being handed out is not lost: voice and remote control queue it until the session exists.
- The Stop button of the Live Activity stops only the run whose id it carries, never a later one.
- Controls, the widget and the links bring no text; they open Ask, and a push-to-talk transcript waits for a touch on Start.
- A web page or another app cannot open jarvis://type: the scheme is not registered, and only two exact links are accepted.
- The return links of Shortcuts count once, only with the random token of a run that waits, and what they bring is data.
- Notifications have no action buttons; a tap only opens what runs. Texts are fixed sentences, apart from the owner's own Notify step.
- The Live Activity has no field for a task's content.
- Answers are bound to the id and the kind of the prompt on screen; a sheet that is swiped away declines.
- A paired device can answer only the confirmation it was shown, once, never a phone-only or never-remote one, and never sees a question to the owner.
- A device waiting for confirmation gets nothing but "waiting"; a pairing offer is used up by one device, which holds no permission until the owner confirms it by touch.
- A device's cancel names a task; removing a device stops only the task it asked for.
- A failed save of remote control's state pauses it before anything reaches a device.
- Text from a device or from voice without a touch is never the owner's words: no unasked typing, no learned routine, no counting on one.
- For a device's or voice's skill only the skill's stored instructions count as the owner's words, not the values that came along.
- Voice never answers a question. Answers are read aloud only when the setting allows it, on an unlocked phone with Jarvis in front.
- A voice start is never mistaken for another entrance's start; a late start after the time limit is stopped.
- Slow loading of the model does not trip voice's start timeout.
- "Jarvis, stop" by anyone in the room, and a paired device stopping the owner's task: documented, the safe direction.
- Siri and Shortcuts text counting as the owner's words is an open decision of the owner (CHECKLIST), so it is not reported.
- Siri with an unclear match runs the plain words, and the steps of a workflow started by a device are the owner's text: both documented.
- Private text on the lock screen through "Run Jarvis workflow": a session cannot finish while the phone is locked, and after 25 s the answer is only "still running".
- The schedule checks that nothing blocks it, and writes the fire to the disk, before it marks a minute as run; while its record cannot be read, nothing fires.
- Before the first unlock every start is refused with words, no unreadable file is overwritten, and rules, skills, workflows, the schedule record and remote control come back after it (only the model list does not, reported).
- A skill that was edited or switched off between the match and the start is refused; only an exact, unambiguous match runs without asking.
- A skill saved from Activity has no instructions of its own; the routine behind it can come only from the owner's own task.
- "Run again" uses the skill of that very session. On a voice task it is documented as the owner's touch, on a device's task it is known (APP-11, UI-12).
- A confirmation bound to an older identical prompt: only through a rare race, and then the remote approval is ignored, so it fails on the safe side.
- Every start leaves Away mode and puts the brightness back; going dark again after a task is an open item in CHECKLIST.
- A run that starts under an open sheet is known (UI-4, APP-15), a workflow that starts over a finished result too (WF-1, APP-3).
- Native tools and Shortcuts in a device's or voice's task ask on the phone for arguments that are not the owner's words, and each Shortcut has its own first-use question.
- Whether iOS lets the silent sound start from the background for a workflow started by a shortcut can only be answered on the phone; Jarvis tries again every 2 s and tells the owner by notification.
