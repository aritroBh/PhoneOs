# The first UI tests on iOS 27: 2026-12-24

Run 51668506539 on `77993a9`: iPhone 18 Pro Max simulator, iOS 27.2, Xcode 27. 71 tests: 44 passed, 7 failed, 20 skipped (they need a real model). The step itself was shown as "success": in this workflow only `summary.md` in the artifact says what happened. This table is for the work.

| Id | Severity | What | State |
|---|---|---|---|
| SIM-1 | high | While an app is opening the runner calls it an app Jarvis cannot identify, and the owner is asked about it: `testSpringboardOpensAnApp`, `testSpringboardUnknownIconAsksOnce`, `testSafariFillsAndSubmitsAForm` | fixed: the runner watches the app in front for up to 10 s (`OpeningWatch`); to be seen on the Mac |
| SIM-2 | medium | The Home Screen's widgets load late: the screen under a question changes by itself, the yes is thrown away and the same question comes again (`testSpringboardUnknownIconAsksOnce`) | fixed: a yes is bound to what the owner can see or touch there (digest v7); to be seen on the Mac |
| SIM-3 | medium | A look that shows nothing at all counts as something Jarvis has read, so even waiting asks the owner | fixed with SIM-1: the runner waits for an app that is opening, so that look does not happen there; an unknown layer in front still asks, on purpose |
| SIM-4 | medium | A button inside a card loses its own identifier to the card (`testRefusedRequestStaysInTheComposer`) | fixed in `f6989ac` |
| SIM-5 | low | The runner's tile says "Not reachable, Not running", the test expects "Not started yet" (`testJarvisFindsTheRunnerThatStartedIt`) | fixed in `72455dd`: the test's text was right; without a usable key store Jarvis has no runner's key, so it was never started; to be seen on the Mac |
| SIM-6 | medium | Stop on the Live Activity: the run goes from the question back to working before it stops (`testStopOnTheLiveActivityStopsTheRunAndJarvisMaySleepAgain`) | fixed in `07b4245` |
| SIM-7 | low | The Live Activity's count of questions stands still at 1 (`testTheRealLiveActivityTellsNothingOfTheTaskAndIsNotLeftBehind`) | wrong: the number is the step, not a count of questions, and that task asks both its questions at step 1; the test uses another task since `b0a9167` |
| SIM-8 | low | The Safari test does not know the new first question about a link | fixed in `0982c28`: it said yes to that question already and failed by SIM-1; now it also checks that the question comes exactly once |

## iOS 26.5, `d0430ad` (run 51686808243)

iPhone 17 Pro Max simulator, Xcode 26.5. 122 app tests: 85 passed, 11 failed, 26 skipped (25 need a real model). On the Mac itself 1,367 Swift tests: 2 failed.

| Id | Severity | What | State |
|---|---|---|---|
| SIM-9 | medium | A run that starts by itself (a schedule, a paired device) while a form or a question is open: iOS takes the form away and what was typed is lost. The code expected iOS to hold back the run view (`testARunBehindAFormCanBeAnsweredAndStopped`, `testWorkflowBehindAnOpenFormComesUpAfterIt`, `testWorkflowUnderAQuestionComesUpAfterIt`) | fixed: the run view, and the sheet of a backup opened from Files, are asked for only while nothing else is up; to be seen on the Mac |
| SIM-10 | low | Every run has "Test 2" in the Dynamic Island for VoiceOver (`testTheRealLiveActivityTellsNothingOfTheTaskAndIsNotLeftBehind`) | fixed in `cecfe99f`: iOS puts both views of the small island into the tree, hidden or not (the hand was hidden without a label and is there as "Block"), so they say the state and the step; what an approval is bound to leaves the small island out (digest v7), and that is what the test checks now; to be seen on the Mac |
| SIM-11 | low | "Run once to test" on a Shortcut: the result comes up under the keyboard (`testASwipeKeepsAShortcutThatIsBeingTyped`) | fixed: the keyboard goes; to be seen on the Mac |
| SIM-12 | low | On a Mac (and an iPhone) an answer that is not HTTP counts as one with status 200: iOS adds a `Date` and a `Max-Age` of its own (`HTTPTransportFaultTests`) | fixed; to be seen on the Mac |
| SIM-13 | medium | Ask shows a notice after the first run although everything is done (`testFirstTaskShowsTheCursorAndItsResult`): "One step is left", and it stays. iOS reports a moment later that the first run's cover is gone, and that counted as closing it before its end | fixed: only a first run that is open can be left; to be seen on the Mac |
| SIM-14 | low | Three faults of the tests: a touch on a row that ends under the tab bar goes to the bar (`testOnlyAListedShortcutRuns`), a test starts on another tab than it thinks (`testALinkFromOutsideDoesNothing`), a label is read before it is there (`testASpokenTaskWithSomethingMissingStartsNothing`) | fixed; to be seen on the Mac |
| SIM-15 | low | Two tests that depend on what comes first: `LocalModelRuntimeTests` (another choice) and `testTypedTreeAndTapOverAuthenticatedLoopback` | fixed (the second in `b145e75`); to be seen on the Mac |

