# LiteRT-LM or llama.cpp on the phone's processor?

Measured on 24 and 25 December 2026 on Arm machines with two of the iPhone's instruction sets (dotprod and i8mm). **Nothing here ran on an iPhone.**

## Decision

**llama.cpp stays the engine. LiteRT-LM is not built in.**

The bar was set before the measurement: at least twice as cheap in processor seconds per finished task, at the same or a better pass rate. No model reached it. Gemma 4 E4B, the best of the four, has the same pass rate and is 1.4 times cheaper with LiteRT-LM. The highest factor was 1.7, with Qwen3.5-2B, which finishes only two tasks of five.

Two things cost less than a second engine and come first:

1. **Another model.** With llama.cpp, Gemma 4 E4B finished as many tasks as Qwen3.5-4B, the model Jarvis offers first (92 and 90 of 132; at temperature 0: 34 and 30 of 44). On Arm a finished task cost 80 instead of 113 processor seconds. On the phone the gain may be smaller.
2. **The rearranged copy of the weights** (`repack_weights`) with a Q4_0 file. On Arm it makes writing with E4B 1.4 times cheaper. On the iPhone it also takes the place of Accelerate for reading, so only a test there can tell whether it pays. It needs 3.1 GB of the app's own memory, which the memory entitlement allows.

On the phone LiteRT-LM could still reach the bar: by published speeds it is 1.7 to 2.1 times as fast there with E4B. The check is short and needs no LiteRT-LM: see "What only the phone can show".

## The numbers

Processor seconds count all threads together. The evaluated system prompt is kept from step to step.

### One step

The same 14 recorded steps of Jarvis with 2 threads, always on the same type of processor (Neoverse N2), so all rows compare with each other.

| Model | LiteRT-LM | llama.cpp, cheapest file | llama.cpp, Q4_K_M | LiteRT-LM is cheaper than the cheapest by |
|---|---|---|---|---|
| Gemma 4 E2B | 7.8 | 7.4 (Q4_0) | not measured | 0.9 times (dearer) |
| Gemma 4 E4B | 15.3 | 20.3 (Q4_0) | 32.9 | 1.3 times |
| Qwen3.5-2B | 8.1 with a workaround | 11.8 (Q4_0) | 15.6 | 1.5 times |
| Qwen3.5-4B | 23.7 with a workaround | 24.3 (Q4_0) | 32.4 | 1.0 times |

The workaround: the published library gives wrong replies with Qwen3.5 when the system prompt is kept (see the facts). A second copy of the state, one token longer, avoids that.

### E4B in the forms that matter for the phone

| Engine and file | Reading, per 100 new tokens | Writing, per 10 tokens | One step | App's own memory |
|---|---|---|---|---|
| LiteRT-LM | 4.0 | 1.8 | 15.3 | 1.5 GB |
| llama.cpp, Q4_0, rearranged copy | 4.2 | 3.3 | 20.3 | 3.1 GB |
| llama.cpp, Q4_0, only mapped | 14.9 | 4.6 | 47.1 | 0.4 GB |
| llama.cpp, Q4_K_M, rearranged copy | 9.9 | 3.6 | 32.9 | 3.0 GB |
| llama.cpp, Q4_K_M, only mapped | 15.4 | 4.0 | 45.9 | 0.4 GB |

Today the phone's engine maps the weights and reads through Apple's Accelerate, which no Linux machine has. So its writing should cost what the "only mapped" rows say, 2.2 to 2.5 times as much as LiteRT-LM's; what its reading costs is unknown.

### Whole tasks

The 44 built-in tasks, 4 threads, three runs: one at temperature 0, which Jarvis uses, and two at 0.3 with different seeds.

| Model | Engine, file | Finished, of 132 | At temperature 0, of 44 | Processor seconds per step | In a finished task | All steps, shared among the finished tasks |
|---|---|---|---|---|---|---|
| Gemma 4 E4B | LiteRT-LM | 104 (79 %) | 35 | 15.4 | 57 | 86 |
| Gemma 4 E4B | llama.cpp, Q4_0 | 92 (70 %) | 34 | 23.4 | 80 | 155 |
| Qwen3.5-4B | LiteRT-LM, workaround | 90 (68 %) | 31 | 21.1 | 70 | 129 |
| Qwen3.5-4B | llama.cpp, Q4_K_M | 90 (68 %) | 30 | 30.6 | 113 | 198 |
| Qwen3.5-2B | LiteRT-LM, workaround | 51 (39 %) | 16 | 9.5 | 33 | 152 |
| Qwen3.5-2B | llama.cpp, Q4_K_M | 54 (41 %) | 20 | 14.8 | 52 | 207 |
| Gemma 4 E2B | LiteRT-LM | 28 (21 %) | 10 | 7.8 | 25 | 228 |
| Gemma 4 E2B | llama.cpp, Q4_0 | 47 (36 %) | 13 | 9.4 | 33 | 150 |

