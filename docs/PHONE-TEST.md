# The phone test

One test in the app that measures what only the owner's iPhone can answer, and writes one report. Its questions come from `docs/spikes/`, `docs/research/iphone/` ("Only the phone can answer"), `docs/JARVIS-RUNNER.md` (R1 to R7) and the rows marked "phone" in `docs/QA.md`.

State: built, and tested on Linux with a whole fake iPhone that may end Jarvis at any moment. **Nothing here has run on a phone.**

## What the owner does

Before: both apps are installed (`docs/INSTALL.md`), the iPhone is off the charger with at least 40 % battery, Auto-Lock is not "Never". With a model on the iPhone (Control > On-device model) the test also says how fast it thinks and whether it stays under iOS's limit; without one a fixed load stands in. Then in Jarvis: Control > Phone test > Start.

1. **Start the runner by its icon** when Jarvis says so, with the passcode if the iPhone asks for it.
2. **Lock and unlock once** when Jarvis says so: side button, count to twenty, unlock.
3. **Read the report and share it.** With a Mac, `Shell/scripts/phone-test-report.sh` fetches it instead.

The first two come in the first five minutes. After that the iPhone works alone for about twelve minutes; it opens Settings, Safari and the Home Screen by itself and should be left alone. When Jarvis is closed on the way, by iOS or by hand, open it: the test goes on with the next step.

Three things can be ticked before the start, each with a sentence that says what will happen: how much Jarvis may compute (8 minutes more, iOS closes Jarvis once or twice), how much the runner may read (2 minutes more), and a night on the charger.

What the runner touches in the test: Settings' search field, a page of Jarvis's own, an empty page in Safari, the Home button. Nothing else is possible from there (`PhoneTestRunner`).

## What the test answers

The most important first; a number is only a name. "From" names where the question stood on 24 December 2026, and one row can answer several: S1 to S8 are the spikes with the steps they had then, R1 to R7 are in `docs/JARVIS-RUNNER.md`, a letter with a number (I3, M8) is a row of `docs/QA.md`, and "limit", "cpu", "memory", "audio", "continued", "live", "runner", "speed", "fm" and "others" are the files in `docs/research/iphone/` (`cpu-limit`, `cpu-speed`, `memory`, `audio-keepalive`, `continued-task`, `live-activity-free`, `runner-alone`, `xcuitest-speed`, `foundation-models`, `competition`). "The limit" is iOS's limit on processor time behind another app: 48 seconds in any 60.

`Shell/scripts/phone-test-report.py` applies the column "Default, and when it changes" to a report.

