# S8: Locked phone

Question: what happens to the runner and to Jarvis when the side button is pressed, and what still works?

**The phone test answers** (`docs/PHONE-TEST.md`, Q11, Q17, Q26): what the runner reports while the iPhone is locked, how soon, whether it goes on by itself after unlocking, and whether its taps keep the iPhone awake; with a tick, a night.

| # | Do | Write down |
|---|---|---|
| 1 | Press the side button in the middle of a task, wait a minute, unlock | Does Jarvis say that it waits for you, and does the task go on? |
| 2 | On the locked iPhone: "Hey Siri, ask Jarvis to ..." and a tap on one of Jarvis's notifications | Which of them asks you to unlock? |
| 3 | Stop on the Live Activity: with another app in front, then on the locked iPhone | Does the task stop at once? |
| 4 | "Hey Jarvis" to the locked iPhone on a table | Heard? Is the orange dot there? |
| 5 | A call in the middle of a task: answered once, declined once | Does the task go on afterwards by itself? |
| 6 | Restart the iPhone and unlock it | What has to be done again (disk image, runner, passcode), and how long does it take? |

Not tried, on purpose: entering the passcode through the runner or a keyboard. Jarvis never does that and never keeps your passcode (PLAN.md 3.3).

Decision: 1 goes on by itself: pause and resume as planned (PLAN.md 3.3). The runner is gone after a lock: Jarvis says that it has to be started again, and long tasks need an iPhone that stays unlocked.
