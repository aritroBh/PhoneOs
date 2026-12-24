# The phone test

One test in the app that measures what only the owner's iPhone can answer, and writes one report. Its questions come from `docs/spikes/`, `docs/research/iphone/` ("Only the phone can answer"), `docs/JARVIS-RUNNER.md` (R1 to R7) and the rows marked "phone" in `docs/QA.md`.

State: the list of questions is complete; the test is being built. **Nothing here has run on a phone.**

## What the owner does

Before: both apps are installed (`docs/INSTALL.md`), the iPhone is off the charger with at least 40 % battery. Then in Jarvis: Control > Phone test > Start.

1. **Start the runner by its icon** when Jarvis says so, with the passcode if the iPhone asks for it.
2. **Lock and unlock once** when Jarvis says so: side button, count to twenty, unlock.
3. **Read the report and share it.**

The first two come in the first five minutes. After that the iPhone works alone for about twelve minutes; it opens Settings, Safari and the Home Screen by itself and should be left alone.

## What the test answers

In the order of importance. "From" names where the question stood, and one row can answer several: S1 to S8 are the spikes, R1 to R7 are in `docs/JARVIS-RUNNER.md`, a letter with a number (I3, M8) is a row of `docs/QA.md`, and "cpu", "audio", "continued", "live", "runner" and "fm" are the files in `docs/research/iphone/`. "The limit" is iOS's limit on processor time behind another app: 48 seconds in any 60.

