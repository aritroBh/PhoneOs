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

## What was seen

**SIM-1.** The tap on the Settings icon went out at 4.49 s of the test. The runner looked at 6.35 s and again at 7.19 s. Both times the accessibility client named SpringBoard as the only active application, and SpringBoard no longer had its icons. XCUITest's own launch of Settings on the same simulator took from 5.7 s to 14.4 s. So the app was still opening; nothing unknown was in front. Two looks 700 ms apart are too few on a slow start, and a big app that starts cold on a phone can be slow as well.

**SIM-2.** The first look at the Home Screen had 278 nodes, the next one 328, with the same icons in the same places. The Today view to the left was gone from the tree and the inside of the widgets had appeared. What a yes is bound to included both.

**SIM-3.** The look at the unknown app held one node without a word. It was still kept as "read", which made a flow question out of the model's `wait`.
