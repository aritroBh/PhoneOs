# S1: The runner on the phone

Question: does Jarvis's own runner start on an iPhone 17 Pro Max with iOS 27 and a free Apple ID, stay alive, and drive other apps?

**The phone test answers** (`docs/PHONE-TEST.md`, Q1, Q2, Q8 to Q12, Q25, Q26, Q29): the start by the icon and how long it takes, whether the runner leaves the front by itself, the connection, reading, tapping and typing, locking for a minute, and with a tick a whole night. Do it first. Here is what it cannot do.

## What others report (checked on the web, 2026-12-24)

- A test runner app without its own copy of Apple's test libraries uses the iPhone's, from the developer disk image, and can then be started without Xcode ([Appium](https://appium.github.io/appium-xcuitest-driver/latest/guides/run-preinstalled-wda/)). Ours is packed that way.
- Started like that it is in front, and Apple's test framework gives it 30 seconds to get to the background. With the disk image of Xcode 27 that failed on iOS 26.5.2 and 26.7 ("Failed to background test runner within 30.0s", code 10300) and worked on iOS 27.0 ([appium 22636](https://github.com/appium/appium/issues/22636), [driver 2985](https://github.com/appium/appium-xcuitest-driver/issues/2985)). Three projects cure it by sending the runner to the background themselves, and so does ours: after two seconds, unless iOS is asking for the passcode.
- Others start their runner by its icon with a free Apple ID; some reports say that it closes at once, mostly because the disk image was not mounted (`docs/research/iphone/runner-alone.md`, with sources).

## By hand

| # | Do | Write down | If it fails |
|---|---|---|---|
| 1 | `Shell/scripts/install-on-iphone.sh --start` | Its last lines | `--start --through-xcode`, then go on |
| 2 | Tap the runner's icon while it runs | Its title; does Jarvis stay as it was? Then "Open Jarvis" | |
| 3 | Type a few words into Jarvis without sending them. Close the runner in the app switcher and tap its icon | Are the words still there? (Jarvis must not be started again: both keep the key) | |
| 4 | Close Jarvis in the app switcher, open it by its icon, look at Jarvis > Apps > Runner and model | Is the runner "Connected" again by itself? | The sentence under it, then Runner > Open Jarvis |
| 5 | Ask for "Open Settings and turn on Dark Mode" (needs a model), then the same kind of task in Safari and in one app from the App Store | Per app: opened, tapped, typed, scrolled; what the Live view showed | Which step failed, and its text |
| 6 | Hold both volume buttons while a task runs. Everything must stop | What does Jarvis say, and what does the runner's screen say? | |
| 7 | Restart the iPhone. Unlock. Tap the runner's icon | What happens? Then step 1 again | |

Every time the iPhone asks for the passcode, note after what: a first start, a second one, a restart, a night.

Once, for safety:

- From a second device on the same Wi-Fi, with the runner running: `nc -vz <the iPhone's address> 47831`. It must be refused (the runner listens on the iPhone itself only).
- After a run with `--through-xcode`: `grep -rl JARVIS_RUNNER_KEY Shell/build/iphone`. It must find nothing (the key must not be in Xcode's records).

## Pass / fail

Pass: the phone test has answers to Q1, Q2 and Q8 to Q10, step 5 works in all three apps, and there is a way back after a restart. If only `--through-xcode` works, Jarvis runs only while a Mac is connected: that is a fail with a clear cause, send the runner's log (`Shell/build/iphone/logs`) and the versions.

If nothing works: try LoopCtrl (`docs/RUNNER.md`; choose the text runner in Jarvis under Apps > Endpoints). It tells whether plain UI automation works on this iOS at all.
