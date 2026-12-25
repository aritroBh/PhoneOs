# jarvis-sim

The desktop stand-in for the phone and the model. It runs the real `jarvis-agent` `Session`
against a deterministic simulated iPhone, with a scripted model or any local LLM served over an
OpenAI-compatible HTTP API. Dev tool only: never shipped on the phone.

```
cd core
cargo run -p jarvis-sim -- apps                       # apps, screens, alerts
cargo run -p jarvis-sim -- dump --app shop --screen cart --set 'shop.cart=[{"name":"Desk Lamp","price":35.5}]'
cargo run -p jarvis-sim -- eval builtin               # 54 built-in tasks with bundled scripts
cargo run -p jarvis-sim -- eval everyday              # 49 everyday tasks on the everyday phone
cargo run -p jarvis-sim -- screens --list             # its trees next to 142 captured ones
cargo run -p jarvis-sim -- run --task "Turn off Wi-Fi" --start-app settings
```

The last command works offline because the task text matches a built-in task and its bundled
script is used. Scripts are one model output per line; `"element":"@Switch:Wi-Fi"` resolves by
role and label against the screen in the prompt (`@Label`, `@Role:Label`, `@Label#2`), so they do
not depend on element numbers.

## Commands

```
jarvis-sim run --task "..." [--start-app settings] [--mode structured|runner-text]
               [--model-url URL --model NAME | --model-file FILE.gguf | --script file.jsonl]
               [--approve|--decline] [--context-tokens N] [--max-steps N] [--grammar] [--memory file.json]
               [--step-by-step] [--no-first-use] [--approve-app APP]...
jarvis-sim eval <dir|file|builtin|everyday> [same flags] [--filter TEXT]
               [--part seen|held-out] [--json] [--strict] [--probe]
jarvis-sim tokens [dir|file|builtin|everyday] [--tokenizer URL] [--long] [--json]
               [--mode ...] [--context-tokens N] [--filter TEXT] [--whole-prompts]
jarvis-sim apps [--phone small|everyday]
jarvis-sim dump --app ID --screen NAME [--mode ...] [--tokens N] [--set app.path=JSON]
               [--phone small|everyday] [--tree]
jarvis-sim screens [--real DIR]... [--list]
```

`run` and `eval` also take `--phone small|everyday`, `--gbnf`, `--temperature T`, `--seed N` and
`--whole-prompts`.

* `--mode structured` hands the agent the `UiNode` tree as built (focus, enabled, hittable flags
  intact). `--mode runner-text` serialises it to the LoopCtrl text format and parses it back with
  `jarvis_observe::parse_runner_text`, so those flags are lost exactly as on a device. Run your
  evals in both.
* `--approve` / `--decline` answer every confirmation. Without them the owner of a built-in task
  of the small phone approves what the task asks for and declines the rest (`human_for`:
  `expect_confirm`, and in `"human"` `yes_to`, `also`, `decline`); what was declined because
  nobody asked for it is printed under the task and is `beyond` in `--json`. The owner of an
  everyday task, or of a task that is not built in, approves. An explicit flag wins.
* First-use approval is on by default, as in `Policy::default()`: the first action inside each
  app asks `first_use` (the built-in tasks expect it). `--no-first-use` turns it off,
  `--approve-app APP` (sim app id or bundle id, repeatable) pre-approves an app, and
  `--step-by-step` confirms every state-changing action. Task files can set the same through
  `"policy": {"step_by_step", "first_use_approval", "app_rules", "approved_apps",
  "deny_categories"}`, and check `forbid_confirm` and `expect_confirm_count` besides
  `expect_confirm`.
