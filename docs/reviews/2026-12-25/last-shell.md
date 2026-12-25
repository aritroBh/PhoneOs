# The Swift shell, the last review before the release, 2026-12-25

`Shell/Sources/JarvisKit` and `Shell/App` as they stand after the work of a dozen builders, read together for the first time. (`2eb603f` is of 25 December, 04:15, and 26 commits to `Shell` follow it; some 370 are of the evening and the night before. So the current state was read as a whole, and the 26 commits first.) One reviewer, who also fixed what was found. Nothing here ran on a phone. The model engine (`Model/OnDevice`, `Model/Download`) was left to [its own review](engine.md).

What lies in JarvisKit has a test that failed before its fix. App code compiles on a Mac only: it was parsed here, its rules are looked for in the source by `SourceRulesTests` (which failed before), and the UI tests named below were written with it but not run here.

| Id | Severity | Finding | State |
|---|---|---|---|
| SHL-1 | medium | The owner unlocks the phone in the moment a run begins: the run reads the app they are in and takes the phone without a word | fixed |
| SHL-2 | medium | The owner leaves Jarvis while the seconds before a run count down there: the phone is taken from the next app without a notification | fixed |
| SHL-3 | medium | The address of a model server in use is typed into the settings key by key: iOS asks for Face ID after the first key, and every half address counts | fixed |
| SHL-4 | low | On a page of the setup nobody reads why a change was refused: the words lie under the sheet | fixed |
| SHL-5 | low | The form of a Shortcut closes before iOS has answered; after a no everything typed in it is gone | fixed |
| SHL-6 | medium | After a suspension in the middle of a run Away mode ends when the runner opens Jarvis: the display lights up at night | fixed |
| SHL-7 | low | The very first task asks to be told something, and Jarvis stays behind Settings with the answer | fixed |
| SHL-8 | medium | Stop in the last moment of a task: it ends as done, and the next request that waits starts by itself | fixed |
| SHL-9 | low | The owner leaves Jarvis just as the next request starts by itself: the phone is taken without a word, and the app they are in is read | fixed |

## SHL-1. A run begins without a word on a phone that is unlocked in that moment

`Shell/Sources/JarvisKit/Driver/SessionDriver.swift`, `perform(.observe)` and `enter()`, medium

**Scenario.** 1. The phone is locked. A schedule comes due, or a paired device starts a task. 2. In the same moment the owner unlocks the phone and is in Messages.

**What happens.** The run reads Messages and shows it to the model, opens its own app and only then says "Jarvis starts a task in 10 seconds".

**What should happen.** The owner is told first, for ten seconds, and the run begins on Jarvis's own page. What the owner is at is not the run's to read.

**Trace.** `enter()` asks the runner for the lock, hears "locked" and leaves the rest to the look: "after the unlock this comes again". The look comes some hundredths of a second later and finds an unlocked phone. So there is no unlock to wait for, the core goes on with what the look read, and `enter()` comes again only before the next look, after the first command.

**How it was found.** By the random runs of `BackgroundRandomTests`: once in some twenty runs of one seed.

**Fix.** A look that finds the phone unlocked although the question for the lock said "locked" does not count: the entrance comes first, then a new look. Once, because the two readings may go on contradicting each other.

**Test.** `BeforeRunTests.unlockedMeanwhile`. Before the fix: "the run began without a word", with the messages in the model's prompt.

## SHL-2. Leaving Jarvis while the time runs down there takes the notification away for good

`Shell/Sources/JarvisKit/Background/BeforeRun.swift`, `tell`, medium

**Scenario.** 1. Jarvis is open when the phone locks. A schedule comes due meanwhile. 2. The owner unlocks the phone, sees Jarvis, and goes to Messages to write to somebody. Or: Jarvis is in front when the schedule comes due, and the owner swipes it away in these five seconds, perhaps in the very moment the page comes up.

**What happens.** Nothing says so, and some seconds later Jarvis takes the phone from under their fingers. That is what GAP-4 was about.