| # | Question | How it is measured, without the owner | What depends on it | Default, and when it changes | From |
|---|---|---|---|---|---|
| Q1 | Does the runner start by its icon, get to the back by itself, and open Jarvis? | The runner says with every screen when its process was started, when its test began, and when and how it brought Jarvis to the front. Brought there by the owner instead: no | Whether Jarvis works without a Mac at all | Start by the icon. No: `install-on-iphone.sh` starts it through Xcode at once, and the runner needs an earlier way to the back. Longer than 90 s: raise `start_wait` (120 s) | S1 1 to 3, R1, R2 a and d, runner "Icon start", "Stuck in front", I3 |
| Q2 | Does the runner stay, and does Jarvis find it again? | Every request over the whole test: minutes connected, lost connections, time to connect again; the step in which iOS took its permission to see the screen away, if it did | Whether a task of ten minutes is possible | No sound of its own in the runner, started by its icon. Lost while nobody touched it: give the runner its own silent audio. Permission gone without a lock: start it through the developer services | S1 5, 6, 8; R1; runner "Life" |
| Q3 | Does silent audio keep Jarvis running behind another app? | Jarvis writes a pulse every second; the longest gap, and the minutes behind | The way Jarvis stays awake | Silent audio alone (`KeepAlive`). A gap over 5 s: the runner has to hold Jarvis awake too | audio "Baseline", continued B, S4, B1, B5 |
| Q4 | Does iOS count processor time per thread or for all threads together? | Risky. Two threads that stay, each busy 60 % of the time, for 150 s: ended means together, alive means per thread (expected) | How fast the model may think behind another app | `CpuLimit::STRICT`: 30 s in any 60, the whole app together. Per thread: its scope from `App` to `Thread`, twice as fast with two threads | limit "Counting", cpu "Per thread or total", audio "CPU counting", continued A, S2, M9 |
| Q5 | Does the limit apply to Jarvis at all, and which is it? | iOS is asked for its own numbers, in front and behind. Risky: one thread busy all the time for 90 s; ended is expected after 48 to 60 s | Whether the engine has to rest | It has to. Alive: once more on battery, then no limits (`setCpuLimits`). Other numbers than 80 % over 60 s: 60 % of what iOS says | limit "Read the limits", "Control run"; cpu "while charging" |
| Q27 | Does a new thread begin at zero? | Risky. One thread after another, each busy for 20 s, without a pause for 150 s | Whether the engine may work without rests | One budget for all calls, although each has a thread of its own (`calls.rs`). Alive: 30 s for every call instead; then only heat limits them together | limit "New threads" |
| Q28 | Can iOS hold a thread back instead of ending Jarvis? | A busy thread asks to be held to one half for 4 s; its share is measured | A net under the engine's own rests | The rests alone. Held to about one half: ask for it at the start of each call's thread (`calls.rs`) | limit "Safety net" |
| Q31 | Does the engine rest enough by itself? | With an installed model, the last two minutes of Q13 without the test's own pauses: the most processor time in any 60 s, and how long it rested. Above 36 s the test holds it back again | Whether a task lives long enough behind another app | `CpuLimit::STRICT`. More than 36 s, or ended: `pace.rs` misses something on the iPhone; a lower limit until that is found | limit "Real model", audio "Real model", M9 |
| Q6 | How much memory does iOS give this installation? | What is free plus what Jarvis uses, in front and behind; iOS's two limits for this iPhone; whether the profile has the entitlement for more; whether iOS swaps apps out | The largest model Jarvis offers | `ModelLibrary` offers what fits the limit it reads. From 6 GB: the 4B models first. Entitlement missing: sign with it | S3, memory "Limit", "Entitlement"; cpu "Memory", live "Memory", continued C, M5, M11 |
| Q7 | How fast does the engine run with 1, 2 and 4 threads, in front and behind another app? | The installed model, or a fixed load when there is none or it does not fit; the same work in front and behind | Threads, model size, the time limit of a step | 2 threads (`PHONE_CHOSEN`). 4 when a step is then 1.4 times as fast and Q4 says per thread; 1 when the second brings less than 15 %, because Accelerate reads the prompt on the matrix unit. Behind more than 1.5 times slower than in front: no 4B model. A step over 60 s with its rests: `inferTimeout` (180 s) or a smaller model | S2, limit "Speed", cpu "Real speed of the own engine", "Is the background slower"; audio "Real model"; M8, P2 |
| Q8 | Does a typed sentence arrive complete? | 40 characters, five times into Jarvis's own page (counted there), once into the search field of Settings (read back) | How Jarvis types | Whole text at once; read back, and gone on from the first wrong character (`typing.rs`). Characters missing: type in pieces of ten | S5 1, speed "type 20 texts", runner "Typing", PLAN 3.3 |
| Q9 | Does a tap land where it should, and how soon? | Nine points on Jarvis's own page; the page notes where and when each touch came | Every tap | Points of the screen, unscaled. More than 3 points off: correct `XCUITestPhoneRunner.point`. Slower than 700 ms: raise `settleAfterAction` | S1 7, S7 9 |
| Q29 | Is a tap lost on an app that has only just opened, or slow beside something that moves? Does Home come every time? | A touch right after Jarvis comes to the front, three times; two touches beside an endless animation; Home pressed four times | Pauses after opening an app, and after Home | None. First taps lost: half a second after opening. Slower than 2 s beside a movement: send the touch without waiting for rest. Home does not come: look, and press again | others "First tap", "Idle wait"; speed "Press Home" |
| Q10 | How long does reading a screen take, and how big are the trees? | Settings, a page of Jarvis's own in Safari, the Home Screen, five reads each: time, elements, depth, characters | Time limits, prompt size | `observeTimeout` 20 s. Slowest read over 8 s: 2.5 times that. More than 1,500 elements or 60,000 characters: shorten before the prompt | S1 7, S5 6 |
| Q11 | What do the lock signals say, and does everything go on after unlocking? | While locked and after: each signal once a second, whether the runner answers, the time until the first screen is read again | Pause and resume | `LockJudge` believes the notification alone for 12 s. Lock screen seen later than that: raise it. Runner gone, or iOS lets it see nothing any more: every lock ends its work, and the guide has to say so | S8 1 to 3, 5; S5 9, 10; S1 9; R3; continued H |
| Q12 | Can the runner name the app in front by itself? | The page in Safari is opened by its address, not by the app's id: which way named it | How often Jarvis has to ask | The private way, then a list of known apps. Not by the private way: repair it first, unknown apps ask at every step | architecture, open device facts |
| Q13 | How warm does it get, and what is left of the speed after ten minutes? | Ten minutes of work behind the page in Safari, 30 s of processor time in any 60: heat state, speed per minute, battery | The pace, the times Jarvis plans with | Step times are planned at 75 % of the cool speed. Less is left: plan with that. State "serious" before the end: `CpuLimit::STRICT` to 20 s | cpu "Ten minutes", limit "Real model", audio "Battery", M8 |
| Q14 | Which instructions does the chip have, and does this build have an engine? | `hw.optional.arm`: DotProd, I8MM, SME, SME2 and its width; what the engine says it was built with, once a model is open; whether iOS would lend the graphics chip behind another app (`supportedResources`) | Build flags of the engine | `phone_arch` in `build-xcframework.sh` (`armv8.6-a+dotprod+i8mm+fp16`), with Accelerate, without KleidiAI. One of them missing on the chip: drop it, the engine refuses every model otherwise. No engine: build it with `JARVIS_LLM=1` and repeat the test. The engine without Accelerate: several times slower, repair the build | cpu "Read once", continued C, M10 |
| Q15 | Does a Live Activity update arrive while Jarvis is behind another app? | Six numbered updates; the runner looks for the number in the Dynamic Island on the Home Screen | What the Live Activity may promise | Nothing depends on it. All arrive: the step count can be relied on | live "updates", B3, B6 |
| Q16 | Is Apple's own model there, how fast, and when does iOS cut it off behind another app? | One small request in front, then one every 4 s behind until the first refusal, 15 at most, then one more in front | Apple's model as second choice | About a dozen requests behind other apps. None or one: do not offer it for tasks. 15 without a refusal: no limit was met. Not there: say which reason iOS gives | fm 1, 3, 11, 13, 15; S2 option B; M7 |
| Q17 | Do the runner's taps keep the iPhone from locking itself? | In Q13 the runner taps the empty page every 20 s: is the iPhone still unlocked after ten minutes | Long tasks and Away mode | Taps are enough. Locked: a key press every 10 s, or Auto-Lock "Never" as a condition. (Says nothing when Auto-Lock is "Never" already) | S7 7, S8 7 |
| Q18 | Does silent audio come back by itself after an interruption, behind another app? | The audio session is closed as a call does it; how long until it plays again, and the error code when it does not | What happens after a call | `KeepAlive` takes it back within seconds. Refused: the runner brings Jarvis to the front for it | audio "Restart", "Rescue" |
| Q19 | How long is Jarvis in front and back again? | The runner opens Jarvis, then the other app, three times | Whether the model could think in front, on the graphics chip | Not done. Under 3 s there and back: worth building for long prompts | S2 option C, audio "Rescue", others "Flip" |
| Q20 | Does the runner see a notification banner? | Jarvis sends itself a notification while Safari is in front | Taps under a banner are held back | `BannerCover.identifier`. Not seen: find its new name before anything else is tapped | S5 7, architecture, open device facts |
| Q21 | Does a permission sheet get in the way? | At each step: did something cover Jarvis for longer than 2 s; does the runner see a system alert | Order of the first-run screen | None expected on 127.0.0.1. One comes: bring it up during setup | live "local network", F2 |
| Q22 | What did signing do to the app? | Form of the bundle id (as built, with a team id, other), a key kept in the Keychain, the extension there, days left | Finding the runner, Live Activity | Nothing assumed. Id "other", no Keychain or no extension: the installation guide has to say what to choose | live "Identity", "Keychain", S6 |
| Q23 | Does the screen stay dark while Jarvis works? | Brightness 0, Settings in front for 10 s, brightness read, then put back | Away mode | Works dark. Comes back up: Away mode is dark only while Jarvis waits | S7 1, 5 |
| Q24 | Does Jarvis learn why iOS ended it? | After Q4 or Q5: what MetricKit counted, and what the last pulse says | What Jarvis tells the owner | The pulse decides, MetricKit confirms. They differ: trust MetricKit | limit 17, continued 6, audio "at each launch", B7 |
| Q25 | Does the limit hit the runner too? | The runner says with every screen how much processor time it has used: what one read costs. Risky: it reads without a pause for two minutes | Pauses between looks | None needed. A read costs more than 1 s, or ended: at most 30 s of reading in any 60 | limit "Runner", speed "runner's CPU", cpu "test runner" |
| Q30 | Does iOS tell apps that the screen is being recorded while the runner reads it? | Jarvis asks iOS whether its own screen is recorded | Apps that hide their content from recordings | Not expected. Yes: such apps hide it from Jarvis, and the guide has to say so | speed "isCaptured" |
| Q26 | Does all of it last a night? | Ticked by the owner. Once a minute: is Jarvis there, does the runner still see the screen; from the fourth hour on nobody uses the runner for two and a half hours; battery at both ends | Listening, Away mode, workflows at night | Not promised. Eight hours without a gap: may be promised on the charger. Permission gone: the owner has to start the runner again, said where a workflow is planned | S1 10, S4, S7 10, S8 4, runner "Life", "Lost permission", V4 |

