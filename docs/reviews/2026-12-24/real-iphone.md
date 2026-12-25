# What a real iPhone would break: 2026-12-24

Eleven questions about a real iPhone were researched, each result was corrected by a second researcher, and one more put the parts together: [the whole report](../../research/iphone/what-it-means.md) has the sources, the rules for the engine, the sound and the runner, and what only the phone can tell. This table is for the work.

| Id | Severity | What | State |
|---|---|---|---|
| IPH-1 | high | iOS ends Jarvis when the model computes without pauses: the engine has no limiter | fixed in `adfd17d` (the engine rests) and `35262cd` (the app says when it is in front); whether it is enough: phone test, Q31 |
| IPH-2 | medium | The runner does not start or come back: "Enable UI Automation" and closing iPhone Mirroring are missing from the first steps | fixed: in Jarvis in `25a81c8`, in the guide and the install script in `8b11def`: both stand before the first start, and the guide says which update or restart takes the disk image away |
| IPH-3 | high | One read of the screen can hang for minutes and blocks the runner: read through the direct request, which keeps its time limit | built, its simulator test has not run yet: the direct request with a limit of 5 s (`DirectTree`), after 20 s without a tree the Home Screen, then Settings, then the owner (`HungApp`); before that one call at a time, "busy" with since when, and nothing lands after it was reported as not made (`RunnerCalls`) |
| IPH-4 | high | XCTest answers alerts by itself: one that appears between the check and the touch is answered without the owner | fixed: the switch is set on every application object of the runner (`XCTestHabits`); both tests with alerts passed on iOS 27.2 (`dab8239`, run 51694700935) |
| IPH-5 | high | Waiting for "idle" can cost 26 seconds per tap, and a tap that was given up still lands | fixed: no idle wait in the runner's own calls, an own check for a still screen before the next look (`StillScreen`); `testATouchOnAPageThatNeverStandsStill` passed on iOS 27.2 (`dab8239`, run 51694700935) |
| IPH-6 | high | iOS 27: the search field that floats at the bottom is refused, and the rows under it are tapped | fixed in `322348a6` |
| IPH-7 | high | Deeply nested pages cannot be read at all: read to depth 56, then on from where it was cut | built, its simulator test has not run yet (`BoundedReader`) |
| IPH-8 | medium | Typed text arrives incomplete and is reported as typed: first character alone, then the rest, else the visible keys | built in `e537f6b3`: the core reads back and types what is missing key by key, the runner sends the first character alone. In `e8fd997b` a key is touched only while it lies where it was seen (before, the keys went out as taps on points, and an app that put its keyboard away got them on its own buttons), and capitals come out right where iOS turns Shift on by itself. Not tried on a phone |
| IPH-9 | medium | The silent sound stops (call, alarm, Siri, headphones) and iOS suspends Jarvis five seconds later | fixed in `b0a9167`; left: the model does not pause while the sound is gone (engine); the runner opens a suspended Jarvis (GAP-23) |
| IPH-10 | high | iOS 27 keeps counting the memory of an unloaded model: every reload adds up to 500 MB | fixed in `17a4f26` (llama.cpp's own correction); that iOS 27 then stops counting it, only the phone shows |
| IPH-11 | low | A blocked Apple ID or a runner that is refused: offer the backup with the reminder on day 5 | fixed in `25a81c8` (the reminder) and `72455dd` (the guide: a second Apple ID, iloader, the backup before each renewal) |
| IPH-12 | medium | The runner can be wrong about the app in front for seconds: ask what lies at the point of the tap | built: asked directly before every touch, and at up to three points for the app launched last (`PointOwner`). In its first simulator run (iOS 26.5, run 51719784390) iOS gave no answer, because XCTest's own method for it raises; now the test service is asked itself, which has not run yet |
| IPH-13 | medium | The Live Activity stands still while Jarvis works: only a running clock and Stop, questions as notifications | fixed in `cbd5985` and `9c8016f` |
| IPH-14 | medium | The microphone cannot be opened again behind another app: keep its engine running between two listens | fixed in `dd5ad5f2` (the core: listening goes on there and never begins) and `b7a675fc` (`MicrophoneKeeper`: one engine for every listen; when it is lost Jarvis says so once): `one_microphone.rs`, `MicrophoneKeeperTests`, `OneMicrophoneTests`; that iOS lets it go on there, only the phone shows |
| IPH-15 | medium | The model turns ten times slower when memory is short: log page-ins and speed at every step | fixed: the engine counts them (`17a4f26`), every step of a past task shows them and the phone test prints them (`b5e956e4`), and the result of a task that memory made slow says so and offers the smallest model (`234467cf`). Tried on the numbers of a real iPhone 17 Pro and of a Linux computer short of memory, not on our phone |
| IPH-16 | note | A model of this size fails half of the tasks by tapping: native tools and learned routines come first | open, everyday tasks |
| IPH-17 | low | Two documents disagree on whether llama.cpp takes over when Apple's model stops answering | fixed in 35262cd: nothing takes over |
| IPH-18 | medium | Some apps show almost nothing to the element list: read the picture's text then | open, open |
| IPH-19 | medium | Heat: nothing reads the phone's temperature state | fixed in `0e57e0cb`: 20 instead of 30 processor seconds a minute from "serious" on, with a word on the Live Activity; at "critical" the task ends and says why. Not seen on a phone |
| IPH-20 | medium | The iPhone locks itself while the model thinks, because reading the screen is no touch | built: Shift when the phone was not used for 10 s, only while the model or a tool works, later and seldom with a keyboard up (`KeepAwake`); that iOS counts it as use, only the phone shows (a simulator ignores it) |
| IPH-21 | medium | iOS ends the runner for processor time as well: a picture only when somebody asked for one | built: pictures only when asked, as JPEG; above 30 s of processor time in 60 the runner rests (`RunnerPace`); whether it ever comes near, only the phone shows |
| IPH-22 | note | HomeKit and Health would be missing in builds signed by iloader (no such tool exists yet) | open, tools |

## Where each stands in the report

| Id | Section |
|---|---|
| IPH-1 | 1.1 |
| IPH-2 | 1.2 |
| IPH-3 | 1.3 |
| IPH-4 | 1.4 |
| IPH-5 | 1.5 |
| IPH-6 | 1.6 |
| IPH-7 | 1.7 |
| IPH-8 | 1.8 |
| IPH-9 | 1.9, table "Interruptions" |
| IPH-10 | 1.10 |
| IPH-11 | 1.11 |
| IPH-12 | 1.12 |
| IPH-13 | 1.13 |
| IPH-14 | 1.14 |
| IPH-15 | 1.15 |
| IPH-16 | 1.16 |
| IPH-17 | 1.17 |
| IPH-18 | 1.18 |
| IPH-19 | 1.19, table "Heat" |
| IPH-20 | 1.20 |
| IPH-21 | 1.21 |
| IPH-22 | 1.22 |
