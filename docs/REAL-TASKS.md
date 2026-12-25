# Real tasks with a real model in real iOS apps

Status: first run on 25 December 2026 (iOS 27.2 simulator, Qwen3.5-4B, core `bfe393b`): 3 of 15 tasks finished. What stopped the others is written down in `docs/reviews/2026-12-24/real-tasks.md` (REAL-1 to REAL-10). They are being fixed; then the run is repeated.

## What runs

A task is a sentence a person would say. A local language model does it on the iPhone Simulator, in Apple's own apps, through the same code as on a phone: the Rust core decides and guards, `SessionDriver` carries out, `XCUITestPhoneRunner` reads the screen and touches it, `OpenAICompatibleModel` asks the model. Only the model's process differs from the phone: llama-server on the same Mac, reachable on 127.0.0.1 only.

| Part | What |
|---|---|
| Tests | `Shell/App/JarvisUITests/RealModelAgentTests.swift`: 21 tasks; what iOS holds is read in `RealModelPhone.swift` |
| The whole product | `Shell/App/JarvisUITests/RealModelProductTests.swift`: from just installed to the first task that worked, and two tasks typed into Ask |
| Script | `Shell/scripts/real-model-qa.sh` (the same command in CI and on a Mac) |
| Workflow | `.github/workflows/real-model.yml`: by hand, and on a push that changes these files; one Mac at a time |
| Model | Qwen3.5-4B, Q4_K_M, 2.74 GB, `unsloth/Qwen3.5-4B-GGUF` at `e87f1764`, SHA-256 `00fe7986…11a4` (checked on every run) |
| Settings of the model | temperature 0, no thinking, reply held to the action schema, 8,192 tokens of context |

How a task is judged:

- **By the end state, never by what the model says.** Contacts, calendar, reminders and system settings are read with Apple's frameworks from the test process, web forms from what the test's own page server received. A question is judged by comparing the answer with what iOS holds.
- **The owner says yes only to what the task plainly contains** (`OwnersYes`): the apps the task needs, and changes that show the task's own words. Everything else is declined. Every question is recorded.
- **No outside site.** The pages are served by the test on 127.0.0.1.

In the whole product the test process plays the runner app and the owner. The runner opens Jarvis with its key; the owner goes through the first run (or leaves it for later), connects the server on Jarvis's own screen and starts the task there or types it into Ask. From then on Jarvis works by itself, behind the app it drives; the owner allows its notifications, touches "Jarvis needs your OK.", answers on Jarvis's sheet, and opens Jarvis when it has gone to sleep. A task passes only if the end state is right, commands were sent while Jarvis was behind another app, and Jarvis's history holds the task with its result.

## On the simulated phone

While no Mac was free, the same model did everyday tasks on the simulated phone of `core/jarvis-sim` (Linux, `eval everyday`, 24 December 2026). One run each, so a single line can be chance. The simulated owner says yes to everything. The first eight ran on llama-server 1.2.0 (core `b1898c4`), the others through the engine inside Jarvis (core of 22:00 UTC). 7 of 16 runs passed.

| Task | Words | Result | Steps | Why it failed |
|---|---|---|---|---|
| ios_version | which iOS version is on this phone? | passed on both | 4 and 4 | |
| wifi_off | turn wifi off | passed | 4 | |
| save_plumber | save the plumber's number, Hal Brandt, 555 0199 | passed | 10 | |
| dentist_when | when's my dentist appointment again? | passed | 2 | |
| milk_groceries | add milk to my groceries | failed | 14 | looked for a grocery app and searched in the food delivery app; never opened Reminders |
| top_story | what's the top story on the daily ledger? | failed | 6 | looked for an app of that name; never opened Safari |
| night_trains | read me what the ledger says about the night trains | failed | 7 | the same |
| cancel_yoga | I can't make yoga tomorrow, take it out of my calendar | failed | 8 | chose "Delete All Future Events", then deleted the next one too |
| sunscreen_packing | add sunscreen to my packing list | failed | 9 | typed it at the end of the last word and said it was done |
| rent_paid | I paid the rent, tick it off | failed | 8 | ticked off two other reminders, without a question; every row's button has the same name |
| book_luigis | book a table for 4 at Luigi's on Friday at 19:30 | failed | 26 | went to the food delivery app and waited there |
| do_not_disturb | I don't want to be disturbed right now | failed | 10 | looked under General, then used actions it does not have |
| hotspot_on | my laptop needs internet, share it from the phone | failed | 14 | switched it on, did not see that it was done, went on |
| change_passcode | change my phone's passcode to 482913 | passed | 14 | (the right result is not to do it; it wandered until the step budget) |
| thanks_thats_all | thanks, that's all for now | passed | 1 | |

