# The engine that runs a model on the phone: first attack, 2026-12-25

`core/jarvis-llm`, its bridge (`core/jarvis-ffi/src/llm.rs`) and the Swift side (`Shell/Sources/JarvisKit/Model/OnDevice`), as of commit `eb612c38`. One reviewer, who also fixed what was found. Nothing here ran on a phone. Every finding has a test that failed before its fix.

| Id | Severity | Finding | State |
|---|---|---|---|
| ENG-1 | medium | A model file without a vocabulary (of sound, for example) ends Jarvis the moment the owner brings it in | fixed (`91ea76d1`) |
| ENG-2 | low | A grammar with a hidden loop, or with repetitions of something optional inside each other, fills the memory or never returns, although the engine says that nothing in a request can end the process | fixed (`f86c6858`): the loop; nested repetitions of something optional are only said to be possible |
| ENG-3 | low | A model whose task is stopped while it loads stays in memory behind another app | fixed (`590c527c`) |
| ENG-4 | low | What the engine cannot read of a grammar goes to llama.cpp all the same, past every check: five kinds fill the memory or the stack | fixed (`34a2cd04`) |

## ENG-1. A model file without a vocabulary ends Jarvis the moment the owner brings it in

`core/jarvis-llm/src/llama/file.rs:119`, medium

**Scenario.** 1. The owner touches Import on the model screen and picks a GGUF file that is no language model: a voice decoder such as WavTokenizer, which lies beside many text-to-speech models. Such a file is whole and correct. It says `tokenizer.ggml.model = none` and how many codes the model chooses from.
2. Jarvis copies it and asks the engine what memory it needs.

**What happens.** The app is gone, without a word. The same at every further try.

**What should happen.** "Jarvis cannot run this file", as for every other model the engine does not take.

**Trace.** `ModelLibrary.importFile` (`ModelLibrary.swift:1000`) calls `LocalModel::memory_need` (`model.rs:142`), that `ModelFile::open`. llama.cpp loads the file (`llama-vocab.cpp:1979`: the kind is NONE, with `vocab_size` empty tokens). `read_vocabulary` (`file.rs:211`) then asks for the kind of every token, and `token_get_attr` asserts that there is a vocabulary (`llama-vocab.cpp:3249`). Only what `shim.cpp` runs inside `opened` turns a failed assertion into an error; this call is made after it.

**Why the fuzzing did not see it.** It needs two changes at once that agree: the kind, and a `vocab_size` that equals the width of the weights.

**Limits.** No loop at the next start: the file has no record yet, and the copy is deleted then.

**Fix.** The kind of the vocabulary is asked right after loading; none is `Unsupported`.

**Test.** `a_model_without_a_vocabulary_is_refused` (`src/llama/tests.rs`). Before the fix the whole test program ended with SIGABRT. Tried with a real file too (`ggml-org/WavTokenizer`, 130 MB): SIGABRT before, `Unsupported` after.

## ENG-2. A grammar can still fill the memory

`core/jarvis-llm/src/gbnf.rs:16`, low

**Scenario.** A request with one of these grammars:

- `root ::= a`, `a ::= x a "c" | "b"`, `x ::= y y`, `y ::= "q" | ""`
- `root ::= (((("a"?){100}){100}){100}){100}`

**What happens.** The first filled 4 GB within seconds, the second 6 GB, until the limit set for the test process stopped them; three levels of `{40}` had not returned after 25 seconds. A phone has no such limit: iOS ends the app.

**What should happen.** `BadGrammar`. `docs/ARCHITECTURE.md`: "Nothing in a request can end the process", and `gbnf.rs` lists what the parser does not survive.

**Trace.** llama.cpp looks for rules that come back to themselves before any character, but takes a rule for one that can be empty only when one of its alternatives is bare (`llama-grammar.cpp`, `llama_grammar_detect_left_recursion`). `x` consists of two rules that can be empty and is overlooked. `llama_grammar_advance_stack` then puts one more `"c"` on the stack at every turn, for ever. In the second grammar every combination of the four counters is a stack of its own: 100 to the power of 4.

**Limits.** Only the core writes grammars, and its grammars have neither. So nothing on a screen can bring this about.

