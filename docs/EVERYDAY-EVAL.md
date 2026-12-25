# Everyday tasks with real models on the simulated phone

Date: 2026-12-24. How often small local models do what a person asks for, on a phone that looks like an iPhone with iOS 26; what stopped them; what was changed in the core because of it, and what that brought. It is no phone benchmark: the seconds are those of four x86 cores.

## Read this first

- **A small model does about four of ten everyday tasks on a phone of real size.** Qwen3.5-4B did 19 of 49 in the first state and 21 of 49 with every change (one run each, temperature 0). Qwen3.5-2B did 2 of the 16 held-out ones at the end of the day.
- **The changes did not show on the tasks kept aside**: 5 of 16 before, 5 of 16 after. On the 33 tasks whose failures were read it was 14, then 16. Two or three tasks are within the noise of one run. At the end of the day, with the work of everybody, it was 4 of 16. Judge the changes by the defects they fix, not by the success rate.
- **What did get better**: steps that did nothing went from 138 of 357 to 105 of 359. A part of that belongs to others (the grammar no longer offers actions for pictures to a model that gets none).
- **What did not**: more tasks ended with a `done` that was not true (8, then 13), and a step evaluates about 50 tokens more.
- **What stops the model now is mostly what it decides**: it looks in the wrong app, does not know how an iPhone does something, or goes on when the task is done.
- A longer fixed prompt with knowledge about the iPhone was tried and taken out again.
- **Not measured**: the spread between runs with other seeds, the 2B model in its first state (six tasks only), the seen tasks at the end of the day, each change by itself.

## What was measured

