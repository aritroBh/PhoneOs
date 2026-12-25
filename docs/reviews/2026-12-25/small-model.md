# What stops a small model in everyday tasks

Read from the recorded runs of 24 December: the 33 *seen* everyday tasks (the 16 held-out ones were not read), core `6a8cc0d`, Gemma 4 E4B with llama.cpp and LiteRT-LM at temperature 0 and with one seed, Qwen3.5-4B with llama.cpp at temperature 0. Both models finish 16 to 18 of all 49 tasks.

**About four of ten steps went where nothing could come of them.** Steps in 33 tasks, and in how many tasks:

| What the model did | E4B llama.cpp (240 steps) | E4B LiteRT (225) | Qwen3.5-4B (249) | E4B llama.cpp, seed 1 (309) |
|---|---|---|---|---|
| the same step again on a screen that did not change | 14 in 14 | 11 in 11 | 7 in 7 | 16 in 16 |
| a step that changed nothing | 20 in 10 | 25 in 10 | 23 in 11 | 36 in 17 |
| asked the owner again (second and later question of a task) | 17 in 6 | 10 in 3 | 11 in 5 | 46 in 11 |
| typed into something that is no field | 10 in 8 | 2 in 1 | 3 in 2 | 10 in 7 |
| typed, and the focus was not in the field | 14 in 4 | 3 in 3 | 1 in 1 | 13 in 5 |
| tapped a greyed-out control | 8 in 2 | 9 in 2 | 3 in 2 | 5 in 2 |
| `wait`, `clear` or a scroll with "screen unchanged" | 6 in 4 | 7 in 3 | 17 in 4 | 8 in 5 |

The core is held to a grammar already, so a model cannot name an element that is not on the screen. The same can be done for steps that cannot work: what is not offered cannot be chosen, and costs no step, no question and no tokens. Several things below may be better since the measured core (`ba270255`, `060a1f3a`, `c64d43f3`, `22ded05d`, `8f30c271`, `74fb560c`, `b770b308` are newer). Whoever fixes one first shows with a test that it still happens.

| Id | Severity | What | State |
|---|---|---|---|
| SMA-1 | high | The grammar offers the same element numbers to every action: `type` can name a button, `tap` a greyed-out control, `clear` an empty field | fixed in `032c6f09` |
| SMA-2 | high | A step that changed nothing stays on offer, is chosen again and ends the run as "Stuck" | fixed in `f3bc3a77` |
| SMA-3 | high | What the pressed control did is lost when much else changed: "ok; screen changed: 0 new, 7 gone" after Wi-Fi went off, so it is switched on again | fixed in `d36ade22` |
| SMA-4 | medium | The owner is asked again and again in other words, right after an answer | fixed in `3030a56a` |
| SMA-5 | medium | A switch this run has set is set back by the same run, with a question to the owner each time | fixed in `738f07df` |
| SMA-6 | medium | A greyed-out Send says only "is disabled", not what is missing: a name typed into "To:" that is no recipient yet | fixed in `8bcc5bc8` |
| SMA-7 | medium | A value typed into a picker wheel is refused; both models do it, and nothing tells them how else | open |
| SMA-8 | medium | "Done" is taken although the text the run typed still stands unsent in front of it | fixed in `ce263745` |
| SMA-9 | low | A statement as a question to the owner: `ask_user "The iOS version on this phone is 26.5."` | fixed in `8de1f2f9` |
| SMA-10 | medium | The everyday phone lacks what a real iPhone does: "Today" in Reminders opens a menu, the Home Screen's search does nothing, a search in Messages without a hit shows nothing, holding a row opens no menu | fixed in `ef669a5a`; what still differs is listed in core/jarvis-sim/README.md |
| SMA-11 | medium | Nobody has measured the everyday tasks with the native tools (calendar, reminders, contacts, alarms), which an owner can switch on | ready in `2aab5f35`, not measured yet: copy `tools/prompt-eval/plan-tools.json` over `plan.json` to start it |

## SMA-1: what cannot work is still offered

`Offer.elements` (`core/jarvis-agent/src/schema.rs`) is one set of numbers for every action. Seen: `type [3] Button "Reply"`, `type [5] Picker "Hour"`, `type [21] StaticText "Search"`, `type [4] Button "Cancel"`, `tap [9] Button "Send" (disabled)` six times in one task.