## What stays with the owner

One line each; the spikes in brackets have the steps. None of it blocks the builders; the first four matter most.

- **A real task** (after a model is installed): "Open Settings and turn on Dark Mode", then something in Safari and in one app from the App Store. Which step failed? (S1; S1 7, M8, B5)
- **The `.ipa` files** with iloader: are both accepted, does the runner find its Jarvis? (S6; live "Account", "Slots", "Certificates", I2)
- **Passcode:** when did the iPhone ask for it: first start, a start within the hour, after a night, after a restart? (S1; runner and speed "Passcode")
- **After a restart of the iPhone:** what had to be done again, and how long did it take? (S8; S1 11, S8 12, runner "Image after a restart")
- **Locked for half an hour:** does Jarvis then say "Connected" or "Stopped by iOS", and is it true? (S1; S1 9, R3, runner "Lost permission")
- **The runner closed and opened again** during a task: do Jarvis, its words and its model stay? (S1; runner "Runner restart during a task")
- **Storage:** the free space before and after a day with the runner; Apple's test framework films the screen unless its three switches work. (S1; speed "free space")
- **A call, a timer that rings, Siri, AirPods in and out** during a task: does Jarvis go on by itself? (S8, S4; audio "Calls", "Other interrupters", "Routes"; continued I; S8 11; B2)
- **Stop** in the Live Activity and Jarvis's controls, with another app in front and on the locked iPhone; a Shortcut spoken to the locked iPhone. (S8; live "Stop button", "Locked phone", "Control"; S8 9)
- **Signing in:** a saved password, a passkey, Face ID, Apple Pay. What does Jarvis say while the sheet is up? (S5; S5 2, 3; L5)
- **System surfaces:** a real permission question, Control Centre, the share sheet with AirDrop. (S5; S5 4, 5, 8)
- **"Hey Jarvis"** from 1 m and 3 m, also locked, with other apps that use the microphone, over a day; false alarms in half an hour of talk. (S4; S8 10, V4, speech)
- **Away mode face down:** does the runner still read and tap with the display off? (S7; S7 3, 4, 6, 9)
- **Camera, Maps and a game** in front with the model loaded: is Jarvis still there? (S3; memory "Does the model stay", audio "Memory", runner "Memory", continued J)
- **Heavy and guarded apps:** a video feed, a full-screen game, a bank app. Does the runner still answer, does the app start at all? (speed "TikTok", "bank apps"; others "Tree coverage")
- **From a second device** on the same Wi-Fi: `nc -vz <the iPhone's address> 47831` is refused. After a start through Xcode: `find Shell/build/iphone -name '*.xcresult'` finds nothing. (S1; R6, R7)
- **A second iPhone or Mac** as remote control: the question about the local network, finding each other. (live "local network")
- **An alarm** set by Jarvis: does it ring while a Focus is on? (live "Free-build check")
- **Day 7, airplane mode, mobile data only:** what still opens when the signature has run out, and without a network? (live "Expiry", "Offline"; runner "Expiry", "Mobile data")
- **Both volume buttons held** during a task: does everything stop, and does Jarvis say "Stopped by iOS"? (S1; runner "Volume buttons")

