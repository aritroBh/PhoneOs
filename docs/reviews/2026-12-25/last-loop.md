# Last review: the task loop and reading the screen

One reviewer read everything that landed in `core/jarvis-agent`, `core/jarvis-observe`, `core/jarvis-memory` and `core/jarvis-proto` since 24 December together, and fixed what was found. The line numbers are of `dd44b35b`. Every finding has a test that fails without its fix: `last_<n>_…` in `core/jarvis-agent/tests/last_loop.rs` (a real `Session` on a virtual clock, against a phone that keeps its own book of what really happened). `core/jarvis-agent/tests/last_loop_property.rs` plays whole tasks with random faults against the same kind of book; most of these findings are its first catches.

| Id | Severity | Finding | State |
|---|---|---|---|
| LAST-1 | medium | The phone locks between two pieces of a long text: the model is told that nothing was typed, and types all of it behind the first half | fixed in `36846b6c` |
| LAST-2 | medium | The runner does not answer a typing that never happened: the keyboard the tap before it brought up counts as the effect ("seems done"), and "Sent" is a success with an empty field | fixed in `c0ed9352` |
| LAST-3 | medium | A second try that the phone or a tool refused makes Jarvis forget that the first one may have happened: the third is asked without a word about it, a tool without a risk is called unasked | fixed in `5392482f` |
| LAST-4 | medium | A second try that was refused outlives the effect of the first: the message is there, "done" is right, and the task ends as "Not confirmed" | fixed in `5392482f` |
| LAST-5 | low | A wait the runner could not do counts as a failed step: a right "done" after it ends as "Not confirmed" | fixed in `5392482f` |
| LAST-6 | low | After a yes to Return that came too late the model reads "not done" and not that the text was typed | fixed in `5392482f` |
| LAST-7 | medium | A step the lock gave back is missing from the learned routine: from then on the same words end as "Done (saved routine)." without it, and no model is asked | fixed in `40dd809a` |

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
