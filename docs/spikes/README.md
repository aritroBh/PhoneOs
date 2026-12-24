# What only your iPhone can answer

Most of it one test in Jarvis measures by itself: Control > Phone test, described in [`docs/PHONE-TEST.md`](../PHONE-TEST.md). It takes about 20 minutes, five of them yours, and ends with one report to share. The files here keep what it cannot do. Nothing in them has been tried on a phone yet, so a guide that is wrong is a result too.

| Order | Do | What it answers | Your time |
|---|---|---|---|
| 1 | [S6 build](S6-build.md) | Do Jarvis and its runner get onto the phone? | About 1 h, most of it waiting |
| 2 | [The phone test](../PHONE-TEST.md) | Speed, memory, processor limit, the runner's start, reading, tapping, typing, locking, heat | 5 min, then 12 min without you |
| 3 | [S1 runner](S1-runner.md) | A real task; the start from the Mac; after a restart of the iPhone | 30 min |
| 4 | [S5 system screens](S5-system-ui.md) | Signing in, Face ID, permission questions, the share sheet | 20 min |
| 5 | [S8 locked](S8-locked.md) | Shortcuts and calls on a locked phone | 15 min |
| 6 | [S7 away mode](S7-away-mode.md) | The iPhone face down with its display off | 20 min |
| 7 | [S4 wake word](S4-wake-word.md) | "Hey Jarvis" from across the room, and over a day | 15 min, then a day beside it |

[S2](S2-inference.md) and [S3](S3-memory.md) have nothing left to do by hand but running the test again with another model.

## What to send back

- The report of the phone test (Share in Jarvis, or `Shell/scripts/phone-test-report.sh` on the Mac).
- For the rest: the filled tables, and for anything that failed the exact text and what you pressed just before it. Into `docs/spikes/results/<spike>.md` or into the chat. No Apple ID passwords, pairing files or keys.

## Rules

- Do not update iOS between two of these: results hold for one version. The report names it.
- Another tool you install for one of them (iloader, pymobiledevice3, LoopCtrl): write down its version and the date.
- A failure is a result. Write it down and go on.