## Left out, and why

- Graphics chip and Neural Engine behind another app, starting the microphone from there: Apple's documents say no. (S2 options A and D, audio "Microphone")
- A continued processing task and an assertion held by the runner: only if Q3 or Q4 goes badly; they need code that does not exist. (continued B to H, L)
- KleidiAI, LiteRT-LM, other quantisations, weights copied for the i8mm instructions instead of mapped for Accelerate: other builds, not other phone settings; measured on Arm machines first. The test measures the build it is in, with Accelerate; installing another build and starting the test again compares them. (cpu "three builds", "LiteRT-LM", "GPU trap"; memory "Copy on or off", "Address space")
- The limit with the microphone open, or while charging; how many seconds a silent Jarvis with a loaded model has left. Each needs a kill of its own, and nothing depends on it yet. (limit "Microphone", "Real model"; memory "Audio stopped")
- iOS's own reports (JetsamEvent, cpu_resource) and Console on a Mac: only when the report's reason for an end is not enough. (limit, memory)
- Refusals, schema sizes and picking elements with Apple's model: need the recorded screens, a later test. (fm 9 to 12)
- Mounting the disk image from the phone, with and without a VPN, SideStore or a second runner beside ours: no code for it yet. (runner "SideStore", "VPN off", "Without a VPN", "Two runners"; live "Without LocalDevVPN"; others "pairing record")
- Reading apps that stay in the background, Shortcuts started by silent notifications, text recognition beside the tree, how often apps of the owner's fail: other projects' ideas without code here, and the test opens none of the owner's apps. (others "Background reading", "Shortcuts", "Model"; speed "React Native", "Flutter", "Settings switch")
- Automation inside Jarvis itself, recording the screen with ScreenCaptureKit: other designs, with builds of their own. (others "One app", "ScreenCaptureKit")
- Entering the passcode or pressing the side button through the runner: Jarvis never does the first, and Q11 does not need the second. (S8 6, 8, 13)

