# The app model on Linux

`Shell/App` compiles on a Mac only. Its model (`Shell/App/Jarvis/AppModel*.swift` and `PhoneTest/AppModel+PhoneTest.swift`) uses little of Apple's frameworks, so with stand-ins for SwiftUI, UIKit and the app's own adapters it compiles here too, and runs over the demo phone with the files of a heavy user (`HeavyUse`: 200 skills, 100 workflows, 200 learned routines).

```
tools/app-on-linux/run.sh                 # 200 past tasks, what the app keeps
tools/app-on-linux/run.sh 5000            # as many as an old build may have left
```

Swift 6.2 in `PATH`, `Shell/scripts/bootstrap.sh` done. The first run compiles JarvisKit in release mode (about two minutes on four processors), the next ones take half a minute.

It answers three questions before a Mac is asked:

- **Does the model still compile?** Names, types and actors are checked. The views are not here.
- **How often would SwiftUI draw each screen?** `Redraws.swift` plays the main screens: each reads the properties its view reads and counts a drawing when one of them was set. The run ends with exit code 1 when a count is above its limit in `Main.swift`: a refresh with nothing new, or remote control waiting for a device, draws nothing; a task in the background draws only that it began and ended.
- **Does the start wait for something it could do later?** The app itself, not the playground, is started with remote control on. Its first screens can be drawn before the Keychain, another process on a phone, is asked for the first time.
- **Does a start behind another app know where it is?** A Shortcut starts Jarvis there, and no scene comes to say so: what keeps Jarvis awake and voice both have to know it.

The times it prints (`AppModel.init`, the longest hold of the main thread) are for comparing two versions on the same computer. They have no limit and say nothing about an iPhone.

When it does not compile although the app does, a stand-in is missing: `Sources/UIKit`, `Sources/SwiftUI` or `Sources/app/StandIns.swift`. It is a tool, not a gate: the Mac workflows decide.
