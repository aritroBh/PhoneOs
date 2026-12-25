# Code review of 2026-12-24

Twelve areas outside the safety gate, each read completely by one reviewer. Each file lists the findings with scenario, trace, proposed fix and test. Whoever fixes one changes its state in the table to `fixed in <commit>`, or `wrong: <reason>`.

| Area | Findings |
|---|---|
| [The run itself: budgets, retries, typing, ends of a task](session.md) | 15 |
| [Learned routines](memory-replay.md) | 17 |
| [Skills and workflows](skills-workflows.md) | 16 |
| [Remote control](remote.md) | 14 |
| [Live view](viewer.md) | 7 |
| [Voice](voice.md) | 14 |
| [Reading the screen](observe.md) | 13 |
| [Model replies, grammar, prompt](model-io.md) | 10 |
| [Runner: coordinates, typing, connection](runner.md) | 9 |
| [Driver and app state](driver-app.md) | 9 |
| [Screens](views.md) | 19 |
| [Bridge between Rust and Swift, scripts](ffi-scripts.md) | 5 |
| [The runner that starts by itself, the install script](install.md) (an attack, after the twelve areas) | 21 |
| [What a real iPhone would break](real-iphone.md) (from the research on real iPhones) | 22 |
| [What the owner asked for and nobody was building](product-gaps.md) | 23 |
| [The first UI tests on iOS 27](ios27-tests.md) (a run on the simulator) | 8 |
| [Working behind another app, Live Activity](behind-another-app.md) (second wave) | 9 |
| [The model on the phone: download, storage, screen](phone-model.md) (second wave) | 7 |
| [Tools without the screen: calendar, alarms, contacts, Shortcuts](native-tools.md) (second wave) | 21 |
| [Ways into Jarvis: Siri, Shortcuts, voice, paired devices](entrances.md) (second wave) | 12 |
| [Ended, full, damaged: what survives a restart](restart.md) (second wave) | 12 |
| [The first hour with a new phone](first-hour.md) (second wave) | 12 |
| [Time limits and slow answers](time-limits.md) (second wave) | 12 |
| [What is kept, masked and sent](privacy.md) (second wave) | 8 |
| [The surfaces together: six kinds of attacker](together.md) (25 December, after everything had landed) | 18 |
| [Real tasks on iOS 27.2: what stopped them](real-tasks.md) (25 December, a real model in Apple's own apps) | 10 |
| [How the app looks](pictures.md) (pictures of every screen) | 32 |
| [The flow checker on what is new](flow-checker.md) (a second implementation of the flow rule against the real session, random tasks) | 3 |

A second reader ran or traced every finding of the twelve areas and added what was missed: `<area>-second-reader.md`. The eight areas of the second wave (what landed on 24 December, looked at across crates and screens) and the attack on the surfaces together have both readers in one file. `python3 docs/reviews/status.py --open` lists what is left, the serious ones first.
