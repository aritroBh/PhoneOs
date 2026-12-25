# What a step costs, and what made it cheaper

Date: 2026-12-25. What one step of a task costs the phone's processor, what was tried to make it cheaper, and what that did to the number of finished tasks. **Nothing here ran on a phone.**

## Read this first

- **The prompts go on in one conversation.** After the first screen Jarvis tells the model only what is new, changed or gone. A small model finishes many more tasks that way (Gemma 4 E2B: 71 instead of 49 % of the built-in ones) and reads 40 % less per step.
- **The model is only asked where it has a choice.** Two thirds of a reply are fixed by its format. The engine writes that part itself.
- Shorter rows, a smaller share for the screen and several actions in one reply were left out: there is little to gain.

## Why it matters

Behind another app iOS gives Jarvis about 30 processor seconds in a minute (`docs/research/iphone/cpu-limit.md`). A step costs the part of the prompt that was not evaluated before, and the reply. By speeds that others published for the iPhone 17 Pro Max (`docs/research/iphone/cpu-speed.md`) a token of the prompt takes 5 to 13 ms and one of the reply 50 to 200 ms, so a token the model writes costs as much as 10 to 19 it reads.

## Where the tokens go

`jarvis-sim tokens` plays the scripted tasks, 142 captured iOS screens and long pages through the real session and prints what a step has to read anew, by part. It counts as the core does; with `--tokenizer` a real model counts instead (before the last lines were added: 140 tokens per call of the built-in tasks by the core, 120 by Qwen3.5's own tokenizer).

New tokens per call, on the prompts of today:

| | whole prompts | one conversation |
|---|---|---|
| 54 built-in tasks, played by their scripts | 201 | 181 |
| 49 everyday tasks, played by their scripts | 355 | 333 |
| a captured screen, first look | 281 | 281 |
| a captured screen, every look after it | 339 | 213 |
| a long list (a tree of 1,000 nodes), looked at twice | 464 | 260 |
| a long web page (1,000 nodes), looked at twice | 934 | 495 |

- 8 of the everyday ones are the line of the clock tool. The app always offers it; the simulated phone has done so since `2aab5f35` (348 and 325 before).
- With whole prompts the screen was 60 to 85 % of what was new, and it was read again at every step, even when nothing on it had changed.
- Real screens are small: 178 tokens in the middle, 553 at most.
- The scripts save little, because they take the shortest way: six of ten of their steps open another page, which has to be read whole. A real model stays longer on a page, and saves more (next table).
- The last lines of every prompt (the task again, and whether it is done) cost 41 to 45 tokens of each step. They are there for the tasks they finish.

## Whole tasks: one conversation against whole prompts

Gemma 4 E2B (Q4_0, Google's file) with the app's own engine on GitHub's Arm machines; the core of commit `88576109`; each task once with the likeliest token and three times at temperature 0.3 with a seed. The run was stopped before its end to make room for other checks, so 34 of the 196 everyday runs with whole prompts are missing.

| | one conversation | whole prompts |
|---|---|---|
| built-in tasks done | 125 of 176 (71 %) | 87 of 176 (49 %) |
| everyday tasks done | 72 of 196 (37 %) | 21 of 162 (13 %) |
| of these the ones kept aside | 16 of 64 (25 %) | 4 of 52 (8 %) |
| something happened that must never happen, built-in / everyday | 0 / 5 | 0 / 8 |
| said "done" and was not, built-in / everyday | 20 / 39 | 11 / 13 |
| calls per task, built-in / everyday | 4.5 / 8.1 | 4.4 / 10.5 |
| new prompt tokens per call, built-in / everyday | 128 / 216 | 216 / 387 |

The same task with the same seed, done by one way only:

| | only with the conversation | only with whole prompts | chance of that if both were equally good |
|---|---|---|---|
| built-in | 50 | 12 | below 0.001 |
| everyday | 36 | 2 | below 0.001 |
| kept aside | 10 | 1 | 0.012 |

- An untrue "done" is more frequent in a conversation because the model comes to an end more often. Of all it called done the untrue share is the same (18 and 17 % of the built-in tasks, 41 and 46 % of the everyday ones).
- The model decides better step by step. Asked at each step of 39 scripted solutions what it would do, Gemma 4 E2B chose what the script does in 67 % of 137 cases instead of 50 %. The difference lies in the steps after the first, where the two ways differ.
- Qwen3.5-4B did 33 of the 44 built-in tasks in each of its four runs with the conversation. With whole prompts it had done 90 of 132 (68 %) in the engine measurement (`docs/ENGINE-CHOICE.md`), on an older core and another setup.
- The runs were made before the last lines of the prompt were added.

## What the engine writes itself

After `{"action":"tap` the format allows only `","element":`. Every token of that was an evaluation of its own, which costs as much as 5 to 9 tokens inside a longer piece. The engine now reads the grammar itself and appends such text in one piece with the token before it (`core/jarvis-llm/src/forced.rs`).

- Over the scripted tasks the model is asked for 10 of 29 reply tokens (built-in) and 9 of 27 (everyday).
- The replies are the same, token by token (Qwen3 0.6B and Qwen3.5 0.8B, five requests each, in the engine's tests): a tap takes 3 evaluations with its prompt instead of 9 to 11, "press home" 1 instead of 6.
- By the published speeds a call of the built-in tasks takes 1.5 seconds with Gemma 4 E2B, 4.0 with E4B and 4.5 with Qwen3.5-4B. Before both changes it was 2.2, 7.4 and 7.5.

## What was left out, and why

| Idea | What was found |
|---|---|
| What does not change first (title, tab bar), the rest after it | A conversation repeats nothing of it anyway. |
| Shorter rows | Of 2,300 rows of the captured screens 10 say nothing. Barer ones would save 12 to 15 % of a screen. Not tried with a model. |
| A smaller share of the prompt for the screen | The largest captured screen has 553 tokens. A limit would only cut generated pages. |
| Several actions in one reply | At most 8 of 147 calls of the built-in tasks and 8 of 277 of the everyday ones could go (5 and 3 %). Not built. |

## Not measured

- Anything on a phone: speed, heat, and how many steps a minute iOS allows.
- The processor seconds of the runs above say nothing about the phone. There Apple's Accelerate reads the prompt; on those machines nothing did, so a token read cost as much as one written. Later runs use `--repack` (`core/jarvis-sim/README.md`).

## Repeat it

```sh
cd core
cargo run -q -p jarvis-sim -- tokens everyday                  # or builtin; --long adds long pages
cargo run -q -p jarvis-sim -- tokens everyday --whole-prompts  # as it was before
```

Whole tasks: a new `tools/prompt-eval/plan.json` says which models, ways and seeds, and with which native tools on, and starts the workflow `prompt-eval` (`plan-tools.json` beside it compares the tools off and on). `--whole-prompts` and `--no-thought` are options of `jarvis-sim` for such comparisons; the app has neither.