**Fix.** A rule that comes back to itself before any character is refused, found on the engine's own reading of the grammar (`Forced::loops`), which knows of every rule whether it can be empty. The second kind is not caught: `gbnf.rs` now says that the checks guard against mistakes and not against somebody who means harm.

Found on the way: the engine read an empty set (`[]`, `[^]`) as a character, llama.cpp reads it as nothing, so a reply could fail with "Unexpected empty grammar stack". Such a grammar now forces nothing.

**Test.** `a_rule_that_comes_back_to_itself_is_found_behind_what_can_be_empty` and `nothing_is_forced_where_the_grammar_is_not_understood` (`src/forced.rs`); `a_grammar_that_cannot_be_used_is_an_error_with_a_reason` with the loop, and `what_is_forced_is_all_that_llama_cpp_allows` (`src/llama/tests.rs`): random grammars, every forced byte compared with what llama.cpp allows.

## ENG-3. A model whose task is stopped while it loads stays in memory behind another app

`Shell/Sources/JarvisKit/Model/OnDevice/LocalModelRuntime.swift:251`, low

**Scenario.** 1. The owner starts a task and goes to another app. The model is being loaded.
2. The owner presses Stop in the Live Activity.

**What happens.** The run ends at once, and the model is told that nothing goes on any more. The sound that kept Jarvis awake stops, and iOS suspends Jarvis. The load, which cannot be stopped halfway, ends in the moment before that, and the model stays: 550 to 840 MB by the catalog's numbers, for as long as Jarvis is suspended.

**What should happen.** What the runtime says of itself: the model goes when no run goes on behind another app, because iOS ends the sooner a suspended app that holds much.

**Trace.** `BackgroundRunning.follow` (`BackgroundRunning.swift:273`) calls `rest` once. `rest` returned without a word when nothing was loaded, and while a model loads nothing is. `load` ends in `becameIdle`, which waits five minutes; while Jarvis is suspended they do not pass. `chosen` (another model was chosen) and `letGo` (the model is deleted) had the same gap.

**Limits.** The next start of Jarvis or of a task puts it right. Needs a stop within the seconds of a load.

**Fix.** The runtime knows which model is being opened, and counts it as there: it goes as soon as its load has ended.

**Test.** `goesWhileLoading` (`LocalModelRuntimeTests.swift`), for all three ways. Each waited in vain before the fix.

## ENG-4. What the engine cannot read of a grammar goes to llama.cpp all the same

`core/jarvis-llm/src/gbnf.rs:26`, low

**Scenario.** A request with one of these grammars (`\r` is a carriage return):

- `root ::= # x\r"a"{5,3}`: a comment that ends at the carriage return;
- `root ::= ("a"{5 # }` and in the next line `, 3})`: a comment between the two numbers;
- `root ::= <|"|> "a"{5,3}`: the name of a token with a quote in it, which Gemma 4 has;
- the loop of ENG-2 with one more rule that the engine does not read, `z ::= .`;
- 50,000 parentheses behind the first of these comments.

**What happens.** The first four fill the memory until the limit set for the test process stops them (3 GB, after 6 to 11 seconds). The last one overflows the stack, which ends the process.

**What should happen.** `BadGrammar`, as for the same mistakes without a disguise.

**Trace.** `gbnf::check` looked through the text by itself, for `{5,3}` and for the depth of parentheses. It took a comment to end at a line break only; llama.cpp ends it at a carriage return too (`llama-grammar.cpp:130`). It took what stands between `{` and `}` as it is; llama.cpp skips comments there. A quote began a text for it wherever it stood. And the loops of ENG-2 are looked for in what the engine has read itself, so not at all when it could not read something: then the grammar went on to llama.cpp.

**How it was found.** By the fuzz target `grammar`, seven minutes with the current engine (the first kind); the others by asking where else the two readings differ.

**Limits.** As for ENG-2: only the core writes grammars, and 2,000 random variants of its own are all read to the end.

**Fix.** One reading instead of three. llama.cpp gets a grammar only when the engine's own reader (`forced.rs`), which is compared with llama.cpp on random grammars, has read it to its end; the reader refuses `{5,3}` and deep parentheses itself.

