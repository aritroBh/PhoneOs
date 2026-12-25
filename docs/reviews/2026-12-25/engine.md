# The engine that runs a model on the phone: first attack, 2026-12-25

`core/jarvis-llm`, its bridge (`core/jarvis-ffi/src/llm.rs`) and the Swift side (`Shell/Sources/JarvisKit/Model/OnDevice`), as of commit `eb612c38`. One reviewer, who also fixed what was found. Nothing here ran on a phone. Every finding has a test that failed before its fix.

| Id | Severity | Finding | State |
|---|---|---|---|
| ENG-1 | medium | A model file without a vocabulary (of sound, for example) ends Jarvis the moment the owner brings it in | fixed (`91ea76d1`) |
| ENG-2 | low | A grammar with a hidden loop, or with repetitions of something optional inside each other, fills the memory or never returns, although the engine says that nothing in a request can end the process | reported |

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