## iOS 26.5, `5b18e88` (run 51719784390)

iPhone 17 Pro Max simulator, Xcode 26.6. 142 app tests: 106 passed, 10 failed, 26 skipped (they need a real model). The commit is of 25 December, 03:49 UTC.

- **Seen now:** the tests of SIM-1, 2, 4, 5, 6, 8, 9, 10, 11, 13, 15 and 17 pass, and two of the three of SIM-14; the third (`testASpokenTaskWithSomethingMissingStartsNothing`) failed once more and was fixed after this commit.
- Seven failures are the runner's ([runner.md](runner.md)): its two direct questions are refused on iOS 26.5 as on 27.2 (three `DirectTreeTests`, `testWhoseElementLiesUnderTheFinger`), opening an app that is not installed takes more than three minutes (`testLaunchingAnAppThatIsNotInstalledSaysSo`), a list runs on after the finger has left (`testADragMovesAListAsFarAsTheFinger`), and a switch was touched in the middle of its row (`testTenTapsTurnASwitchTenTimes`).
- The other two:

| Id | Severity | What | State |
|---|---|---|---|
| SIM-18 | low | The phone test reports "what it needs was not on the screen" for its page in Safari (`testTheHarmlessPartOnce`, on 26.5 and 27.2). The film shows why: Safari's very first start stands on its start page for more than 20 seconds, which is how long the step waited; the second time the page is there in two | fixed: the step waits up to a minute, and the report says how long it took and whether Safari asked for the page at all; to be seen on the Mac |
| SIM-19 | low | `testRunViewSaysWhatIsNeededOfTheOwner` waits for a second question. The run rightly asks none: after the owner's sheet it goes on to the switch it was asked for, and is done | fixed: the test expects "Done"; to be seen on the Mac |

## iOS 27.2, `dab8239` (run 51694700935)

iPhone 18 Pro Max simulator, Xcode 27. 138 app tests: 95 passed, 17 failed, 26 skipped (they need a real model). The commit is of 25 December, 00:33 UTC; most of the causes had been fixed in the hours after it.

- Eight failures are SIM-9, 10, 13, 14 and 15 again, all fixed after this commit.
- Four have one cause: on iOS 27.2 the runner's direct request for a tree is never used (RUN-24 in [runner.md](runner.md), high). It falls back to XCUITest's `snapshot()`, which cannot read a screen of 90 levels and has no time limit: the three `DirectTreeTests`, and `testTheHarmlessPartOnce`, where one look at a Safari that had just started took 20 seconds (Safari's slow first start is SIM-18).
- The other five:

| Id | Severity | What | State |
|---|---|---|---|
| SIM-16 | low | With the sample files of a heavy user a workflow is due, and its run comes up over the test (`testLaunch`, `testTypingATask`, `testSkillsAndTheirSearch`, `testActivityWithTheLargestText`) | fixed in `ab83bdc5`; to be seen on the Mac |
| SIM-17 | low | The owner has typed the password, but the run waits for an answer and then has the model choose the same step again, until it stops as stuck (`testLoginFormWithOwnerEnteredPassword`) | fixed in `b4f52308`: the run goes on by itself as soon as the field holds something; to be seen on the Mac |

What the run showed besides, all on iOS 27.2: the runner started by its icon opened Jarvis by itself (10.7 s); 9 of 9 taps landed where they should; 40 characters typed twice without a fault; the Live Activity's changes were seen on the Home Screen, and its Stop ended a run from there and from the lock screen; a lock in the middle of a task waits and goes on after the unlock; a form in Safari filled in and sent; a learned task repeated without the model; pairing and controlling a second phone over the local connection; all six backup tests, all six of the model page and all three of the voice.

## What was seen

**SIM-1.** The tap on the Settings icon went out at 4.49 s of the test. The runner looked at 6.35 s and again at 7.19 s. Both times the accessibility client named SpringBoard as the only active application, and SpringBoard no longer had its icons. XCUITest's own launch of Settings on the same simulator took from 5.7 s to 14.4 s. So the app was still opening; nothing unknown was in front. Two looks 700 ms apart are too few on a slow start, and a big app that starts cold on a phone can be slow as well.

**SIM-2.** The first look at the Home Screen had 278 nodes, the next one 328, with the same icons in the same places. The Today view to the left was gone from the tree and the inside of the widgets had appeared. What a yes is bound to included both.

**SIM-3.** The look at the unknown app held one node without a word. It was still kept as "read", which made a flow question out of the model's `wait`.