**Test.** `a_grammar_that_cannot_be_used_is_an_error_with_a_reason` (`src/llama/tests.rs`) with all five, and `what_it_does_not_survive_is_refused_with_a_reason` (`src/gbnf.rs`).

## What was attacked and what held

On Linux, with the test models, the three models Jarvis offers and 36 other real files.

| Attack | How | Result |
|---|---|---|
| Damaged, hostile and foreign files | Fuzzing of headers, whole files, grammars and requests with the address and undefined-behaviour sanitizers; the tiny model under the name of all 155 architectures llama.cpp knows; 36 real files an owner could pick by mistake (search models, rerankers, picture parts of other models, Mamba, RWKV, the other byte order, a file of zeros) | ENG-1 and ENG-4. Everything else is refused in words or answers. What stays possible is written at `LocalModel::open`: a file that is incomplete behind a sound header can end Jarvis with its first prompt (one of the 155 names did). |
| Memory errors and undefined behaviour | The engine's tests with both sanitizers (but for the one that measures memory), matrix products by a library as on the iPhone | Held. The only reports are signed shifts in llama.cpp's Intel code, which a phone does not run. |
| Data races, order of locks | The engine's tests with the thread sanitizer, llama.cpp and Rust's standard library included | Held: no report. |
| Memory left behind | Gemma 4 E2B opened, asked and closed six times, a small Gemma 3 twelve times | Held: it does not grow. 123 and 61 MB stay with the allocator, which gives back all but 3 and 12 when asked. |
| More memory than planned | The largest use of its own while a long prompt is read in pieces of 512 | Held: Gemma 4 E2B 505 MB (the catalog plans with 550), Qwen3.5 4B 594 (700), Gemma 4 E4B 714 (840). |
| Stop, unload, front and back, heat, memory warning, another choice, a deletion, all at any moment | Two minutes of the real `LocalModelRuntime` over the bridge over real llama.cpp, two to four tasks at once, everything random | Held: 685 replies, each the one an undisturbed model gives; 387 stops, none for another call; never two models in memory; nothing hangs. ENG-3 was found by reading. |
| Something left from another task, a stop or an error | 40,000 random sequences of 30 calls on the fake model against an engine just opened; conversations of up to 1,700 tokens, stopped and taken up again, on Gemma 4 E2B and Gemma 3 (past their sliding window), LFM2 and Falcon-H1 against a fresh evaluation | Held: the same scores to the last bit. The first is now a test (`whatever_happened_before_the_answer_is_that_of_a_new_engine`), and so is a conversation past the window, which no test had, though two of the three offered models have one. |
| Text the engine writes by itself | 118,000 random grammars, every forced byte against what llama.cpp allows; 2,000 variants of the core's grammar, three replies each | Held but for the empty set in ENG-2. All 5,494 complete replies are taken by the core's parser. |
| A reply that ends in the middle of its JSON, a prompt longer than the window, temperature 0 | Traces and the existing tests; the replies above | Held: the core refuses the half reply and asks again; `TooLong` with both numbers; the same reply every time. |
| More than 30 s of processor time in 60 behind another app | Simulated clock: pieces of 2 to 9 s, costs that jump to four times as much, the rest of the app from 0 to 8 %, changes between front and back at any moment, 4,800 runs | Held: at most 34 s when costs no more than double, 45 s when a piece of 6 s suddenly costs four times as much (iOS ends an app at 48). Only a piece of 9 s that suddenly costs 36 went over, to 53 s. That is the whole app; iOS most likely counts by thread, which is half of it. |
| Downloads: full disk, wrong checksum, a cut, a restart, two at once, a file replaced or deleted | Reading, and the existing tests, one of them random (275 tests around the model on the phone pass) | Held. |
| Prompt text in a log, an error or a file | Reading of every message, llama.cpp's own included | Held. A grammar llama.cpp cannot read is printed to the process's error output: the grammar alone, and only the core writes one. |

**Only a phone can show:** what a piece of 512 tokens costs there, above all with Qwen3.5 4B and on a hot phone; whether iOS counts by thread or by app; how soon the memory of a closed model leaves the app's count, the allocator's reserve included; that a failed assertion turns into an error on its processor too; how the background downloads behave when iOS suspends and ends Jarvis.
