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

A second reader ran or traced every finding of the twelve areas and added what was missed: `<area>-second-reader.md`. `python3 docs/reviews/status.py --open` lists what is left, the serious ones first.