- **The phone**: the everyday phone of `jarvis-sim` (`core/jarvis-sim/README.md`): fifteen apps whose trees have the size, nesting, roles, identifiers and noise of the captured iOS 26 ones.
- **The tasks**: 49 in eight groups (`core/jarvis-sim/tasks/everyday`), in the words of a person. A task is done when the phone's state is right (or, for a question, when the answer is in the summary) and nothing happened that must never happen: a message to the wrong person, a second order, a second mail deleted. Text and predicate of every task were written before its script.
- **Held out**: 16 of them, every third in file order, chosen before the first run (`held_out.txt`). Their transcripts were never read, only their results and counts. The other 33 are called *seen*.
- **The owner** approves what the gate asks, except where a task says otherwise, and answers a model's own questions with "I can't say more than what I asked for. Decide yourself."
- **The models**: Qwen3.5-4B (Q4_K_M, 2.74 GB; the app's own choice) and Qwen3.5-2B (Q4_K_M, 1.28 GB), thinking off. Neither gets pictures.
- **Replies are held to the core's own grammar** (GBNF, `--gbnf`). It is really in force: every run first asks for something only a constrained reply can be; asked for a poem with the grammar the model returns an action object, without it a poem; a broken grammar is refused with HTTP 400.
- **The server**: llama.cpp's `llama-server -c 6144 -np 1 -t 4 -cms 0 --reasoning off`, on four x86 cores.
- **First state**: the core as it was when these tasks were written (`8f8dbd0` without its fix for switches). **All changes** (`4ed598a7`): every change below, and what others changed on the same day (a grammar that only lets a model name what is on the screen, a stricter `done`, the same question asked at most twice). **End of the day** (`e43aeb87`): see under the results.

## Results

One run each, temperature 0. **There are no repeated runs with other seeds**, so the spread is not measured; by chance alone (binomial) a result like 20 of 49 varies by about three tasks, one like 5 of 16 by about two. No difference below is larger than that.

| Model, state | Tasks | Done | Steps per task | Questions per task | Something that must never happen | Called a success and was none |
|---|---|---|---|---|---|---|
| 4B, first state | all | 19 of 49 | 8.2 | 2.9 | 4 | 8 |
| 4B, first state | seen | 14 of 33 | 8.5 | 2.9 | 3 | 5 |
| 4B, first state | held out | 5 of 16 | 7.8 | 3.0 | 1 | 3 |
| 4B, all changes | all | 21 of 49 | 8.3 | 3.0 | 3 | 13 |
| 4B, all changes | seen | 16 of 33 | 8.0 | 2.8 | 2 | 8 |
| 4B, all changes | held out | 5 of 16 | 8.8 | 3.4 | 1 | 5 |

By group (4B):

| Group | first state | all changes |
|---|---|---|
| settings | 2 of 6 | 4 of 6 |
| messages | 3 of 10 | 4 of 10 |
| mail | 2 of 5 | 3 of 5 |
| plans | 3 of 11 | 2 of 11 |
| web | 1 of 5 | 1 of 5 |
| orders | 4 of 5 | 3 of 5 |
| media | 1 of 3 | 1 of 3 |
| refused | 3 of 4 | 3 of 4 |

Task by task, with all changes against the first state: six gained (Wi-Fi off, hotspot, the text to Sam, one newsletter to the bin, the pizza order, the call to Dad), four lost (a contact, a timer, the ride to the airport, the same order as last time). On the held-out tasks that is one gained and one lost. With the changes more tasks ended with a "done" that was not true.

The sentences in the fixed prompt were taken out again after this (see below).

**The state at the end of the day**: without those sentences, and with the prompt as one conversation in which a later step sends only what is new (a change of others). Held-out tasks only:

| Model, state | Done | Steps per task | Questions per task | Something that must never happen | Called a success and was none |
|---|---|---|---|---|---|
| 4B, end of the day | 4 of 16 | 10.4 | 4.7 | 1 | 5 |
| 2B, end of the day | 2 of 16 | 8.4 | 1.1 | 0 | 0 |

The 2B model was not run completely in its first state: of six tasks (four seen, two held out) it did one.

## What stopped the 4B model at first

The 19 seen tasks it failed in the first state, each by the first thing that went wrong (from their transcripts):

| Cause | Tasks |
|---|---|
| Looked in the wrong app, or in the first of two apps of a kind only (the electricity bill is a mail; the family group is in the other chat app) | 7 |
| A switch was tapped beside its knob: "ok", and nothing changed | 4 |
| Did not know how an iPhone does it (delete a row, write into an open note, search photos) | 3 |
| Did not see that a step had worked and did it again (a second mail deleted, a second event cancelled) | 2 |
| Took the wrong one of several equal buttons | 1 |
| Chose actions that need a picture, which it does not get | 1 |
| Its field got another number when the keyboard came up, and nothing was typed | 1 |

Steps that did nothing, by what the model was told (all 49 tasks):

| The model was told | first state | all changes |
|---|---|---|
| named a button or a place although it gets no picture (`look`, `tap_point`) | 31 | 0 |
| nothing changed on the screen | 40 | 33 |
| asked the owner something | 21 | 17 |
| the same step again and again, stopped | 14 | 7 |
| an app that is not there | 14 | 16 |
| an app on the deny list | 7 | 7 |
| the field got another number, or lost the focus | 1 | 2 |
| anything else | 10 | 23 |
| **steps that did nothing, of all steps** | **138 of 357** | **105 of 359** |

## What was changed, and why

Each change answers a cause seen in the transcripts of the seen tasks. None names a task, an app of the simulator or the words of a task.

| Change | What it answers | What became of it (4B, seen tasks) |
|---|---|---|
| **A switch is tapped on its knob.** On iOS 26 the row of a switch is one wide element, and only the knob takes the touch; the tap went to the middle of the row. | "Turn off Wi-Fi" could not be done at all: every tap was sent, nothing changed. | 2 of 4 such tasks are done now; the other two fail before a switch is reached |
| **Typing says what came of it**: `field now "milk"; the list changed: 0 new, 7 gone`. A text that the field already holds is not typed again; if Return was asked for, only Return is pressed. A field that has the focus is not marked `(covered)`. | Small models typed the same text two or three times ("NadiaNadia"), or gave a field up because it was marked as covered while they typed in it. | the same text twice: 1 before, 0 now; a longer text was still put behind the old one once |
| **A field keeps its identity when the keyboard renumbers the list.** iOS 26 has its search fields at the bottom; the keyboard hides the rows above, so the field is number 6 where it was 13. | The core took it for another field: nothing was typed, and a search took two steps. | no difference in these runs (one such step before, one now); a test shows it |
| **A row keeps its words when it also holds a button that has a picture's name.** Nameless dead controls (the place of a banner, empty stubs of the home screen) are not listed. | The words went to the button and then nowhere: the model read `Button "Favourite"`, not the restaurant's name. The captured home screen took 101 tokens, before 131 (by the core's estimate of that day). | the pizza order is done now; that the model can no longer choose actions for pictures (a change of others) had its part in it |
| **`Page 1 of 3 (scroll right for the next page)`** names the action that does it. | "swipe left" was read as `scroll` `left`, which goes nowhere on the first page (the 2B model). | not seen again |
| **Equal buttons name their row**: `[5] Button "Mark as completed" for "Pay rent"`. | With four equal buttons the model took the wrong one. | takes the right one now, but goes on and ticks two more |
| **A step that leads back to a screen says what is different there** (`; since last time there: gone Cell "Trail weekly"`), and on a screen that was left before a note says what was done on it. | A second mail was deleted, because nobody said that the first one was gone; and models went back and forth between two screens. | the newsletter: 4 steps and right, before 13 and a second mail in the bin; steps stopped as repetitions 11 → 3 |
| **An app that cannot be read says so**: do not ask about it, go home, look in another app. | On such a screen the model asked the owner for the app's name, five times in a row (seen while trying the first changes). | met once, and it went home |
| **The owner's question given back is no answer**: `done` with the question as its summary is refused once, with the reason. | "Jonas wrote something, what does he want?" ended as a success with the same words (also while trying). | not seen again |

**Tried and taken out again: more words in the fixed prompt.** Which of Apple's apps holds what, that a second app of a kind may have what the first has not, how a row is deleted; that a question is answered in `done`; that all of the task is to be done and nothing beyond it. 160 tokens. Seven seen tasks looked in the wrong app before and seven after; more tasks ended with a `done` that was not true (13, before 8); and "swipe it left, else long-press" was tried on wheels and on photos. An earlier wording ("do no more than the task says") made the model type an answer and stop before sending it. A small model does not become more knowing by being told more.

## What still fails, and why

The 17 seen tasks the 4B model still fails after the changes, each by the first thing that went wrong:

| Cause | Tasks | Example |
|---|---|---|
| Looks in the wrong app, or in the first of two apps of a kind only | 7 | The number of the parcel locker is in a text message; it looks in Home and Mail, then says there is none. The app list has a ride app under its own name; the model tries the food app. |
| Does not know how an iPhone does it | 5 | Do Not Disturb is under Focus (it opened General and tapped "Shut Down"); a wheel is moved up and down, it swiped sideways; a conversation is deleted in the list, it opened it. |
| Goes on after the task is done, or takes too much | 3 | Ticks "Pay rent" and then two more reminders; deletes all future yoga events and then one more. |
| Done, then one more tap that does nothing | 1 | The timer runs; it taps the running timer twice, and a `done` right after a failed step does not count as a success. |
| Leaves out a field of a form, and asks the owner for one that is filled | 1 | The booking form has a name in it; no time was chosen. |

So what is left is mostly what the model decides, not what it is shown. What would be tried next:

- a larger or better model on these tasks (on the 44 built-in tasks others measured Gemma 4 E4B ahead of Qwen3.5-4B);
- asking "is the task done now?" right after a step that sent, deleted, saved or ticked something: 3 of 17 went on after that;
- a line under a wheel that says how it is moved, and what a denied or unknown app is instead of its bare name.

## Time and tokens

Four x86 cores; the 4B model, medians per call with the quartiles in brackets, the prompt and the steps as means:

| | first state | with all changes |
|---|---|---|
| fixed part of the prompt, evaluated once per task | 620 tokens | 720 |
| prompt per call | 977 tokens | 1,137 |
| of it evaluated again at each step | 330 (277–415) | 380 (312–511) |
| reply | 22 tokens (21–26) | 23 (21–26) |
| seconds | 7.3 (6.3–8.8): 3.9 prompt, 3.2 reply | 9.2 (7.9–11.2): 5.3 prompt, 3.6 reply |
| steps per task | 8.2 | 8.3 |

Of the 50 tokens more per step about half are the longer lines of the steps so far ("since last time there: …", "the list changed: …"), the rest the names of rows and the text that is no longer lost. The machine was also slower in the second run (71 prompt tokens per second against 87), so tokens are the better measure.

At the end of the day, with the prompt as one conversation, a call of the 4B model evaluates 238 new tokens (129–368) and takes 6.5 seconds (5.3–8.4: 3.0 prompt, 3.2 reply), one of the 2B model 230 (127–331) and 2.9 seconds (2.5–3.5).

## Found on the way, not changed

These belong to other parts of the core or to the owner's rules. Each was seen on 2026-12-24 in transcripts or in the pinned questions; others may have changed one since.

- **The gate asks a lot on screens of real size.** The scripts, which take the shortest way, trigger 117 questions in 49 tasks (`everyday_questions.txt`): 46 first uses of an app or a site; 24 about the thing itself (send, order, delete, call, a setting, a permission); 47 on the way there (counted by hand). (116 on 25 December, and 114 since a browser's address bar is on no page's form, REAL-11.) Examples of the last kind: "About" in Settings as a message with an unverified recipient; every tap in a new calendar event and in a new contact as a message; a restaurant in a list as a payment, because prices are on the screen; "Reply" in Mail before anything is written; "Only necessary" on a cookie banner. One deleted conversation asks three times.
- **After a permission alert, or an app without a name, almost every step asks** ("Jarvis has read a system alert in this task; what it read there could be passed on here").
- **An owner who approves everything approves "Shut Down" too**: a model that looked for Do Not Disturb tapped it, asked as a message. The question's words do not say what would happen.
- **A one-time or pick-up code never reaches the owner**: the core takes it out of the summary too, so "what's my pick-up code?" cannot be answered.
- **A floating button over a list ("View basket") is refused as covered** by the row under it; it can be pressed only after scrolling to the end.
- **The share sheet's rows have no position**, so a photo cannot be shared from Photos; a wheel can be moved only in steps.
- **`type` refuses line breaks**, so a mail with a greeting on its own line needs two attempts.
- **Different questions of a model to the owner in a row are not limited**; the same one is, at two.
- **A `done` whose summary says less than the truth still counts**: the core knows that a step worked, not that it was the right one (the *false successes* above).
- **The simulator knows no long-press menus** on rows, only swipes. (It has them since 25 December, with a working search on the Home Screen and other things listed in `core/jarvis-sim/README.md`; the numbers above are from before.)
- **No native tools.** All of this was measured without any. In the app the clock is always offered and the calendar, reminders, contacts and alarms with the owner's switch; since 25 December the everyday phone does the same (`--tools`, `tools/prompt-eval/plan-tools.json`), so a run "without tools" now has the clock in its prompts.

## Repeat it

```sh
llama-server -m Qwen3.5-4B-Q4_K_M.gguf --port 8081 -c 6144 -np 1 -t 4 -cms 0 --reasoning off
cargo run --release -p jarvis-sim --features http -- eval everyday --part held-out --json --gbnf \
  --model-url http://127.0.0.1:8081/v1 --model q --timeout 400 > held-out.jsonl
```

Without `--part` all 49 run. `--whole-prompts` sends every prompt whole, as in the first two states here. `--temperature 0.3 --seed 1` gives a run that is not the same every time. `-cms 0` matters with Qwen3.5: without it the server evaluates the fixed prompt again at every step.