Wanted: the numbers by action. `type` and `clear`: elements that take text (`clear`: with something in them), and the form without a number only while a field has the focus; no such element, no `type`. `tap`, `long_press`: not what is greyed out. `swipe` on an element: what can be swiped. The refusals in the session stay as they are: the grammar is a help, not the check.

Not allowed: a grammar without a way out (`done`, `fail`, going back or home, scrolling stay), a different rule in the schema and in the GBNF, more work for the sampler than the budget test allows, a set that differs from what `validate` accepts in the direction that forbids something possible.

## SMA-2: a dead end stays open

`Session::propose` counts tries by place and action and stops at three. The model reads "failed: nothing changed on screen" and chooses the same again, with the same words.

Wanted: after a step that did nothing (failed with nothing changed, or refused for a reason that holds as long as the screen is the same), this action on this element is not offered again while the screen is the same one. After the second time, since the first may have been too early. The same for `scroll` in a direction at whose end the list is, for the second `wait` in a row without a change, for `press_home` on the Home Screen, `open_app` of the app in front. "Stuck" stays as the last net.

Not allowed: that something risky becomes the only choice left and is taken for that reason (the gate asks as before; keep `fail` and a way back on offer), or that a control stays barred after the screen changed.

## SMA-3: what the step did is not said

`describe_change` (`core/jarvis-agent/src/changes.rs`): more than six changes read "screen changed: N new, N gone". Turning Wi-Fi off removes the list of networks, so the history does not say that the switch is off now.

Wanted: the pressed control's own change comes first and always ("Switch "Wi-Fi" on -> off; 7 gone"), also when the title changed with it, and also when its row has a new label.

## SMA-4: asking is not doing

`ask_user` is counted by its exact words. Seen: the same question in five wordings, "I can't say more than what I asked for. Decide yourself." five times as an answer.

Wanted: after an answer the model has to do something on the phone before it can ask again (one question back is fine when the answer is a question itself or too long to fit). Not offered, not refused. Questions the core asks (approvals, sign-in, first use) are not touched by this.

## SMA-5: undoing its own work

Seen: Wi-Fi off, on, off, on, with four approvals; the hotspot the same way.

Wanted: the first attempt to set a control back that this run has set, with the owner's yes, is refused with the reason: `You turned "Wi-Fi" off in step 3. If that is what the task wants, use done.` The second one goes through as today. Not for steppers and counters, and not when the task asks for it ("off and on again").

## SMA-6: greyed out, and why

Seen in Messages: "Sam" typed into "To:", text typed, Send greyed out, seven tries. A name becomes a recipient by choosing the person from the list below the field.

Wanted: the refusal names what the page can show: an empty field that stands before the button, or a "To:" field with typed text while rows with that text are listed ("choose the person from the list"). Nothing invented when it is not clear.

## SMA-7: picker wheels

`type` into a `Picker` is refused with "is a picker, not a text input". Both models try exactly that, then swipe left or tap.

Wanted: `type` with one of the wheel's values sets the wheel. XCTest can do it (`adjust(toPickerWheelValue:)`), so the runner needs one new command, or the core turns the wheel by short drags without momentum and reads the value after each. The gate treats it like typing into a field that sends nothing. A value the wheel does not have is an honest failure that names the values near it.

## SMA-8: typed, not sent

Seen (`reply_nadia`, Qwen): the reply stands in the message, `done`, nothing sent. Wanted: `done` right after a typed text that still stands in a form with an enabled Send (or whose Return would send) is refused once: "The text is typed but not sent." Not for a search field, and not when the task only says to write a draft.

## SMA-9: an answer is no question

Wanted: `ask_user` whose text asks nothing (no question mark in any script, no question word) is answered once with "That is no question. An answer to the task goes into done." The second time it is asked.

## SMA-10: the everyday phone

`core/jarvis-sim/apps/everyday`. What a real iPhone does and the simulated one does not, seen in these runs: Reminders' tiles "Today", "Scheduled", "All", "Flagged" open their lists; the search on the Home Screen opens the system's search, which finds apps by name; Messages' search shows hits or "No Results"; holding a conversation or a mail opens a menu with, among others, the way to delete it (which asks like every deletion). Built after the captured trees of iOS 26 and 27, not from memory. What a script used before must still work; the held-out tasks' results are compared only as numbers.

## SMA-11: with the native tools

`--tools` acts on the small built-in apps only. Wanted: the same tools on the state of the everyday phone, so that "wake me up at 7", "lunch with Priya" or "I paid the rent, tick it off" can go the way they would on a phone where the owner has switched the tools on. Then one measurement with both models, tools off and on.