**Trace.** Whether a notification is posted was decided once, at the start (`knows = isOnPage`). After an unlock the runner sees the unlocked phone before iOS says that Jarvis is in front: the notification was posted and taken back in the same moment (`BackgroundRunning.setScene(.front)`, `tell(nil)`), and none came later.

**Fix.** Each time Jarvis's page is left while the time runs, the notification comes, with its button Stop and the ten seconds that it speaks of.

**Test.** `BeforeRunTests.leavesThePage` and `unlockedForAnotherApp`; `BackgroundRandomTests` holds it for every order of things ("a countdown nobody is told of").

## SHL-3. The address of a server in use changes with every key

`Shell/App/Jarvis/Views/ModelView.swift`, `Shell/App/Jarvis/Views/AppsView.swift`, medium

**Scenario.** 1. Jarvis works with the owner's own model server. 2. The server gets another address, and the owner corrects it on the Model page: they delete a figure.

**What happens.** iOS's page for Face ID comes up at the first key, and the key counts when it is through. For a minute every further key counts at once, then the page comes up again. Meanwhile each half of an address is the server in use: `http://192.168.1.2` on the way to `http://192.168.1.20` is another computer, and a task that begins in these seconds (a schedule, a paired device) sends it the text of the screen.

**Trace.** The field was bound to `$model.settings.modelBaseURL`. Every change of the settings goes through `SettingsChanges.change`, and a new address of a server in use is one that loosens (`SettingsChange.loosened`, `model_base_url`; SEC-16). The same for the address of the text runner on Apps.

**Fix.** While the address is in use, what is typed stays in the field and counts with a button, "Use this address" (`AddressField`): one question, and never half an address. The word about an address without encryption (PRIV-8) is about what stands in the field, so the owner reads it before the address counts.

**Test.** `SourceRulesTests.addressesCountWhenTyped`; UI test `ModelUITests.testAppleModelAndServer`.

## SHL-4. A refused change is not said where the owner is

`Shell/App/Jarvis/Views/RefusedChange.swift`, low

**Scenario.** 1. Setup, "Choose a model", "Use this server". (Or Connections, opened from the setup.) 2. Face ID does not recognise the owner, or they cancel it.

**What happens.** The button does nothing. "Not done: iOS did not confirm that it is you." stands on the tab under the sheet, where nobody sees it.

**Trace.** `RefusedChange` was only laid over the tabs (`JarvisApp.swift`, `RootView`); the pages of the setup and the form of a Shortcut are sheets.

**Fix.** Both sheets have it too. The app model takes it away after its six seconds and has VoiceOver read it, so it is said once wherever it shows.

**Test.** `SourceRulesTests.refusalsAreSeen`; a picture of its own in the screen gallery (`shortcut-refused`).

## SHL-5. A refused Shortcut takes everything typed with it

`Shell/App/Jarvis/Views/ConnectionsView.swift`, `ShortcutEditorView.save`, low

**Scenario.** 1. Connections, "Add a Shortcut". The owner types its name and what it does, and touches Save. 2. Face ID fails, or they touch Cancel by mistake.

**What happens.** The form was closed already. The Shortcut is not in the list, and what was typed is gone.

**Trace.** `AppModel.saveShortcut` hands the change over and returns before iOS has answered (`SettingsChanges.change`), and the form closed on that.

**Fix.** The form closes when the Shortcut stands in the settings as it was typed (`ConnectionSettings.lists`). After a no it is still there, with the reason.

**Test.** `OwnerCheckTests.shortcut`, `SourceRulesTests.refusalsAreSeen`; UI test `ConnectionsUITests.testAShortcutThatIsRefusedStaysInItsForm`.

## SHL-6. The runner brings Jarvis back at night, and Away mode takes it for the owner

`Shell/Sources/JarvisKit/App/AwayMode.swift`, medium

**Scenario.** 1. Away mode at night, the phone dark on the charger. A workflow works in another app. 2. A call that nobody takes ends the silence that keeps Jarvis running, and iOS suspends Jarvis. 3. The call is over, and the runner opens Jarvis again (`RunnerHost.bringBackSuspendedJarvis`, GAP-23).