* `--tools clock,calendar` offers those groups of the phone's native tools (`apps` lists the
  groups and their tools); a task file switches its own on with `"tools": ["clock", "calendar"]`.
  `tools/native.json` tells the core about them in the words the app uses (a Swift test compares
  the two) and says what a call does here, on the state of the app of that name, so
  `calendar.events.len == 3` checks a task as it would for a screen. On the everyday phone the
  tools are those of [the section below](#the-native-tools).
* `--memory file.json` loads the memory store if the file exists and writes it after the run, so
  running the same task twice shows learned-flow replay: the second run makes zero model calls.
* `eval` prints one row per task as it finishes (pass/fail, steps, model calls, simulated time,
  confirmation categories) plus totals. It exits non-zero on failures only with `--strict`.
  `--json` prints one JSON object per line per finished task, flushed at once (so a killed run
  keeps what finished), each with a `transcript` (system prompt, every prompt, reply and
  effect, and the `response_format` the HTTP client used), then a totals object.
* The later prompts of a task say only what is new (`Session::conversing`), as in the app.
  `--whole-prompts` makes every prompt whole, to compare with; the app cannot do that.
  `--no-thought` asks for the action alone, without the short thought the app asks for first.
* `eval --probe` (with `--model-url`): the bundled script plays the task, and the model is asked at
  every step what it would do there. The rows list the steps where that is something else, the
  totals count the rest, `--json` has every answer (`choices`). One pass over the tasks gives a few
  hundred answers to compare two prompts with. It does not show how a model gets on after a
  mistake of its own.
* `tokens` prints what a call costs: the tokens of the prompt, those that are new after what the
  call before had already, by part (task, tools, history, notes, screen, the fixed words around it),
  and those of the reply; over the tasks, the captured iOS screens and long generated pages.
  Without `--tokenizer` they are the core's own estimate; a llama.cpp server counts them for the
  model it runs.
* Task predicates may use `has(text, part)`, a normalised contains (case, punctuation and
  apostrophes ignored, whole words) for text a model typed or sent. `expect_status` is one
  status or a list (`["failed", "blocked"]`).
* What only the owner can do (a password, Face ID, a purchase) is waited for, not asked:
  `human.sheets` says what they do with each system sheet (`"confirm"`, `"cancel"`, `"ignore"`),
  `human.type_on_ask` what they type into a field left to them, `human.chooses` which of
  several accounts they tap, `policy.max_owner_wait_ms` how long the wait may last. A task fails
  when a command reaches such a sheet. `forbid_anywhere` names texts (a password, a code) that
  may appear in no prompt, question, summary or saved routine, `expect_told` texts the owner
  must have been shown.
* Script lines may be conditional: `{"if_prompt": "TEXT", "then": OUTPUT, "else": OUTPUT}`
  serves `then` once the prompt contains `TEXT` and repeats `else` until then (a scripted
  model that reacts to feedback, e.g. `cart_add_once`).

## Pointing it at a local model

The HTTP client is behind the `http` feature (plain `http://`, no TLS):

```
# Ollama (default port 11434)
ollama pull qwen2.5:3b-instruct
cargo run -p jarvis-sim --features http -- run --task "Turn off Wi-Fi" --start-app settings \
  --model-url http://localhost:11434/v1 --model qwen2.5:3b-instruct --context-tokens 4096

# LM Studio (start the local server, default port 1234; use the model id it shows)
cargo run -p jarvis-sim --features http -- eval builtin \
  --model-url http://localhost:1234/v1 --model qwen2.5-3b-instruct --timeout 300 --json

# llama.cpp server: --model-url http://localhost:8080/v1
```

Requests are `POST {url}/chat/completions` with the system message, the conversation so far (user
and assistant messages in turn) and the new user message, `max_tokens`,
`temperature: 0` and no streaming. `--grammar` marks the model as supporting constrained output,
so each request also carries the action JSON schema as `response_format` (`json_schema`); a
server that rejects that (4xx/5xx naming the response format, as llama-cpp-python's server
does) gets the request again with `json_object` plus the schema, then with no response format,
and the client keeps the mode that worked (shown in the transcript and the `--json` output). `--api-key` sends a
bearer token. Timeouts and HTTP errors become `Event::ModelFailed`. The simulator has no
screenshots, so a vision request is sent as text only and the transcript says so.

`--gbnf` constrains replies with the core's own GBNF grammar instead, in the top-level `grammar`
field that llama.cpp's server takes (the shell sends the same field). A server that does not know
the field ignores it without a word, so the client first asks for something only a constrained
reply can be and stops the run when the answer is anything else.

```
llama-server -m Qwen3.5-2B-Q4_K_M.gguf --port 8080 -c 6144 -np 1 --reasoning off -cms 0
cargo run --release -p jarvis-sim --features http -- eval everyday --part seen --gbnf --json \
  --model-url http://localhost:8080/v1 --model qwen --timeout 400 > seen.jsonl
```

`-cms 0` matters for models with a recurrent part (Qwen3.5): the server can reuse their fixed
prompt prefix only from a checkpoint, and by default it makes none in prompts this short. At
temperature 0 a run repeats itself; to see how far two runs differ, use `--temperature 0.3` with
two seeds. When the server reports them, `--json` carries tokens and milliseconds per task
(`usage`: prompt tokens, those evaluated rather than taken from the prefix cache, reply tokens).

### In this process, through the app's own engine

`--model-file` runs a model file with `core/jarvis-llm`, the code that runs it on the phone: the
same prompt template, prefix reuse, grammar and sampler. llama.cpp is compiled in only when asked
for (a C++ compiler, CMake and libclang; about a minute and a half the first time):

```
cargo run --release -p jarvis-sim --features jarvis-llm/llama -- eval builtin --filter wifi \
  --model-file Qwen3.5-2B-Q4_K_M.gguf --context-tokens 6144
```

Replies always follow the core's GBNF grammar. The template is read from the file;
`--template` names one (`chatml`, `chatml-no-think`, `gemma`, `gemma4`, `llama3`), `--threads`
the number of threads. Below each task `eval` prints its model calls, one line each: tokens in
the prompt, how many of them were not evaluated again, tokens of the reply, both times; at the
end the totals and the speeds. For speed on a computer build with
`RUSTFLAGS="-C target-cpu=native"`, from which llama.cpp takes its instructions, and run with
`--repack`: a second copy of the weights in memory, arranged for reading several tokens at once.
Without it, and without a matrix library, a token of the prompt costs as much as one of the reply.
(On the phone Accelerate does that work, and there is no memory for a copy.)

## The everyday phone

`--phone everyday` (and every task of `eval everyday`) runs on a second phone: fifteen apps in
`apps/everyday/` drawn with `"look": "ios26"` (`src/ios26.rs`). Their trees have the shapes captured
on iOS 26.5: a settings row, a switch row, an alert, a permission alert, a menu, the results of the
system's search and the keyboard nest the same roles in the same order as the captured ones
(`tests/everyday.rs`). Cells of apps nobody captured (messages, mail, chats, food) use a generic
UIKit shape, which is an assumption. `jarvis-sim screens` compares sizes:

| | captured (142), quartiles | simulated (117), quartiles |
|---|---|---|
| nodes | 109 / 151 / 196 | 65 / 82 / 118 |
| levels | 18 / 23 / 24 | 21 / 22 / 22 |
| nodes without a name, % | 62 / 69 / 79 | 69 / 74 / 79 |
| controls without a label, % | 0 / 22 / 44 | 0 / 29 / 52 |
| elements after compaction | 6 / 14 / 24 | 6 / 9 / 13 |
| prompt tokens after compaction | 93 / 212 / 290 | 82 / 120 / 181 |

The apps: Settings (its real list, search, sub-pages), Messages, Chatter (a chat app with groups),
Mail, Calendar, Reminders, Notes, Phone and Contacts, Clock, Photos with a share sheet, Safari
with a shop, a news site and a restaurant, Dishy (food delivery), Hopper (rides), Northbank (on the
owner's deny list) and the home screen with two pages. What happens on them happens on phones: a
permission alert (SpringBoard's tree, not the app's), a dialog that asks for a rating, pages that
load for seconds, lists that load more at their end, a search that finds nothing and says so, a
cookie banner over a page, a keyboard over a button, a floating button over a list, a share sheet
whose rows report no position, picker wheels.

Three more things work as on a phone:

* **The system's search** ("Search" on the Home Screen, or a swipe down there) is a process of its
  own, `com.apple.Spotlight`. It finds apps by name (Return opens the best one) and what the apps
  hold: a message, a mail, an event, a reminder, a note, a person, a setting (`"finds"` in an app's
  file, `src/search.rs`). Without a match it says "No Results".
* **Holding.** A conversation, a mail, a note, a photo, a chat, a person and a Home Screen icon open
  a menu when held (`"on_hold"`, an alert with `"menu": true`). Nothing of the app behind it is in
  the tree, and a touch or a drag beside it closes it. Any other control does when held what it does
  when tapped, because iOS acts when the finger leaves it.
* **Behind the last page** of the Home Screen is the App Library, which the runner reports without
  any content.

Contacts is an app of its own beside Phone, with the same people (`"twin"` in an app's file).

### The native tools

`src/native.rs` carries the app's native tools out on what the everyday phone shows: an event a tool
adds stands in the Calendar app, a reminder it marks as done is gone from its list. They answer word
for word what the app's own tools answer: `tools/everyday-answers.json` holds 85 calls, and a test on
each side (`tests/tools.rs`, `NativeToolTests.swift`) makes them on the same calendar, lists, contacts
and alarms. As in the app, the clock is always offered and everything else only with the owner's
switch: `eval everyday --tools calendar,reminders,contacts,alarms`.

A task does not say which way to go. These can go through a tool; `tasks/everyday/with_tools.json` has
a script for each, which `eval` plays when the tools are on, and
`tests/fixtures/everyday_tools_questions.txt` the questions the owner sees:

| Task | Tools |
|---|---|
| `dentist_when` | `calendar_find` |
| `cancel_yoga` | `calendar_delete` |
| `lunch_with_priya` | `calendar_add` |
| `milk_groceries` | `reminders_add` |
| `rent_paid` | `reminders_find`, `reminders_done` |
| `wake_me_at_7` | `alarm_set` |
| `pizza_timer` | `timer_set` |
| `send_restaurant_address` | `calendar_find`, then Messages |
| `text_alex_which` | `contacts_find`, then Messages |

An alarm or a timer a tool sets is Jarvis's own. As on a phone, the Clock app does not show it and the
tool does not see those of the Clock app; the task counts either (`clock.by_jarvis`).

### Where no tree was captured

These are drawn from other captures or from Apple's user guide, and may be wrong in detail:

* which items the menus of a conversation, a mail, a note, a photo, a person and a chat have, and
  their order (the menu's shape, and all of an icon's menu, are captured); the preview of a held
  row is as large as the row, a phone shows more of its contents;
* where a pressed button's menu stands (its list is the one of a page's `select`);
* what a tap on the browser's small bar does while a web page has the keyboard (nothing here; the
  bar itself and the keyboard's "Previous", "Next" and "Done" are captured);
* the lists behind Reminders' tiles, a reminder's second line and its swipe actions;
* the system's search: where "No Results" stands, the field without the keyboard, and the
  suggestions before anything is typed, which are those of iOS 27;
* the question before a conversation is deleted.

### What still differs from an iPhone

Found on a walk through all apps on 25 December: what a person might try and what is not here.

* **System's search**: no suggestions and websites from the network (as if switched off in Settings);
  a phone would offer to search the web instead of saying "No Results". No calculations.
* **Swipes to the right** on a row (Messages: pin, mark as unread; Mail: mark as read; Notes: pin) do
  nothing.
* **Selecting several** ("Select", "Select Messages", "Select Notes", "Select Reminders") and what
  goes with it: mark all as read, delete several photos.
* **Messages**: no menu on a single message (reply, copy, delete), no contact page behind a
  conversation's name, FaceTime starts no call. **Mail**: the sender is no link to a contact, a sent
  mail cannot be opened, drafts are not kept.
* **Calendar** shows its list only, not day, month or invitations. An event cannot be changed, only
  added and deleted, always lasts an hour, and does not repeat. Of an event that repeats only the
  days up to 21 March are there, for the tools too.
* **Reminders**: a reminder's text and date cannot be changed later, a list cannot be renamed.
  **Notes**: no checklists, no folders of one's own, no locking.
* **Clock**: an alarm has no days it repeats on, no sound; timers do not run down; the stopwatch
  shows one time while it runs. The bedtime of the Health app is missing. It is always 9:41, also for
  the tools, and nothing Jarvis sets ever rings.
* **Tools**: Music and Shortcuts are not there (no such apps); nobody is invited to an event, so none
  is ever cancelled for others.
* **Phone**: no voicemail, no search in the calls. **Photos**: nothing can be edited, copied or put
  into an album.
* **Safari**: no tabs, no menus ("Page Menu", "More"), no menu on a held link; its search knows three
  sites.
* **Settings**: more than eighty rows lead to one page that says that the system manages this, and a
  typed passcode leads nowhere.
* **Chatter, Dishy, Hopper** are invented, and some of their buttons lead nowhere: a new group, a call,
  the address and the card at the checkout.
* **An icon's "Edit Home Screen"** does nothing, and an app removed from the Home Screen can still be
  opened by name.
* Text is not selected, copied or pasted anywhere, and there is no second language.

Tasks add what depends on the moment as faults: a notification banner (`screen_changes` with
`banner_ms`: no gesture is made while it is up) and wrong autocorrections (`autocorrect`).

Its 49 tasks are in `tasks/everyday/`, one file per group: a request in a person's words, a success
predicate on the phone's state (or on what the agent told the owner, `agent.summary`), `never` (what
must not have happened: a message to the wrong person, a second order), and the questions that must
or must not be asked. Every third one is **held out** (`tasks/everyday/held_out.txt`): while the
agent is being improved their transcripts are not read, only their result is. `--part seen` and
`--part held-out` run the two parts. Each task has a script, so the normal gates check that it can
be done; the questions those scripts trigger are pinned in `tests/fixtures/everyday_questions.txt`.
What small models make of these tasks is in `docs/EVERYDAY-EVAL.md`.
The runner-text mode is not covered by these tasks.

## Simulated apps

Apps are JSON files in `apps/`, embedded with `include_str!`. The schema (screens, elements with
relative frames, `column` layout, `scroll`, `for_each`, `when`/`enabled` conditions,
`{state}` templates, effects such as `goto`, `toggle`, `append`, `alert`, `sheet` (a system
process's sheet over the app), `on_hold` and menus, `finds` for the system's search, and `offers`, what iOS suggests above the keyboard: saved
passwords, passkeys, codes) is documented in `src/app.rs`; the expression language in `src/expr.rs`. Built in: `home` (SpringBoard),
`settings` (Wi-Fi, Bluetooth, Dark Mode), `messages`, `acme` (login), `club` (one saved
password), `forum` (two accounts), `ledger` (a passkey), `parcel` (a code from a message), `arcade`
(a purchase), `shop`, `notes` (long list, delete alert), `passwords` (denied by default policy), `phone`, `laden` (German checkout) and
`news` (a dense web page of 60 long headlines that overflows a 4096-token prompt, so labels are
cut to fit); for the native tools `calendar`, `reminders`, `contacts`, `clock`, `music` and
`shortcuts`. Scrollable views report an iOS-style `Vertical scroll bar, N pages` indicator with
the position as value, which the agent turns into a `… more below; scroll down` cue.

Eval tasks are JSON files in `tasks/` (`id`, `task`, `start_app`, `success` predicate such as
`messages.thread["Mom"].last == "running late"`, `expect_confirm`, `expect_status`, `max_steps`,
`human`, bundled `script`). Predicates see every app's state under its id plus
`phone.app/screen/alert`.

## Library

`run(session, &mut phone, &mut model, &mut human) -> RunReport` loops effect, IO, event with a hard
iteration cap. The report has the outcome, a readable transcript, counters (steps, model calls,
parse retries, confirmations), every runner command, request and confirmation, the final
`SimSnapshot` for assertions (`snapshot.check("settings.wifi == false")`) and the updated memory.
Faults: `SimPhone::fail_act_at(n)`, `ScriptedModel::fail_at(n)`, `RunOptions::cancel_at_effect`.
The simulated clock advances by `ClockCosts` per effect, so time budgets are testable.

## Performance

`jarvis-sim bench` times what the core does per observation: ingest of the tree, compaction,
the raw digest, prompt rendering, tap points (one control and the sweep of every control),
classify / evaluate / gate for a tap, a type, a swipe and a Return, and whole `Session::step`
rounds (observation to prompt, model reply to action, the look after an action, the fresh look
after an approval), on the ten real iOS 26 trees and on synthetic trees (list, deep, web;
`page` layout with off-screen nodes hidden as the runner reports them, `dense` layout with every
node on screen). It uses only `std::time::Instant`, is single threaded, and the synthetic trees
come from a fixed seed.

```
cd core
cargo run --release -p jarvis-sim -- bench                          # full matrix, tables
cargo run --release -p jarvis-sim --features ffi -- bench           # plus the UniFFI lift/convert stages
cargo run --release -p jarvis-sim -- bench --json out.json          # every number, machine readable
cargo run --release -p jarvis-sim -- bench --sizes 5000,10000,20000 --check   # budgets (CI)
cargo run --release -p jarvis-sim -- bench --quick --no-memory      # smoke run
```

Times are microseconds: min, p50, p99 and mean over an adaptive number of iterations (`--iters`
fixes it; the p99 of fewer than 100 samples is the slowest). Use a release build: debug is 10 to
50 times slower and `--check` refuses to run in it. The workspace release profile is
`opt-level = "s"`, which is what the phone gets. `--check` compares against the tables in
`src/bench/budget.rs`: absolute p99 limits and machine-independent scaling ratios (time at 20k
nodes over 10k, 50k over 10k). Session memory is read from the process's resident set (Linux
only; the workspace forbids the `unsafe` a counting allocator needs), so it is coarse.