- **E4B: the engines finish equally many.** 10 of the 12 tasks between them come from one llama.cpp run with an unlucky seed (24 of 44; the other two 34 each). The 155 in the last column comes from that run too; at temperature 0 it is 129 against 84.
- **Only tasks that both engines finished in the same run**, processor seconds per task, LiteRT-LM and llama.cpp: E4B 54 and 78 (1.4 times), Qwen3.5-4B 75 and 105 (1.4), Qwen3.5-2B 30 and 51 (1.7), E2B 20 and 21 (1.0). For Qwen this compares with Q4_K_M; Q4_0 is cheaper, see the first table.
- E2B is weaker with LiteRT-LM, probably because its file is pressed harder: 2, 4 and 8 bits mixed, against 4 bits in the GGUF file.
- E4B as Q4_K_M finished 34 of 44 at temperature 0, like Q4_0.
- Three runs of the same 44 tasks are not 132 independent ones: five tasks share the Wi-Fi screen and fail together. A difference of a few tasks is noise.

The 49 `everyday` tasks with real-looking screens are being measured with E4B and Qwen3.5-4B. Their rows follow here.

### The phone, from published speeds

A usual step (225 new tokens, 33 written) by speeds that others published for the iPhone 17 Pro and Pro Max, processor only, in seconds. Sources: `docs/research/iphone/cpu-speed.md`.

| Model | LiteRT-LM | llama.cpp with Accelerate | Factor |
|---|---|---|---|
| Gemma 4 E2B | 1.7 | 2.8 | 1.6 |
| Gemma 4 E4B | 4.8 | 8.8 | 1.8 |
| Qwen3.5-4B | 8.5 | 9.1 | 1.1 |

This is rough: different phones and people, and other files for llama.cpp (E4B with 2 bits, Qwen with 8). For E4B the factor lies between 1.7 and 2.1, depending on whether LiteRT-LM's start of a step is counted (0.4 seconds assumed) and whose number of tokens is taken.

## What would change the decision

