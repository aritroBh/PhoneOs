# Reviews of 2026-12-25

Findings in the form of [the day before](../2026-12-24/README.md): a table with one row for each, then scenario, trace, proposed fix and test. Whoever fixes one changes its state to `fixed in <commit>`, or `wrong: <reason>`. `python3 docs/reviews/status.py` counts them, both days together.

| Area | File |
|---|---|
| Safety gate, pass 42 A: the words of the owner's question | `pass42-question.md` |
| Safety gate, pass 42 B: how controls are recognised and hit | `pass42-controls.md` |
| Safety gate, pass 42 C: what happens without a question, twice, or on a yes for something else | `pass42-unasked.md` |
| Characters nobody sees, in labels and hosts (from the fuzzing) | `hidden-characters.md` |
| What stops a small model in everyday tasks | [small-model.md](small-model.md) |
| The engine that runs a model on the phone: Rust, llama.cpp, the bridge, downloads | [engine.md](engine.md) |
| Last review: the task loop and reading the screen | [last-loop.md](last-loop.md) |
| The Swift shell, read as a whole before the release | [last-shell.md](last-shell.md) |