**What happens.** Away mode ends: the display goes to the owner's brightness, the phone locks itself after its time, and the workflow waits for an unlock that nobody makes.

**Trace.** `appReturnedToForeground` knew a suspension by the time since `stillRuns`, which every beat of `KeepAlive` calls. A process that iOS lets go on because it is being opened runs its overdue timer at once; that Jarvis is in front comes some tenths of a second later. So the beat came first, and the suspension was forgotten. (The test of GAP-23 left the beat out.)

**Fix.** `stillRuns` itself sees the gap, and whoever comes to the front in the ten seconds after it may be the runner.

**Test.** `ComeBackTests.wokenByBeingOpened`, in the order of a phone. Before the fix: "the room was lit up in the middle of the night". Only a phone can show the order itself.

## SHL-7. The first task's answer stays behind Settings

`Shell/Sources/JarvisKit/Background/AfterRun.swift`, `wish`, low

**Scenario.** The last page of the first run, "Start the task": "Open Settings, go to General, then About, and tell me the iOS version."

**What happens.** Jarvis finds it, and nothing more happens on the screen: Settings stays in front. Only a notification says "Jarvis is done.", and only if the owner allowed notifications a moment before. After "When does my flight leave?" Jarvis comes back with the answer, after its own first task it does not.

**Trace.** `wish` went by the first word that says what is wanted, and "open" asks for an app.

**Fix.** "Tell me" and "let me know" ask for an answer wherever they stand. The line on the page says what happens now, and what to do when Jarvis does not come.

**Test.** `AfterRunRuleTests.words`, with the first task itself.

## SHL-8. After Stop the next one starts

`Shell/Sources/JarvisKit/App/WaitingRequests.swift`, `ended`, medium

**Scenario.** 1. "Check the weather" runs in the Weather app, and two requests wait under "Do this next". 2. Jarvis has the answer and brings its own page to the front with it. For up to three seconds the task still counts as running: the page shows the answer, what comes next, and Stop. 3. The owner touches Stop.

**What happens.** The task ends as done, for its result was there already. So the next request starts, by itself, a moment after Stop. The same with Stop on the lock screen, by voice, from a paired device, and at the end of a workflow.

**What should happen.** What the guide says: after Stop the list waits for "Go on with the next one".

**Trace.** `cancelSession` reaches a run whose outcome is decided (`TaskCenter.begin`, `beforeEnding`); `isStopping` is false again when `sessionFinished` is told; `ended(asDone:)` sees `success` and no No.

**How it was found.** `BackgroundRandomTests` plays the waiting requests as well now: 4 of 330 runs went on after Stop, none of 450 with the fix.

**Fix.** The task centre remembers that Stop came in the run that ended last (`wasStopped`).

**Test.** `WaitingRequestsTests.stoppedInTheLastMoment`, for a task and for a workflow.

## SHL-9. The next one, and the owner has just left

`Shell/Sources/JarvisKit/App/WaitingRequests.swift`, `startNext`, low

**Scenario.** 1. A task ends while Jarvis is in front, and a request waits. 2. The owner puts Jarvis away and opens Messages. In that second Jarvis looks whether the runner and the model are there.

**What happens.** The next request begins in Messages: what stands there goes to the model, then the phone goes to another app. No notification, no ten seconds.

**Trace.** `startNext` decided whether the owner has to be told when the one before ended (`isInFront() ? nil : .next`). The look comes after that (`TaskCenter.start`, `missing`), and only then the run begins (`SessionDriver.enter`).

**How it was found.** By killing the app's own model again and again on Linux, with random touches in between: one of 140 runs began behind another app as if it had been touched. (That one had been; the same hole was open without a touch.)

**Fix.** A request that starts by itself is always a run that nobody has just touched the phone for (`UnaskedRun.next`). `BeforeRun`, which is asked when the run begins, knew already that nothing has to be said while Jarvis is in front. The list needs to know nothing about the screen any more. Beside it: when something is missing, the answer the owner may be reading stays on the page; before, it went away.

**Test.** `WaitingRequestsTests.leavesDuringTheLook`.
