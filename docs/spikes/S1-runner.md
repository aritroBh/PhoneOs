# S1: The runner on the phone

Question: does Jarvis's own runner start on an iPhone 17 Pro Max with iOS 27 and a free Apple ID, stay alive, and drive other apps?

Do this after S6. Work from top to bottom: each step answers what the next one needs. When a step fails, write it down and go on where the table says.

## What others report (checked on the web, 2026-12-24)

- A test runner app without its own copy of Apple's test libraries uses the iPhone's, from the developer disk image, and can then be started without Xcode ([Appium](https://appium.github.io/appium-xcuitest-driver/latest/guides/run-preinstalled-wda/)). Ours is packed that way.
- Started like that it is in front, and Apple's test framework gives it 30 seconds to get to the background. With the disk image of Xcode 27 that failed on iOS 26.5.2 and 26.7 ("Failed to background test runner within 30.0s", code 10300) and worked on iOS 27.0 ([appium 22636](https://github.com/appium/appium/issues/22636), [driver 2985](https://github.com/appium/appium-xcuitest-driver/issues/2985)). Appium therefore no longer starts it with `devicectl` on iOS 27. One runner that does not answer on iOS 27.2 has no diagnosis yet ([mobilecli 557](https://github.com/mobile-next/mobilecli/issues/557)).
- Nobody describes starting it by the icon, or helping it to the background by hand. Steps 1 and 3 find out.

## Steps

| # | Do | Write down | If it fails |
|---|---|---|---|
| 1 | `Shell/scripts/install-on-iphone.sh --start` | Its last lines. On the iPhone: a passcode question? How many seconds until Jarvis opens? | `--start --through-xcode`, then go on with step 5 |
| 2 | Close the runner in the app switcher. Unplug the cable. Tap the runner's icon. | The same three things | Step 3 |
| 3 | Only if the runner stayed in front in 1 or 2: start it again and swipe to the Home Screen at once | Does Jarvis open within a minute? | Go on with `--through-xcode` |
| 4 | Tap the runner's icon while it runs | Its title; does Jarvis stay as it was? Then "Open Jarvis" | |
| 5 | Jarvis > Apps > Connections | The Runner tile, word for word | The sentence under it |
| 6 | Close Jarvis in the app switcher, open it by its icon | Is it "Connected" again by itself, and after how many seconds? | Runner > Open Jarvis |
| 7 | Ask for "Open Settings and turn on Dark Mode" (needs a model, `docs/MODEL-EVAL.md`), then the same kind of task in Safari and in one app from the App Store | Per app: opened, tapped, typed, scrolled; what the Live view showed | Which step failed, and its text |
| 8 | Use other apps for 10 minutes, then look at step 5 again | Connected? | Title of the runner's screen |
| 9 | Lock the iPhone for 2 minutes, unlock, step 5 | Connected? | The same |
| 10 | Leave it overnight on the charger, step 5 | Connected? | Since when not (Jarvis > Activity) |
| 11 | Restart the iPhone. Unlock. Tap the runner's icon | What happens? Then `--start`, step 5 | |

Also once, with the runner running:

- From a second device on the same Wi-Fi: `nc -vz <the iPhone's address> 47831`. It must be refused (the runner listens on the iPhone itself only).
- After a run with `--through-xcode`: `grep -rl JARVIS_RUNNER_KEY Shell/build/iphone`. It must find nothing (the key must not be in Xcode's records).

## Pass / fail

Pass: tap, type, swipe and reading the screen work in Settings, Safari and one other app; the runner survives an app switch; step 1 or 2 works, and so does the way back after a restart. If only `--through-xcode` works, Jarvis runs only while a Mac is connected: that is a fail with a clear cause, send the runner's log (`Shell/build/iphone/logs`) and the versions.

If nothing works: try LoopCtrl (`docs/RUNNER.md`; choose the text runner in Jarvis under Apps > Endpoints). It tells whether plain UI automation works on this iOS at all.
