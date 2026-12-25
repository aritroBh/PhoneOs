# Last review: the task loop and reading the screen

One reviewer read everything that landed in `core/jarvis-agent`, `core/jarvis-observe`, `core/jarvis-memory` and `core/jarvis-proto` since 24 December together, and fixed what was found. The line numbers are of `dd44b35b`. Every finding has a test that fails without its fix: `last_<n>_…` in `core/jarvis-agent/tests/last_loop.rs` (a real `Session` on a virtual clock, against a phone that keeps its own book of what really happened).

Most of them were caught by two tests that stay:

- `core/jarvis-agent/tests/last_loop_property.rs`: a task with two messages, random faults, and a book of what the phone really did, against what the model is told and what the end says.
- `core/jarvis-sim/tests/whole_tasks_with_faults.rs`: all scripted tasks of both simulated phones (100) with random locks, notifications, other apps in front, unanswered commands and failing looks, the first time, as a saved routine, and as one that a run with faults has taught. The model goes by what it is told and what the screen shows. At the end the phone is compared with what the owner is told.

| Id | Severity | Finding | State |
|---|---|---|---|
| LAST-1 | medium | The phone locks between two pieces of a long text: the model is told that nothing was typed, and types all of it behind the first half | fixed in `36846b6c` |
| LAST-2 | medium | The runner does not answer a typing that never happened: the keyboard the tap before it brought up counts as the effect ("seems done"), and "Sent" is a success with an empty field | fixed in `c0ed9352` |
| LAST-3 | medium | A second try that the phone or a tool refused makes Jarvis forget that the first one may have happened: the third is asked without a word about it, a tool without a risk is called unasked | fixed in `5392482f` |
| LAST-4 | medium | A second try that was refused outlives the effect of the first: the message is there, "done" is right, and the task ends as "Not confirmed" | fixed in `5392482f` |
| LAST-5 | low | A wait the runner could not do counts as a failed step: a right "done" after it ends as "Not confirmed" | fixed in `5392482f` |
| LAST-6 | low | After a yes to Return that came too late the model reads "not done" and not that the text was typed | fixed in `5392482f` |
| LAST-7 | medium | A step the lock gave back is missing from the learned routine: from then on the same words end as "Done (saved routine)." without it, and no model is asked | fixed in `40dd809a` |
| LAST-8 | medium | A step that was never done counts as one that came to nothing: with a call in front twice, or two late answers, "Send" is not offered any more and the task cannot be finished | fixed in `456cb6d4` |
| LAST-9 | low | "Blink the lamp three times" ends as "Stuck" after two rounds: the words from "two" to "five" are no numbers | fixed in `a063e709` |
| LAST-10 | medium | Three late answers in a whole task end it, however far apart and however well it goes in between | fixed in `db81e016` |
| LAST-11 | medium | The runner does not answer the tap on Send, then the phone locks: the model is told "done" for something nobody knows | fixed in `395b0218` |
| LAST-12 | low | After a lock the question says "the phone did not answer the first try" of a step the phone had answered | fixed in `5420ac40` |
| LAST-13 | medium | The app goes to the background or crashes after a tap nobody answered for: "seems to have worked, only late", and "done" is a success although nothing was sent | fixed in `d456e275` |
| LAST-14 | medium | One of fourteen characters was deleted late, or half a text arrived late: the model is told that the whole step "seems to have worked", and goes on behind the rest | fixed in `9c0294cb` |

"`done` right after a step the lock had refused is a success" was found here too, while `da9846f5` fixed it.

## LAST-1. A lock in the middle of a text

**Scenario.** "Tell Mom: …" with 200 characters. They go out as 144 and 56. The phone locks after the first piece. The model reads `not done: the phone locked before anything was typed` beside a field that holds the first 144 characters, and types all 200 again, behind them.

**Trace.** `interrupt` (`core/jarvis-agent/src/session.rs:2276`) takes every refused text for the first. A failed piece was told right (`on_act`, 1872), so two changes contradict each other: pieces (TAP-3) and what a lock before the text says.

**Fix.** The same question in both places (`typed_in_part`): "the first part of the text is in the field, check what it holds and type only the rest", a failed step.

## LAST-2. The keyboard as evidence

**Scenario.** The message field has no cursor yet. The tap goes well, the keyboard comes up, the text gets no answer and never arrives. The field is of a kind that reports no value when it is empty. The model reads `seems done: no answer from the phone's runner, but the screen shows a change (field now empty)`; "Sent" ends the task as a success.

**Trace.** `verify_typing` (6364) compares with the screen from before the tap, not with the one the text was typed on (`TypeCheck::on`). The doubt then falls for the same reason (`before`, 7840).

**Fix.** `changed_beside(&check.on, …)`, and the doubt of a typing leaves the keyboard out (`before_it_ran`).

## LAST-3. The first try is forgotten when the second is about to be sent

**Scenario.** (a) Send gets no answer; the message left. The model taps again, the owner is asked "This may already have happened" and says yes, the phone locks and refuses. After the unlock the third tap is asked like a first one. (b) `calendar_add` gets no answer; the event is there. The second call is asked, and fails ("no access"). The third is made without a question.

**Trace.** `execute` (6188) calls `sent_again`, which drops what is remembered, before anything is sent.

**Fix.** When the command, or the call, was carried out or may have been.

## LAST-4. A failure that is none

**Scenario.** Send shows nothing (a slow server). The second try, allowed by the owner, is refused by the runner. Then the message shows. "Sent" ends as `Not confirmed: the last step failed (tap 'Send' → failed: …), and nothing worked after it`, and the owner sends it by hand.