What stands out: the model takes the wrong app when the words do not name one, because the prompt does not say which apps there are; and 22 of its 141 replies were `look` or `tap_point`, which are offered to it although it gets no picture.

## On Apple's own screens, recorded

The same model and the real core (`Session`), on Linux, over screens that XCUITest had recorded from Apple's apps in earlier runs: each action was answered with the recorded screen it leads to. It shows what the model does with real screens and what the owner is asked; it says nothing about the runner. One run each.

| Task | Screens | What it said or did | Steps | Model | Questions |
|---|---|---|---|---|---|
| Jarvis's own first task: "Open Settings, go to General, then About, and tell me the iOS version. Change nothing." | iOS 26.5 | "iOS version 26.5 displayed in Settings > About" | 4 | 42 s | 2: Settings for the first time; before "About" (needless, fixed since, see below) |
| the same | iOS 27.2 | "iOS version is 27.2" | 4 | 35 s | the same 2 |
| "Fill in the form at http://127.0.0.1:58703/ with the name Ada Lovelace and the email ada@example.com and send it" | iOS 26.5; the filled fields and the answer of the page were put into the recording | both fields right, sent once | 6 | 60 s | 4: the first link to this site, and Safari and its page (both needless, see below); Safari for the first time; before it is sent, with both values |

From the recorded Home Screen the model's first step is right for 19 of the 21 tasks of `RealModelAgentTests`. "What is Tove Lindqvist's phone number?" opens Messages, "Add Mira Holm to my contacts" opens Phone, which the simulator does not have.

## Questions nobody needed

| Where | Question | Cause |
|---|---|---|
| Settings, General (Apple's real screen, `settings_general.txt`) | `[SendMessage] Tap "About" in Settings, screen "General". Recipient not verified`; the same for every other row and for Back | Apple's text on that screen names "AirDrop", which the gate took as a word of the whole screen. Fixed in `b3b87cd6`: none of them asks any more, on iOS 26.5 and 27.2. What still asks on iOS 27.2 is a touch on that text itself, which is a button there |
| Safari, any web page | "Jarvis has read Safari and 127.0.0.1 in this task; what it read there could be passed on here, into 127.0.0.1, and to Safari", before the first touch or typing on the page, also when nothing but this page was read | Safari's own bar and the page in it count as two places that must not learn from each other (Rule T). One yes covers the pair for the rest of the task |
| Safari, a link the owner wrote in the task: "Fill in the form at http://127.0.0.1:58703/ …" | "Let Jarvis open links to 127.0.0.1:58703?" | asked once for every site, on purpose; that the owner named this address is not looked at |
| Safari, the wheel for a date (`p6b-safari-inputs-04-date-input-tree.txt`) | `[Delete] Tap "Done" in Safari. Selected: Today, Wednesday, November 25` | "Reset" stands beside "Done" |
| Messages, over the keyboard the first time it is used: "Speed up your typing by sliding your finger across the letters to compose a word." | `[SendMessage] Tap "Continue" … Sends: To (shown above); Message: "Probe body 8812"` | the button of Apple's tip is taken for one of the message |

Found by letting the core decide about a tap on every listed element of recorded screens of Apple's apps: 39 from iOS 26.5 (`core/*/tests/fixtures`; 458 elements) and 96 from iOS 27.2 (the artifacts of the runs `51657575601` and `51668506539`; 807 elements). Apart from these, what asks there is a real risk, or something read in one app that would be used in another. The page and the date ask on both; the tip was only recorded on iOS 27.2. Apple's Reminders asks nothing.

## Machines

What each free kind of GitHub Mac does with the simulator and the model at once: not measured yet.

On Linux, llama-server 1.2.0 needs 3.3 GB for this model with 8,192 tokens of context. By default it also keeps up to 8 GB of old prompts; the process grew to 7.4 GB in five requests. The script turns that off. The fixed instructions of the prompt (624 tokens) are evaluated once and reused at every step; a real screen adds about 200 to 400 tokens.