| # | Question | How it is measured, without the owner | What depends on it | Default, and when it changes | From |
|---|---|---|---|---|---|
| Q1 | Does the runner start by its icon, get to the back by itself, and open Jarvis with its key? | Jarvis is opened afresh by the runner, with a new key and the runner's own times (process started, test began, Jarvis opened). Opened by the owner instead: no | Whether Jarvis works without a Mac at all | Start by the icon. No: `install-on-iphone.sh` starts it through Xcode at once, and the runner needs an early way to the back. Longer than 90 s: raise `start_wait` (120 s) | S1 1 to 3, R1, R2 a, runner "Icon start", I3 |
| Q2 | Does the runner stay, and does Jarvis find it again? | Every request over the whole test: minutes connected, lost connections, time to connect again | Whether a task of ten minutes is possible | No sound of its own in the runner. Lost while nobody touched it: give the runner its own silent audio | S1 5, 6, 8; R1; runner "Life" |
| Q3 | Does silent audio keep Jarvis running behind another app? | Jarvis writes a pulse every second; the longest gap, and the minutes behind | The way Jarvis stays awake | Silent audio alone. A gap over 5 s: the runner has to hold Jarvis awake too | audio "Baseline", continued B, S4, B1, B5 |
| Q4 | Does iOS count processor time per thread or for all threads together? | Risky. Two threads, each busy 60 % of the time, for 150 s: ended means together, alive means per thread | How fast the model may think behind another app | 30 s in any 60, all threads together. Per thread: 36 s in any 60 for each of up to four threads | cpu 1, audio "CPU counting", continued A, S2, M9 |
| Q5 | Does the limit apply to Jarvis at all? | Risky. One thread busy all the time for 90 s: ended is expected after 48 to 60 s | Whether the model has to pause | It has to. Alive: once more on battery, then the pauses can go | cpu 1, 2 |
| Q6 | How much memory does iOS give this installation? | `os_proc_available_memory` plus what Jarvis uses, and whether the entitlement for more memory is in the signature | The largest model Jarvis offers | 3.3 GB assumed: nothing above the 2B class. From 6 GB: the 4B class. Entitlement missing: sign with it | S3, cpu "Memory", live "Memory", M5, M11 |
| Q7 | How fast does the engine run with 1, 2 and 4 threads, in front and behind another app? | The installed model, or a fixed load when there is none; the same work in front and behind | Threads, model size, the time limit of a step | 2 threads. 4 when they bring 1.4 times as much and Q4 says per thread. Behind more than 1.5 times slower than in front: no 4B model. A step over 60 s: `inferTimeout` (180 s) or a smaller model | S2, cpu 3, 4; audio "Real model"; M8, P2 |
| Q8 | Does a typed sentence arrive complete? | 40 characters, three times into Jarvis's own page (counted there), once into the search field of Settings (read back) | How Jarvis types | Whole text, read back, repeated once. Characters missing: type in pieces of ten | S5 1, runner "Typing", PLAN 3.3 |
| Q9 | Does a tap land where it should, and how soon? | Nine points on Jarvis's own page; the page notes where and when each touch came | Every tap | Points of the screen, unscaled. More than 3 points off: correct `XCUITestPhoneRunner.point`. Slower than 700 ms: raise `settleAfterAction` | S1 7, S7 9 |
| Q10 | How long does reading a screen take, and how big are the trees? | Settings, a page of Jarvis's own in Safari, the Home Screen, five reads each: time, elements, depth, characters | Time limits, prompt size | `observeTimeout` 20 s. Slowest read over 8 s: 2.5 times that. More than 1,500 elements or 60,000 characters: shorten before the prompt | S1 7, S5 6, cpu "Real screens" |
| Q11 | What do the lock signals say, and does everything go on after unlocking? | While locked and after: each signal once a second, whether the runner answers, the time until the first screen is read again | Pause and resume | `LockJudge` believes the notification alone for 12 s. Lock screen seen later than that: raise it. Runner gone: it must be started again, and Jarvis must say so | S8 1 to 3, 5; S5 9, 10; S1 9; R3; continued G |
| Q12 | Can the runner name the app in front by itself? | The page in Safari is opened by its address, not by the app's id: which way named it | How often Jarvis has to ask | The private way, then a list of known apps. Not by the private way: repair it first, unknown apps ask at every step | architecture, open device facts |
| Q13 | How warm does it get, and what is left of the speed after ten minutes? | Ten minutes of work at the pace of Q4's default behind the page in Safari: heat state, speed per minute, battery | The pace, the times Jarvis plans with | Step times are planned at 75 % of the cool speed. Less is left: plan with that. State "serious" before the end: 20 s in any 60 | cpu "Ten minutes", audio "Battery", M8 |
| Q14 | Which instructions does the chip have, and does the engine use them? | `hw.optional.arm`: DotProd, I8MM, SME, SME2 and its width; what the engine says it was built with | Build flags of the engine | `armv8.6-a+dotprod+i8mm+fp16`. One of them missing on the chip: drop it, the engine would crash. SME2 there: a KleidiAI build is worth measuring | cpu "Read once", "KleidiAI", M10 |
| Q15 | Does a Live Activity update arrive while Jarvis is behind another app? | Six numbered updates; the runner looks for the number on the Home Screen | What the Live Activity may promise | A timer and Stop only. All arrive: show the step count | live "updates", B3, B6 |
| Q16 | Is Apple's own model there, how fast, and when does iOS cut it off behind another app? | One small request in front, then one every 4 s behind until the first refusal, 15 at most, then one more in front | Apple's model as second choice | 7 calls per process behind other apps. Fewer or more: that number. Not there: say which reason iOS gives | fm 1, 3, 11, 13, 15; S2 option B; M7 |
| Q17 | Do the runner's taps keep the iPhone from locking itself? | In Q13 the runner taps the empty page every 20 s: is the iPhone still unlocked after ten minutes | Long tasks and Away mode | Taps are enough. Locked: a key press every 10 s, or Auto-Lock "Never" as a condition. (Says nothing when Auto-Lock is "Never" already) | S7 7, S8 7 |
| Q18 | Can silent audio be started again from behind another app? | Stopped on purpose, started again after 1 s and after 5 s; the error code | What happens after a call | Start it again from behind. Refused: the runner brings Jarvis to the front for it | audio "Restart", "Rescue" |
| Q19 | How long is Jarvis in front and back again? | The runner opens Jarvis, then the other app, three times | Whether the model could think in front, on the graphics chip | Not done. Under 3 s there and back: worth building for long prompts | S2 option C, audio "Rescue" |
| Q20 | Does the runner see a notification banner? | Jarvis sends itself a notification while Settings is in front | Taps under a banner are held back | `BannerCover.identifier`. Not seen: find its new name before anything else is tapped | S5 7, architecture, open device facts |
| Q21 | Does a permission sheet get in the way? | At each step: did something cover Jarvis, did the runner see a system alert | Order of the first-run screen | None expected on 127.0.0.1. One comes: bring it up during setup | live "local network", F2 |
| Q22 | What did signing do to the app? | Form of the bundle id (as built, with a team id, other), key kept in the Keychain, extension there, shared folder, days left | Finding the runner, Live Activity | Nothing assumed. Id "other", no Keychain or no extension: the installation guide has to say what to choose | live "Identity", "Keychain", S6 |
| Q23 | Does the screen stay dark while Jarvis works? | Brightness 0, Settings in front for 10 s, brightness read, then put back | Away mode | Works dark. Comes back up: Away mode is dark only while Jarvis waits | S7 1, 5 |
| Q24 | Does Jarvis learn why iOS ended it? | After Q4 or Q5: what MetricKit counted, and what the last pulse says | What Jarvis tells the owner | The pulse decides, MetricKit confirms. They differ: trust MetricKit | continued 6, audio "at each launch", B7 |
| Q25 | Does the limit hit the runner too? | Risky. It reads the screen without a pause for two minutes | Pauses between looks | None needed. Ended: at most 30 s of reading in any 60 | cpu "test runner", runner "CPU" |
| Q26 | Does all of it last a night? | Ticked by the owner. Once a minute: is Jarvis there, does the runner answer; battery at both ends | Listening, Away mode, workflows at night | Not promised. Eight hours without a gap: may be promised on the charger | S1 10, S4, S7 10, S8 4, runner "8-hour mark", V4 |