1. **The check on the phone** below.
2. **The draft model.** Gemma 4 brings a small model that guesses tokens ahead. In two steps it cut LiteRT-LM's writing with E4B from 1.8 to 1.2 per 10 tokens. Version 0.21.0 then stops with `Cannot auto-resize tensor kv_cache_k_10`: it cannot use the draft model and a kept system prompt together. If that is repaired, measure again. In llama.cpp the draft model works, but saves only 14 % of the writing with E4B.
3. **Qwen3.5 repaired**: [issue 3165](https://github.com/google-ai-edge/LiteRT-LM/issues/3165).

Longer screens alone do not change it: with E4B both engines pay the same for reading.

What is ready if the answer becomes yes: the rule for the reply made from the core's own grammar (`tools/engine-bench/gbnf_regex.py`), the order of calls that keeps the system prompt and allows pauses (`class LiteRT` in `serve.py`), and the traps in the table of facts. What it would cost: about 15 MB more to download, a second format of model files, and the system prompt read again after every start of the app (25 processor seconds with E4B on Arm).

## What only the phone can show

LiteRT-LM's speed with E4B on the iPhone 17 Pro's processor is published by Google: 159 tokens read and 9.7 written per second with 4 threads ([card](https://huggingface.co/litert-community/gemma-4-E4B-it-litert-lm)). Only our own engine is missing.

1. Load [gemma-4-E4B_q4_0-it.gguf](https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf) (5.2 GB) in Safari; it lands in Files.
2. In Jarvis, on the model screen: Your own file > Import a file. Choose it as the model.
3. Control > Phone test > Start. In the report, question Q7, note `prompt_4` (tokens read per second with 4 threads) and `reply_4` (tokens written), measured behind another app.
4. Time of a usual step: 225 / `prompt_4` + 33 / `reply_4` seconds. LiteRT-LM needs about 5.

**Under 8 seconds: settled, llama.cpp stays. Over 8: whoever builds the engine switches `repack_weights` on, and it is measured again. Still over 10: LiteRT-LM is worth a test build.**

Only a test build can show whether LiteRT-LM loads E4B inside Jarvis (its 2.26 GB piece needs the memory entitlement, `docs/research/iphone/memory.md`) and whether its replies repeat. With several threads on chips with SME2 they did not for E2B; E4B was not affected (`docs/research/iphone/cpu-speed.md`).

## Facts about LiteRT-LM 0.21.0

Released on 17 December 2026; nothing newer on 24 December. "Read" means its source, headers or files. "Run" means tried with the published Linux library, which has the same C functions as the one for iOS.

| Question | Answer |
|---|---|
| Can an iOS app link it? | Yes (read). A ready dynamic library for the iPhone and for the simulator on Apple-silicon Macs. None for the simulator on Intel Macs, which some of our workflows use. From iOS 15 on, Apache 2.0. |
| Size | 51.2 MB for the iPhone, about 15 MB compressed (read). |
| Without Metal? | Not published. It links Metal even when it is told to use the processor (read). |
| Instructions | Kernels for i8mm and SME2 are in the iPhone library (disassembled). |
| Constrained replies | A JSON Schema or a regular expression, only on a "conversation", not on the lower "session" (run). The regular expression is made from the core's own GBNF, so there is one source; 18,000 random texts were judged the same by both. Limit: the arguments of a tool may be nested 3 deep, the GBNF sets none. |
| Cost of that | 0.7 to 0.9 processor seconds at every step, because its tables are built again for every clone. llama.cpp needs at most 0.06 to start a step (run). |
| Keeping the system prompt | Gemma 4: works. It goes in as a "pending" message, and every step runs on a clone. All 14 replies of E4B were the same as without it (run). |
| | Qwen3.5: broken. A clone goes on in the recurrent state that the step before left behind; from the second step on the replies were wrong, one described an earlier screen (run). [Issue 3165](https://github.com/google-ai-edge/LiteRT-LM/issues/3165) is open since 6 August 2026; a maintainer has reproduced it. |
| Saving that state to a file | Not possible (read). Their main branch has code for a file format that nothing uses yet. |
| Prompt in pieces with pauses | Works through pending messages: 14 of 14 replies the same in pieces of at most 128 tokens, at the same cost (run, E2B). Only in the C interface; the Swift wrapper lacks it. |
| Cancel | Between reply tokens after 15 ms. Inside a prompt only when all of it is read, up to 4.2 seconds here, so the prompt has to go in as pieces (run). |
| Threads | The number can be set. No processor time in the second after a step (run). |
| Memory | On the first start it writes its own copy of the weights to the disk (0.8 GB for E2B, 1.9 GB for Qwen3.5-2B) and maps that. A copy written by version 0.20.0 and a cut-off one were noticed and written again, without a crash (run, on Linux only). |
| Templates | We pass finished text. The number of tokens equals llama.cpp's (run). |

## How it was measured

- Machines: GitHub's free Arm machines (`ubuntu-24.04-arm`, 4 cores, Neoverse N2; two of the task jobs got a V3, with both engines on the same machine). They have dotprod and i8mm like the iPhone. They have no matrix unit (SME2, or Apple's Accelerate), so the two things that make prompts quick on the iPhone are both missing.
- LiteRT-LM 0.21.0, the published Linux library, processor only, XNNPACK as on iOS. llama.cpp at commit `b3c4781`, built with `armv8.6-a+dotprod+i8mm+fp16`; the build fails when the instructions are missing from the library.
- The prompts are the core's own. For the tasks `jarvis-sim` talks to one small server (`tools/engine-bench/serve.py`) that runs either engine. Both get the same text, the same number of tokens and the same rule for the reply, and both keep the evaluated system prompt.
- Tasks: the 44 built-in ones, three runs each: once always the likeliest token, twice at temperature 0.3 with different seeds. 4 threads, 4,096 tokens.
- Cost of a step: 14 recorded steps, 8 from the built-in tasks and 6 from the `everyday` tasks with real-looking screens, with 2 and 4 threads.
- Processor seconds are the process's own clock over all threads, user and system. Loading the model and evaluating the system prompt are not in them.

Not measured:

- Anything on an iPhone: speed, memory limit, heat, SME2.
- The same weights in both engines. There is no such file: each engine has its own format. LiteRT's Gemma 4 E2B mixes 2, 4 and 8 bits ([card](https://huggingface.co/litert-community/gemma-4-E2B-it-litert-lm)), the GGUF file has 4 bits throughout.

## Run it again

Write what is wanted into `tools/engine-bench/plan.json` and push. The workflow `engine-bench` starts only when its own files change; the tables are in the summary of its last job. On one machine: `tools/engine-bench/run-speed.sh` and `run-tasks.sh`, explained in their first lines.
