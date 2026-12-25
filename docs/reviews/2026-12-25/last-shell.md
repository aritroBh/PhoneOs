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