## What stays with the owner

One line each. None of it blocks the builders; the first four matter most.

- **A real task** (after a model is installed): "Open Settings and turn on Dark Mode", then something in Safari and in one app from the App Store. Which step failed? (S1 7, M8, B5)
- **The `.ipa` files** with SideStore or AltStore: are both accepted, does the runner find its Jarvis? (S6 part B, live "Account", "Slots", "Certificates", I2)
- **Passcode:** when did the iPhone ask for it: first start, a start within the hour, after a night, after a restart? (runner "Passcode")
- **After a restart of the iPhone:** what had to be done again, and how long did it take? (S1 11, S8 12, runner "Image after a restart")
- **A call, a timer that rings, Siri, AirPods in and out** during a task: does Jarvis go on by itself? (audio "Calls", "Other interrupters", "Routes"; continued H; S8 11; B2)
- **Stop** in the Live Activity, with another app in front and on the locked iPhone; a Shortcut spoken to the locked iPhone. (live "Stop button", "Locked phone"; S8 9)
- **Signing in:** a saved password, a passkey, Face ID, Apple Pay. What does Jarvis say while the sheet is up? (S5 2, 3; L5)
- **System surfaces:** a real permission question, Control Centre, the share sheet with AirDrop. (S5 4, 5, 8)
- **"Hey Jarvis"** from 1 m and 3 m, also locked; false alarms in half an hour of talk. (S4, S8 10, V4)
- **Away mode face down:** does the runner still read and tap with the display off? (S7 3, 4, 6, 9)
- **Camera, Maps and a game** in front with the model loaded: is Jarvis still there? (audio "Memory", runner "Memory", continued I)
- **From a second device** on the same Wi-Fi: `nc -vz <the iPhone's address> 47831` is refused. After a start through Xcode: `grep -rl JARVIS_RUNNER_KEY Shell/build/iphone` finds nothing. (R6, R7)
- **A second iPhone or Mac** as remote control: the question about the local network, finding each other. (live "local network")
- **An alarm** set by Jarvis: does it ring while a Focus is on? (live "Free build check")
- **Day 7 and airplane mode:** what still opens when the signature has run out, and without a network? (live "Expiry", "Offline"; runner "Expiry")
- **Both volume buttons held** during a task: does everything stop? (runner "Volume buttons")

## Left out, and why

- Graphics chip and Neural Engine behind another app, starting the microphone from there: Apple's documents say no. (S2 options A and D, audio "Microphone")
- A continued processing task and an assertion held by the runner: only if Q3 or Q4 goes badly; they need code that does not exist. (continued A to G, K)
- KleidiAI, LiteRT-LM, other quantisations: other builds, not other phone settings; measured on Arm machines first. (cpu 5, 6)
- Refusals, schema sizes and picking elements with Apple's model: need the recorded screens, a later test. (fm 9 to 12)
- Mounting the disk image from the phone, with and without a VPN, two runners at once: no code for it yet. (runner "With a VPN", "Without a VPN", "Two runners")
- Entering the passcode or pressing the side button through the runner: Jarvis never does the first, and Q11 does not need the second. (S8 6, 8, 13)