**Trace.** `seen` (`evidence.rs:393`) takes back the doubt of the first try; `failed` (252) of the second stays. The same after "not done: repeated action".

**Fix.** A step that is like one whose effect may still show, and that did nothing, adds nothing to what is known (`Evidence::failed`).

## LAST-5. A wait that failed

`on_act` (1807) let a wait without an answer be over, and not one that failed. **Fix.** Both.

## LAST-6. A yes to Return that came too late

`approval_stale` (2851) said `not done: the screen changed after the owner approved it` for a `type … submit` whose text stood in the field. Typing it once more is caught when it is the same text (`typed_already`), not when the model changes a word. **Fix.** "…, so Return was not pressed; the text was typed".

## LAST-7. A routine that leaves something out

**Scenario.** "Turn on the lamp": the list, the lamp, the switch. The phone locks, the runner refuses the tap on the switch. The model goes back and says "The lamp is on" (that a tap on Back is enough for that: P42C-6). The next time: two taps, "Done (saved routine).", the lamp is off, no model was asked, and it counts as a success of the routine.

**Trace.** `put_off` (3042) tells the model and the evidence, not the recorder. A refused step does (`Recorder::step_refused`).

**Fix.** The same call: the end of what is learned stays open, the model looks at it once and the routine is replaced by one that knows its end.

## LAST-8. A step that was never done is no dead end

**Scenario.** "Text Mom". Twice, when Send is chosen, a call is in front and the runner refuses the tap. Or the owner says yes twice and a line on the screen has changed each time. Send was never pressed. The model held to the grammar cannot choose it any more ("nothing came of it here"), until something else on the screen changes, and nothing does.

**Trace.** SMA-2 (`session/offers.rs`) counts what the model chose and what the next look shows; `put_off` (3042), `approval_stale` (2843) and `banner_stays` (3415) give the step back and tell only `tries`, and `approval_stale` not even that ("not done: repeated action" at the third late yes).

**Fix.** One helper (`not_tried`) for all three: chosen again it is no repetition, and it stays on offer. Each of the three has a limit of its own.

## LAST-9. Three times

`asked_times` (`core/jarvis-agent/src/rounds.rs:485`) lets a step lead back to the same screen as often as the request says. Digits count from 1, words began at "six". "Blink the lamp 3 times" worked, "three times" did not. **Fix.** The words from "twice" to "five".

## LAST-10. Late answers far apart

**Scenario.** "Delete all my alarms", six of them, each with its question. Three times in ten minutes a line on the screen changes while the owner reads. The task ends as "the screen kept changing after you approved", with one alarm left.

**Trace.** `stale_approvals` (689, 2860) is never set back. The limit is there for a screen that never holds still (`MAX_STALE_APPROVALS`).

**Fix.** An approved step that is carried out starts the count anew.

## LAST-11. "Done", says nobody

**Scenario.** The runner hangs on the tap on Send: 16 seconds without an answer. In that time the phone locks itself. After the unlock the model reads `tap "Send" -> done, but the phone locked before the result could be checked`. The message never left. If anything else on the screen is different by then, "Sent" is a success.

**Trace.** `interrupt` (2276) says "done" for every command after which the look is missing: at the look, at the wait before a second one, and at the wait for a typed text. `pending.unanswered` stands beside it and is not asked. Both changes are right by themselves (a lock during the look; commands without an answer).

**Fix.** Done is said only where the runner said so. Otherwise: "interrupted: the phone locked while this ran; it may or may not have happened, check the screen".

## LAST-12. Why nobody knows

Jarvis pressed Send, the runner said so, and the phone locked before the next look. The question before a second try gave the reason of another case: `This may already have happened: the phone did not answer the first try` (`tried_note`, `core/jarvis-agent/src/prompt.rs`). The owner reads that nothing may have been pressed. **Fix.** "…: the phone locked before the result of the first try could be seen".

## LAST-13. The Home Screen is no sign of anything

**Scenario.** "Take yoga out of my calendar". The tap on "Delete This Event Only" gets no answer and never happens. While the model thinks, the app goes to the background: it crashed, or the owner pressed Home. The model reads `The screen changed before the action (the same step from before seems to have worked, only late)`, says "Yoga is gone", and the task ends as a success. Found by whole tasks of the simulator with random faults (`cancel_yoga`).

**Trace.** `Before::differs` (`core/jarvis-agent/src/evidence.rs:203`) takes every other screen for a sign of the step. It decides three things: the note above (`came_late`), whether a doubt falls (`seen`), and "seems done" at the look right after a command without an answer (`record_unanswered`, where the diff alone decided).

**Fix.** No step inside an app leads to the Home Screen but Home. There it is no sign, in all three. An alert of the system, which is SpringBoard's too, still is one. The model is told that the app is not in front any more, and to open it and check.

## LAST-14. Half a text

**Scenario.** The message field is to be emptied and written anew. The runner does not answer the first Delete and carries out that one 18 seconds later. The model chooses `clear` again, the look before it shows one character less, and the model reads `The screen changed before the action (the same step from before seems to have worked, only late); it was not done`. It types, and the message reads "running late running late". The owner sees it in the question, or not. The same with a text of which the first half arrives late: "Sent" over half a text is a success.

**Trace.** `Before::differs` (`core/jarvis-agent/src/evidence.rs:203`) compares the field with what it held before the step. Any other text in it was a sign.

**Fix.** A typing or a deletion has worked when the field holds the whole text (`check_typed`, as after every typing), or nothing. Until then the look says what is true: "the control it acts on changed".
