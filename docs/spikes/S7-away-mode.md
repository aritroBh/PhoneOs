# S7: Away mode (dark but not locked)

Question: can the iPhone look off, stay unlocked, and still be driven by the runner and woken by voice?

**The phone test answers** (`docs/PHONE-TEST.md`, Q17, Q23, Q26): whether brightness 0 stays when another app comes to the front, whether the runner's taps keep the iPhone from locking itself, and with a tick whether both hold for a night. It cannot turn the iPhone over.

Auto-Lock to "Never" first (Settings > Display & Brightness), and back afterwards. On the charger.

| # | Do | Write down |
|---|---|---|
| 1 | Away mode in a dark room | Can you see the display glow? |
| 2 | Control > "Turn the screen off when covered", Away mode, iPhone face down | Is the display off? Lift it after a minute, and once after 30: does it come back without Face ID? |
| 3 | Face down, start a task from a second device or by voice: "Open Settings and turn on Dark Mode" | Does it run to its end? The display is expected to come on when Settings opens (iOS turns it off for the app in front only): does it go off again afterwards? |
| 4 | Face down, "Hey Jarvis" from 2 m, and once more after an hour | Heard? |
| 5 | Optional: Settings > Accessibility > Zoom > Zoom Filter > Low Light, triple click | How dark is it now? Does a task still hit the right buttons? |

Decision: 2 and 3 pass: a black screen and the display off. 3 fails: a black screen at brightness 0, face up. The iPhone locks all the same: "closed" can only mean a dimmed screen on a stand.
