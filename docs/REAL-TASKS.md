# Real tasks with a real model in real iOS apps

Status: the tests and the machine measurement are in place; the first results are not in yet.

## What runs

A task is a sentence a person would say. A local language model does it on the iPhone Simulator, in Apple's own apps, through the same code as on a phone: the Rust core decides and guards, `SessionDriver` carries out, `XCUITestPhoneRunner` reads the screen and touches it, `OpenAICompatibleModel` asks the model. Only the model's process differs from the phone: llama-server on the same Mac, reachable on 127.0.0.1 only.

| Part | What |
|---|---|
| Tests | `Shell/App/JarvisUITests/RealModelAgentTests.swift`; what iOS holds is read in `RealModelPhone.swift` |
| Script | `Shell/scripts/real-model-qa.sh` (the same command in CI and on a Mac) |
| Workflow | `.github/workflows/real-model.yml`: by hand, and on a push that changes these files |
| Model | Qwen3.5-4B, Q4_K_M, 2.74 GB, `unsloth/Qwen3.5-4B-GGUF` at `e87f1764`, SHA-256 `00fe7986…11a4` (checked on every run) |
| Settings of the model | temperature 0, no thinking, reply held to the action schema, 8,192 tokens of context |

How a task is judged:

- **By the end state, never by what the model says.** Contacts, calendar, reminders and system settings are read with Apple's frameworks from the test process, web forms from what the test's own page server received. A question is judged by comparing the answer with what iOS holds.
- **The owner says yes only to what the task plainly contains** (`OwnersYes`): the apps the task needs, and changes that show the task's own words. Everything else is declined. Every question is recorded.
- **No outside site.** The pages are served by the test on 127.0.0.1.

## Machines

What each free kind of GitHub Mac does with the simulator and the model at once: not measured yet.

On Linux, llama-server 1.2.0 needs 3.3 GB for this model with 8,192 tokens of context. By default it also keeps up to 8 GB of old prompts; the process grew to 7.4 GB in five requests. The script turns that off. The fixed instructions of the prompt (624 tokens) are evaluated once and reused at every step; a real screen adds about 200 to 400 tokens.
