# What the owner asked for and nobody was building: 2026-12-24

One reader compared the plan, the checklist and the owner's requests with the code and walked through one day with the product. The numbers 1 to 16 are those of the report below; 17 to 23 come from its second part, "One day".

| Id | Severity | What | State |
|---|---|---|---|
| GAP-1 | high | The result never reaches the owner: no notification, no spoken answer, nothing brings Jarvis back | fixed: (c) the result in a Notify step: fixed in 0c7224f6 (`WorkflowResultTests`, `a_notification_says_what_came_out`); (a) the notification is in `9c8016f`; (b) Jarvis back in front: fixed (`AfterRunRuleTests`, `ComeBackTests`), not seen on a phone yet |
| GAP-2 | high | A run that begins in another app stops with a needless question, or ends at once when that app is on "Never" | small half fixed in 21c99dea (`UnaskedRunTests`): schedules, automations, paired devices and all steps of a workflow begin on Jarvis's own page. Medium half, spoken tasks: an app on "Never" that they do not mean is left for the Home Screen, unread (`front_app_by_chance.rs`, `deniedAppBehindTheTask`); open: any other app is still read at the first look, so leaving it asks |
| GAP-3 | medium | An answer cannot be read again, and a run leaves no record of its steps | fixed: the answer in `66df0218`, the steps in `a80d485c` (`RunLogTests`): a page for each of the last 50 tasks |
| GAP-4 | high | A workflow or a paired device takes the phone out of the owner's hand without a word | fixed (`BeforeRunTests`, `UnaskedRunTests`): a notification 10 s ahead with Stop, or the time counted down on Jarvis's own page; then that page first (GAP-2, 21c99dea), and from there the Live Activity and the sound |
| GAP-5 | medium | An app whose screen has no readable elements cannot be used (same work as IPH-18) | open, open |
| GAP-6 | medium | Away mode ends with its first task: the screen lights up and the phone locks itself | fixed (`ComeBackTests`: a workflow of two tasks in Away mode; the Auto-Lock line in `testAwayModeEnterAndLongPressExit`); whether iOS keeps the screen dark under other apps: S7 |
| GAP-7 | medium | A schedule that was missed leaves no trace | fixed in 05e77d0b (`MissedScheduleTests`; UI test `testMissedScheduleRunsWithATouch`) |
| GAP-8 | medium | The visible cursor is behind the app it points at | a workflow's page has the Live view of its task since efaa963f (`RunCoverTests`); open: a cursor over the other app |
| GAP-9 | medium | "When you say goodnight" does not work when you say it | fixed in `2a39a9ba` (the microphone on Ask, ENT-2) and `b9ddd876` ("Hey Jarvis, goodnight": `HeardPhraseTests`; it asks everything anew: `WhoseRequestTests`, `first_use_links_tools.rs`); how the iPhone writes the phrase: PHONE-TEST.md |
| GAP-10 | medium | Remote control: the controller cannot start skills or workflows, and nothing scans the QR code | the code is scanned, and a phone in the list says what it needs, since e7b65872 (`PairingScanTests`; on a phone: PHONE-TEST.md); skills and workflows are started from the controller since 1866d88a (`ControllerCatalogTests`); open: a controller that is no iPhone |
| GAP-11 | medium | Filling in forms with the owner's data: the core has it, no screen and no bridge | open, backup |
| GAP-12 | medium | Nothing can be forgotten or taken back: history, task log, apps once allowed | fixed: learned routines since e5330e5c (Activity, "What Jarvis does"), past tasks and the core's log of them since `385b341c` (`PastTasksTests`); apps, sites and tools once allowed since 56974f05 (Apps, "Allowed once": Ask again) |
| GAP-13 | medium | "Show real screen in Live view" does nothing with Jarvis's own runner | fixed: the runner takes the picture (`viewerScreenshot()`); `TouchTests.testPictures` passed on iOS 26.5 (`5b18e88`, run 51719784390) |
| GAP-14 | low | Nothing to start from: no built-in skill, no example workflow | fixed: Ask offers three examples since `25a81c8`; four built-in skills and two workflows to start from in bb3b4997 and ff7ec115 (`jarvis-sim/tests/built_in.rs`; `SkillLibraryTests`, `WorkflowLibraryTests`) |
| GAP-15 | medium | Nothing says whether "Hey Jarvis" is being heard | fixed in `f5dae3f5`: a line under the switch in Control says whether it is heard now, and why not, and "Try it" shows how clearly (`ListeningStateTests`, `try_it.rs`) |
| GAP-16 | low | Small promises: a queue for tasks, Face ID, battery and heat, export of the log, what to do before an iOS update | fixed in `f87836e9` (up to three requests wait), `869c9d17` (battery), `581f05c7` (a run's steps as a file), `2abc297e` (iOS update, Vocal Shortcuts), `d55c8d94` (Face ID before payments, purchases and account changes); not tried on an iPhone |
| GAP-17 | low | Nobody says whether the owner may touch the phone while Jarvis works | fixed in `25a81c8` |
| GAP-18 | medium | Swiping a question down to look something up ends the whole task | fixed in `44194d12` (it waits, and a row on every page opens it again) |
| GAP-19 | medium | After an answer Jarvis stays in front and the model spends a step on going back (after an approval it returns by itself) | fixed in `a3ec6b8f`, two cases put right in `4a12fc68`: after an answer and after an approved tool the app comes back by itself |
| GAP-20 | low | After a failed task the owner types everything again: "Change the words" is missing | fixed in `66df0218` |
| GAP-21 | low | "No, the other Anna": the next request knows nothing of the run before | fixed in `ff471bb9`: it is told what was asked just before and how that ended |
| GAP-22 | low | A workflow that waits for the unlock says "Doing" instead of "Unlock to continue" | fixed in b181b32d (`workflowNow`, `lockedWorkflow` in `ScreenDecisionTests`; picture `workflow-locked`) |
| GAP-23 | medium | After a call the owner has to open Jarvis by hand, although the runner could bring it back | fixed (`SuspendedJarvisTests`): after 10 s without a word from a Jarvis at work, once a call is over; whether iOS lets the runner do it is for the phone to show |
| GAP-24 | low | A skill that stays in its apps cannot answer an iOS alert over them ("Allow notifications?"): the alert counts as the home screen (`confine.rs`), and the second try ends the run as blocked | open, skills (found with GAP-14) |

# The report

Line numbers are from the frozen copy (`625c66f`). I checked every item again at `81ede76`, the newest commit of 24 December; lines from there are marked "now". Findings that are already recorded appear only with their id. I read and traced the code and the existing tests, and I built and ran nothing. Work that a builder has not merged is not visible to me. "Small" means one or two files and a test, "medium" several files in one area, "large" the core, the runner and the app.

**In short.** Jarvis can start a task, ask and stop. Two things are missing around that:
- **The end.** The owner is not told that a task is over, does not hear the answer, and cannot read it again later.
- **The start behind another app.** Such a run begins with a needless question, or ends at once, and takes the phone without a word.

Items 1, 2, 3, 4 and 7 are mostly small and can be tested without a phone. The owner would notice them on the first day.

### Part 1. Promised or asked for, not built, nobody on it

#### 1. The result never reaches the owner (small)

Jarvis works inside other apps, so a task ends with the other app in front. Then:

- **No notification.** PLAN L170 promises "notifications for decisions and results"; now (L178) it is marked "Built, phone test pending". `.sessionFinished` posts nothing (`Shell/App/Jarvis/AppModel.swift` L720-733). Now `OwnerNotice` knows only an open question and an interruption (`Shell/Sources/JarvisKit/Background/OwnerNotices.swift` L6-22).
- **The lock screen can go on saying that the task runs.** The end is told to iOS once (`RunActivity.swift`, now L264-267). ARCHITECTURE (now L770) says iOS is reported to drop such messages, "the end included". Until Jarvis is opened, "Task started 12 min ago" with a Stop button stays (`RunLiveActivity.swift`, now L81-84 and L134).
- **A spoken question gets no spoken answer.** `say_finished` reads the answer only while Jarvis is in front (`core/jarvis-voice/src/session.rs` L1025, now L1073).
  - Example: "Read answers aloud" is on and the owner asks "Hey Jarvis, when does my flight leave?". Jarvis looks in Mail and says "Done. The answer is on your phone." The phone shows Mail.
  - The rule is deliberate (ARCHITECTURE L676). That it disables the setting for every task that uses another app is written nowhere, not even under the switch (`ControlView.swift` L131-148).
- **A workflow cannot tell its result either.** Its Notify step shows a fixed sentence, and the result of the step before cannot go into it (`core/jarvis-skills/src/run.rs` L456-459). "Tell me the weather every morning" cannot be built.
- **Siri** says "Jarvis is still working on it." after 25 seconds (`AppModel.swift` L547-565) and nothing later.
- **Nothing brings Jarvis back.** PLAN L168 ("After each task the runner brings Jarvis back to the front") has no code. The runner opens Jarvis only when it starts itself or by its own button (`Shell/Sources/JarvisKit/Runner/JarvisRunner/RunnerHost.swift`, now L201 and L220).

*Fix.*
- (a) A third notice with fixed words ("Jarvis is done." / "Jarvis could not finish."). Post it from `BackgroundRunning.follow()` when the run has ended behind another app, and remove it when Jarvis is opened.
- (b) One `launchApp` of Jarvis's own id through the runner (it is `activate()`, `XCUITestPhoneRunner.swift` L853-855), after a run that was started by voice, that ended with an answer, or that ran in Away mode. The answer is then on the screen, and the voice rule as it is lets it be read. Not after "play my playlist", where the other app must stay in front.
- (c) A placeholder for the last result in the Notify text, used only where the owner writes it.

*Without a phone:* yes. (a) and (c) on Linux, (b) on the simulator. Only the lost end of the Live Activity needs the phone.

#### 2. A run that begins in another app stops with a question, or ends at once (small, then medium)

Every run first reads the app in front (`core/jarvis-agent/src/session.rs` L1098, L2767-2768). That app then counts as a source, so the first launch or tool call into any other app asks, on the phone only: "Open Maps. Jarvis has read Messages in this task; what it read there could be passed on here". Existing tests show it for a launch (`seventeenth_fixes.rs` L333) and for "Add dinner on Friday at 7" (now `first_use_links_tools.rs` L764). For the Home Screen this question was removed on purpose (CHECKLIST L277). For other apps I found no note.

- **Workflows.** Each step is a run of its own (`WorkflowRunner.swift` L191-203), and nothing goes Home in between.
  - Take "Check the weather", then "Start my playlist". Step 2 begins in Weather and waits for a touch. At night nobody answers, after ten minutes that counts as no (`SessionDriver.swift` L390), and the step fails.
  - A learned step replays its launch without the question (`replay_exempt`, `session.rs` L4250). So this hits the first run, a routine that broke off, and every question once FLOW-1 is fixed.
- **"Hey Jarvis" in another app** (once the wake word builder is done). Every request that needs a different app begins with this question on Jarvis's own sheet, so it is no longer hands-free.
- **An app set to "Never".** If the owner's bank is in front when an automation fires, the run ends before it begins: "Stopped: … is on the deny list" (`session.rs` L1125-1130; test `session_safety.rs` L147). The task had nothing to do with the bank.

*Fix.*
- Small: a run that a schedule, an automation or a paired device starts does not mean the screen in front. Bring Jarvis itself to the front before its first look. Its own page is neither read nor shown (`session.rs` L2721-2736; test `sixteenth_flow.rs` L853), so no question follows.
- Medium: spoken tasks and later workflow steps can mean the screen in front ("answer this"). There, a flag in `SessionConfig` lets the first look give the model only the name of the app, and its content when the model asks for it.

*Without a phone:* yes, Rust tests and the simulated phone.

#### 3. An answer cannot be read again, and a run leaves no record of what it did (small, then medium)

"What's on my calendar today?" ends with the answer on the result card. "New task" or the next run removes it (`AppModel.swift` L642-648, L711). Activity does not show it, and a row cannot be opened (`ActivityView.swift` L146-216). Now the text is shown only for tasks that did *not* succeed (now L222-225), although it is stored for all (`TaskHistory.swift` L37). PLAN L131 promises a "full action log with screenshots, viewable in the app"; steps and pictures are gone with the run page.

*Fix.* Small: show the stored answer in the row. Medium: a page per run with its steps. Keeping screenshots is an owner decision, because they are private content on the disk. *Without a phone:* yes.

#### 4. A workflow takes the phone out of the owner's hand without a word (small)

For exact times the app itself recommends a Shortcuts automation (`WorkflowsView.swift` L97). It runs `RunJarvisWorkflowIntent` with `openAppWhenRun = false` (`Intents/RunJarvisWorkflowIntent.swift` L10-20).

Scenario: it is 17:30 and the owner is typing a message.
1. The automation fires and the workflow starts at once (now `AppModel.swift` L1080-1104, `WorkflowRunner.swift` L131-177).
2. Jarvis opens another app, with no warning and no delay.
3. There is no Live Activity either, because the app can start one only from the front (now `RunActivity.swift` L236-240). Nothing says who is doing this, and there is no Stop on the screen.
4. The owner's next tap lands in the app Jarvis has opened.

The same holds for a task from a paired device. It also holds for a run that waits for an unlock: it goes on at the next unlock, even when the owner unlocked to make a call.

*Fix.* The same start as in item 2, with a notice and about 10 seconds before it. Jarvis's page with Stop is then on the screen. The Live Activity starts by itself (`cameToFront`, now L236-244), and the audio is claimed from the front (Q18 of the phone test asks whether it can be started again from behind). *Without a phone:* notice and delay on Linux, the activity on the simulator. *Overlap:* the second wave's "entrances" may meet it.

#### 5. "Every app": an app whose screen has no readable elements cannot be used (large)

Games, drawn screens and some large apps give an empty element list. PLAN L88 and L344 and CHECKLIST L316 promise a fallback with pictures. Every model is registered without sight (`JarvisCoordinator.swift` L62; now also `LocalModelRuntime.swift` L271 and `AppleModelProvider.swift` L52). A model that asks to look is told "not available: this model reads the element list only" (`prompt.rs` L165, `session.rs` L3356-3377). The research calls text recognition the usual answer and says the code has none (`docs/research/iphone/competition.md`, now L17, L33, L92).

*Where.*
- Runner: Apple's text recognition on the screenshot when the tree is empty or nearly so.
- Proto and observe: elements marked "from a picture".
- Safety: such an element asks before any risky tap.
- Prompt: one line.

*Without a phone:* the whole path with a drawn page in the playground on the simulator. How many real apps need it shows only on the phone. *Overlap:* #76 has the runner's rules for it (`xcuitest-speed.md` rules 6 and 10); I found no owner for the core's half.

#### 6. "Works when the phone is closed": Away mode ends with its first task (medium)

Every run calls `exitAway()` (`AppModel.swift` L708, L735), and nothing switches Away mode on again. Brightness and the idle timer go back to the owner's values as soon as another app is in front (`AwayMode.swift` L101-106). That is the opposite of PLAN L167 ("Brightness stays 0 while other apps are in front"). So the first scheduled workflow lights up the room and leaves the phone on the last app, the phone locks itself, and later workflows do not run.

PLAN L177 also promises a reminder about Auto-Lock when Away mode ends; it is mentioned only before the first use. CHECKLIST L314 has this as open "after S7", and no builder has it.

*Fix.* Keep "Away is on" through a run, go dark again when Jarvis is back in front (needs 1b), and show the Auto-Lock line on leaving. *Without a phone:* the logic on Linux (`AwayModeController`), the return on the simulator. Whether the screen stays dark under other apps is spike S7.

#### 7. A schedule that was missed leaves no trace (small)

`due` looks back 15 minutes only (`WorkflowScheduler.swift` L96, L145-162), and `tick` returns without a word while something else runs (L206-220). Scenario: "Morning" is set for 7:30, the phone is locked, and the owner opens Jarvis at 8:00. Nothing runs, Activity has no entry, and the card says "Next run tomorrow 7:30 AM" (`WorkflowsView.swift` L137-142). The owner believes it ran.

*Fix.* A `missed(at:)` beside `due`: one line in Activity ("Did not run: Jarvis was not open at 7:30") and "Run now" on the card. *Without a phone:* Linux.

#### 8. The visible cursor is behind the app it points at (small, then large)

The cursor exists only in Jarvis's Live view, and while Jarvis works another app covers it. The owner sees a phone that moves by itself. CHECKLIST L126 plans a small floating picture over other apps (Picture in Picture); there is no code and no builder. A workflow's page has no Live view at all, not even afterwards (`WorkflowsView.swift` L908-920, now L954).

*Fix.* Small: `LiveScreenView` on the workflow page, as on the run page. Large: the floating picture, kept away from what Jarvis taps and out of the tree the runner reads. *Without a phone:* the first yes, the second needs the phone.

#### 9. "When you say 'goodnight'" does not work when you say it (small to medium)

The card reads "When you say “goodnight”" (`WorkflowsView.swift` L182). Voice matches neither workflows nor skills (`AppModel.swift` L581-596). "Hey Jarvis, goodnight" starts a plain task with the word "goodnight", and the model has to make something of it. The phrase works only typed on Ask or through Siri, and only the editor says so (L648).

*Fix.* Resolve the words for voice too, and either run a match under the voice origin or show it with Start. Both keep the rule that voice is not the owner's word. Until then change the card's text. *Without a phone:* Linux with the scripted voice. *Overlap:* #75.

#### 10. Remote control: two halves that do not meet (small and medium)

- **Skills and workflows.** The phone accepts "run skill" and "run workflow" and sends a catalog (`core/jarvis-remote/src/message.rs` L31, L41, L112). The controller can only start a typed task, stop, answer and watch (`RemoteControllerModel.swift` L529-567). The workflow editor says "(or a paired device asks)" (`WorkflowsView.swift` L643); none can. *Without a phone:* Linux.
- **Pairing.** The phone shows a QR code, "scan this or type the code" (`RemoteControlView.swift` L447-463). Nothing in the app scans.
  - The owner types an address, a port and a 32-character code (`ControllerView.swift` L208-212). Phones found on the Wi-Fi stay grey until a code is typed (L202), without saying why.
  - A scanner is small and also needs a new camera text in `Shell/project.yml` L87. It needs a device with a camera.
- **Other devices.** The app is made for the iPhone only (`project.yml` L36), while the name field suggests "Work iPad" (`ControllerView.swift` L213). There is nothing for a Mac or a browser. Medium.

#### 11. Filling in forms with the owner's data (medium)

PLAN L120 and L334 promise it. The core has the store, the masking and the placeholder `{{profile.KEY}}`, and the prompt explains it to the model at every step (`core/jarvis-memory/src/profile.rs`, `prompt.rs` L76, L422). There is no FFI function, no Swift and no screen. So there is never a key, and a form that needs the address has to ask for it each time. *Where:* FFI on the memory store, a page in Control, a protected file. *Without a phone:* yes.

#### 12. Nothing can be forgotten or taken back (small to medium)

Activity, the task log and the apps the owner once allowed have no delete: not in the FFI, not in JarvisKit, not on a screen. "Let Jarvis act in X?" is answered for ever (`core/jarvis-memory/src/store.rs` L257, L293), and no screen lists the allowed apps. A private request stays in the list for whoever is shown the phone. Learned routines: FLOW-15.

*Fix.* `remove` and `clear` in store and FFI, delete in Activity, "Ask again" in Apps. *Without a phone:* yes. *Overlap:* the second wave's "privacy".

#### 13. A switch that does nothing: "Show real screen in Live view" (small)

`XCUITestPhoneRunner` has no `viewerScreenshot()`, so Jarvis's own runner answers `nil` (`PhoneRunner.swift` L69, `RunnerServer.swift` L279-282). The owner switches it on (`ControlView.swift` L98) and sees the outline as before, without a reason. It works only with the text runner (`LoopCtrlRunner.swift` L127). TAP-7 is about the other switch. *Fix.* Implement it beside the screenshot in `snapshot`, together with TAP-7. *Without a phone:* simulator.

#### 14. Nothing to start from (small)

Skills have a filter "Built in" and a label "Comes with Jarvis" (`SkillsView.swift` L17, L247), and nothing comes with Jarvis. There is no example workflow and no starter library of Shortcuts (PLAN L97, L334). Ask offers examples only from the history (`AskView.swift` L13-21). *Fix.* A few built-in skills, two workflow templates, and examples on Ask while the history is short. *Without a phone:* yes.

#### 15. Is "Hey Jarvis" being heard? (small)

The core reports whether the wake word is armed (`core/jarvis-voice/src/types.rs` L276). No view reads it (`VoiceService.swift` L134, L219 only set the default). After a call that ends without iOS saying "resume", listening stays off until Jarvis is opened again (`session.rs` L1173-1179, L1214-1219), and nothing says so. *Fix.* One line on Ask: "Listening for Hey Jarvis", or why not. *Without a phone:* Linux and simulator. *Overlap:* #51, #75.

#### 16. Small promises without an owner

- **Task queue** (PLAN L339): a second request is refused while one runs.
- **Face ID**: PLAN L174 offers it for leaving the black screen. Only the playground uses it. An approval, also of a payment, is a touch by whoever holds the unlocked phone. Small, testable on the simulator.
- **Battery and heat**: nothing looks at either before or during a run (QA M5 is open).
- **Export of the log** (PLAN L349), a **guide for Vocal Shortcuts** (L329), and **what to do before an iOS update** (L349): an automatic update over night can leave the owner without a working runner.

### Part 2. One day

**First start.**
- Frozen copy: an empty Ask page (`AskView.swift` L13-21, L88) and two server addresses on 127.0.0.1 as defaults (`JarvisSettings.swift` L288, L292). The setup builder has closed this (now four pages with a first task).
- Adding an app asks for its "Bundle id" (`AppsView.swift` L113-129; app catalog builder).
- After the one task of the setup, Skills and Workflows are empty, and Ask offers only that task (item 14).

**First task.**
- Nobody says whether the owner may touch the phone while Jarvis works. I searched the app and its texts, and there is no such sentence. One line on the last setup page and on the run page is enough.
- The run page with the cursor disappears behind the other app (item 8).
- The task ends in the other app, without a word (item 1). "New task" then removes the answer (item 3).

**A question while in another app.**
- *The owner asks Jarvis.* Once the wake word works there, "Hey Jarvis, when does my flight leave?" said in Messages is first answered with a question about Messages (item 2). Then the answer stays unread behind Mail (item 1).
- *Jarvis asks the owner.* Frozen copy: no notification. Now there is one.
- *The owner swipes Jarvis's question down to look something up first.* That ends the whole task (`JarvisApp.swift` L120-123, `AppModel.swift` L755-761). Better: put the sheet aside, leave a row "Jarvis waits for your answer", and let only Stop end the task.
- *After the answer Jarvis stays in front.* After an *approval* the core brings the app back itself (`core/jarvis-agent/src/session.rs` L1903-1907). After an *answer* it does not (L1522-1528).
  - The model is told "Jarvis's own app is in front" (`prompt.rs` L156) and spends a step on going back. An app Jarvis does not know by name has to be found again over the Home Screen.
  - Smallest fix: the same return for answers.

**A failed task.**
- The card offers "New task" and "Run again" with the same words (`RunView.swift` L113-121). To change one word the owner types everything again. Fix: "Change the words", which fills Ask.
- After a failed first task the setup says that the steps are in Activity (now `TryIt.swift` L73). Activity shows only how many there were (item 3).
- The next request starts from nothing. "No, the other Anna" means nothing to Jarvis, because the prompt holds nothing of the run before. This is not promised anywhere, but it is what people say next. Medium; the flow rule must know what such a note carries from one app to another.

**A scheduled workflow.**
- It takes the phone without a word (item 4), or it does not run without a word (item 7).
- Its second step can stop with a question that nobody expects (item 2).
- Its page shows lists instead of the picture (item 8).
- With the phone locked the page says "Doing: …" (`WorkflowsView.swift` L957-960). The card "Unlock to continue" exists only for tasks (`RunView.swift` L61-63).
- Nobody hears how it ended, except by a Notify step with a fixed sentence (item 1).

**A phone call in between.**
- Frozen copy: the minutes of the call count against the task's ten (`session.rs` L980-985), and nothing is said. Now both are solved: the time is left out, and a notification says "Jarvis was interrupted. Open it to go on." (`SessionDriver.swift`, now L79-87).
- What remains: the owner has to open Jarvis by hand. The research's rule that the runner brings Jarvis to the front when it stops answering, but never during a call (`docs/research/iphone/audio-keepalive.md`, now L33), has no code.
- "Hey Jarvis" can stay off after the call, without a sign (item 15, VOICE-5).

**The evening.**
- "Hey Jarvis, goodnight" starts a task called "goodnight" (item 9).
- The owner switches Away mode on and puts the phone down. At 23:00 a workflow runs: the screen lights up at the owner's brightness, stays on the last app, and the phone locks itself (item 6).
- The workflow at 7:30 does not run, and nothing says so (item 7).
- With Auto-Lock on "Never", as PLAN L164 advises, the phone lies unlocked and lit on the last app all night instead, and nobody reminds the owner to set it back.

### Part 3. Already recorded, but met on day one

- RUN-13 / FLOW-1: a question asked a second time is answered "Done (saved routine)."
- RUN-16: a step that worked but was counted as failed is missing from the learned routine, and the next run reports success.
- APP-4 / WF-6: an unanswered "Ask you" step blocks every other task.
- WF-4: a schedule plus the automation the app recommends runs the workflow twice.
- APP-7, APP-14: no answer is reported as "cancelled by the owner" or "declined".
- REM-1: a controller paired by address cannot reconnect after Jarvis restarts.

### Order I would take

1. Items 1, 2 (its small half) together with 4, then 7, the answer in Activity (3), 13, and the card text of 9.
2. Item 6 together with 1b, and the rest of 2.
3. Items 12, 14, 10 and 11.
4. Items 5 and 8 (the floating picture) are projects of their own.
