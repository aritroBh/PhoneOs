# The engine that runs a model on the phone: first attack, 2026-12-25

`core/jarvis-llm`, its bridge (`core/jarvis-ffi/src/llm.rs`) and the Swift side (`Shell/Sources/JarvisKit/Model/OnDevice`), as of commit `eb612c38`. One reviewer, who also fixed what was found. Nothing here ran on a phone. Every finding has a test that failed before its fix.

| Id | Severity | Finding | State |
|---|---|---|---|
| ENG-1 | medium | A model file without a vocabulary (of sound, for example) ends Jarvis the moment the owner brings it in | fixed (`91ea76d1`) |
| ENG-2 | low | A grammar with a hidden loop, or with repetitions of something optional inside each other, fills the memory or never returns, although the engine says that nothing in a request can end the process | fixed (`f86c6858`): the loop; nested repetitions of something optional are only said to be possible |
| ENG-3 | low | A model whose task is stopped while it loads stays in memory behind another app | fixed (`590c527c`) |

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
