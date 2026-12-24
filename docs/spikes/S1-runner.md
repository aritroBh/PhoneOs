# S1: The runner on the phone

Question: does Jarvis's own runner start on an iPhone 17 Pro Max with iOS 27 and a free Apple ID, stay alive, and drive other apps?

Do this after S6. Work from top to bottom: each step answers what the next one needs. When a step fails, write it down and go on where the table says.

## What others report (checked on the web, 2026-12-24)

- A test runner app without its own copy of Apple's test libraries uses the iPhone's, from the developer disk image, and can then be started without Xcode ([Appium](https://appium.github.io/appium-xcuitest-driver/latest/guides/run-preinstalled-wda/)). Ours is packed that way.
- Started like that it is in front, and Apple's test framework gives it 30 seconds to get to the background. With the disk image of Xcode 27 that failed on iOS 26.5.2 and 26.7 ("Failed to background test runner within 30.0s", code 10300) and worked on iOS 27.0 ([appium 22636](https://github.com/appium/appium/issues/22636), [driver 2985](https://github.com/appium/appium-xcuitest-driver/issues/2985)). Two projects cure it by sending the runner to the background themselves, and so does ours: after two seconds, unless iOS is asking for the passcode.
- A runner that runs can lose its permission: by both volume buttons, and in some reports after a lock, after an hour and a half without use, or after a night. Only a new start helped. Jarvis should then say "Stopped by iOS".
- Others start their runner by its icon with a free Apple ID; some reports say that it closes at once, mostly because the disk image was not mounted (`docs/research/iphone/runner-alone.md`, with sources).

## Steps

| # | Do | Write down | If it fails |
|---|---|---|---|
| 0 | Settings > Developer | Was "Enable UI Automation" on already? | Switch it on |
| 1 | `Shell/scripts/install-on-iphone.sh --start` | Its last lines. On the iPhone: a passcode question? Does the runner leave the front by itself after two seconds? How many seconds until Jarvis opens? | `--start --through-xcode`, then go on with step 5 |
| 2 | Close the runner in the app switcher. Unplug the cable. Tap the runner's icon. | The same | Step 3 |
| 3 | Only if the runner stayed in front in 1 or 2: start it again and swipe to the Home Screen at once | Does Jarvis open within a minute? | Go on with `--through-xcode` |
| 4 | Tap the runner's icon while it runs | Its title; does Jarvis stay as it was? Then "Open Jarvis" | |
| 4a | Type a few words into Jarvis without sending them. Close the runner in the app switcher and tap its icon | Are the words still there? (Jarvis must not be started again: both keep the key) | Go on |
| 5 | Jarvis > Apps > Runner and model | The Runner tile, word for word | The sentence under it |
| 6 | Close Jarvis in the app switcher, open it by its icon | Is it "Connected" again by itself, and after how many seconds? | Runner > Open Jarvis |
| 7 | Ask for "Open Settings and turn on Dark Mode" (needs a model, `docs/MODEL-EVAL.md`), then the same kind of task in Safari and in one app from the App Store | Per app: opened, tapped, typed, scrolled; what the Live view showed | Which step failed, and its text |
| 8 | Use other apps for 10 minutes, then look at step 5 again | Connected? | Title of the runner's screen |
| 9 | Lock the iPhone for 2 minutes, unlock, step 5. The same with 30 minutes | "Connected" or "Stopped by iOS"? Is it true (step 7 again)? | Close the runner, open it again |
| 10 | Leave it overnight on the charger, step 5 | The same | Since when not (Jarvis > Activity) |
| 11 | Restart the iPhone. Unlock. Tap the runner's icon | Does it stay open (then the disk image has survived the restart)? If not: `--start`, step 5 | |

Every time the iPhone asks for the passcode, note after what: a first start, a second one, a restart, a night.

Also once, with the runner running:

- Hold both volume buttons while a task runs. Everything must stop. Jarvis should say "Stopped by iOS" under Apps > Runner and model, and the runner's screen "iOS has stopped the runner". What do they say?
- From a second device on the same Wi-Fi: `nc -vz <the iPhone's address> 47831`. It must be refused (the runner listens on the iPhone itself only).
- After a run with `--through-xcode`: `find Shell/build/iphone -name '*.xcresult'`. It must find nothing: Xcode's records hold the key Jarvis was started with and every text that was typed, so the script deletes them.

## Pass / fail

Pass: tap, type, swipe and reading the screen work in Settings, Safari and one other app; the runner survives an app switch; step 1 or 2 works, and so does the way back after a restart. If only `--through-xcode` works, Jarvis runs only while a Mac is connected: that is a fail with a clear cause, send the runner's log (`Shell/build/iphone/logs`) and the versions.

If nothing works: try LoopCtrl (`docs/RUNNER.md`; choose the text runner in Jarvis under Apps > Endpoints). It tells whether plain UI automation works on this iOS at all.