## For builders

**Where it is.** Everything that decides is in `Shell/Sources/JarvisKit/PhoneTest` and tested on Linux on a whole fake iPhone (`Tests/JarvisKitTests/Support/PhoneTestFakes.swift`): its clock goes on only when somebody waits, its owner does what the test asks for, and iOS ends Jarvis when it computes too much. The iPhone's side is in `Shell/App/Jarvis/PhoneTest`. `PhoneTestUITests` runs the harmless part once in the simulator, the gallery pictures its screens.

**What holds it together.**

- A step is written down before it starts and after it ends (`PhoneTestRecord`), and never runs twice. A pulse, once a second on a thread of its own, says what was going on last (`PhoneTestPulse`). At its next start Jarvis names the step in which it ended and why, by the pulse and, a day later, by MetricKit (`PhoneTestEnding`), and goes on with the next one.
- It measures what tasks use, not copies: `KeepAlive` for the silent sound, `RunActivityPort`, the engine with the installed model and its own rests, `AppleModelProvider`, the runner over its real channel. The runner adds a note about itself to every snapshot (`RunnerFacts`).
- The steps cannot reach the runner, only `PhoneTestRunner`: it opens four things, touches three, and types one sentence. Every touch names the app it is for.
- Nothing private can get into the record: a value is a number, a list of numbers, yes or no, a version, or a word written in the source (`PhoneTestValue`).
- No task starts while it runs (`PhoneTest.refusal`), and "Hey Jarvis" is off.

**To add a question:** a row in the table above; a step in `PhoneTestStepID` with that number in `questions`, or a reading in a step that is there; a rule in `Shell/scripts/phone-test-report.py`. Tests hold the three together. Then write the example again (`JARVIS_WRITE_EXAMPLES=1 swift test --filter PhoneTestPartsTests/example`), which the reader's tests read.

**Names of steps and readings** are in reports people keep: do not rename them. `PhoneTestRecord.currentVersion` goes up when their meaning changes, and the reader refuses what it does not know.
