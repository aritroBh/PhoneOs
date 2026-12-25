# The run itself: budgets, retries, typing, ends of a task: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| RUN-1 | high | A learned routine taps a switch without looking at its state: it does the opposite and reports success | fixed in 4d0dfbd |
| RUN-2 | high | A command that was carried out but answered too late is recorded as failed: the routine learned from it leaves that step out, and a sent message is reported as not sent | fixed in `f5f5572`; the look after it, the question before a second send and tools in `da2b4cd` |
| RUN-3 | high | `wait` counts as "something worked": after a declined purchase or a failed step the task still ends as Success, and the incomplete routine is learned | fixed in `da2b4cd` |
| RUN-4 | high | A session in which the owner declined a step still teaches a routine under the same words: the next request "succeeds" without doing anything | fixed in 4d0dfbd |
| RUN-5 | medium | The stuck counter runs over the whole task: a task with three equal rounds fails after two | fixed in `c2fe6eba`, circles of several steps too |
| RUN-6 | medium | Text that a field formats by itself (phone number, card, date, amount) is deleted, typed again and reported as failed, although the entry is right | fixed in `22ded05` |
| RUN-7 | medium | The correction of a mistyped text deletes characters the owner wrote | fixed in `22ded05` |
| RUN-8 | medium | When pressing Return fails after the typing, the model is not told that the text is already in the field; repeating the step sends the text twice in one message | fixed: the message and the Return that did nothing in `da2b4cd`, the second typing in `22ded05` |
| RUN-9 | medium | Return alone can never be pressed: `type` with an empty text and submit is always refused | fixed in `22ded05` |
| RUN-10 | medium | A text longer than about 230 tokens can never be typed: the reply is cut at 256 tokens and the model is told that its thought was too long | fixed in `21febef` and `9c4b2ca` (see MODEL-6) |
| RUN-11 | medium | `clear` reports "ok" while text is left in the field, so the new text is added to the old one | fixed in `22ded05` |
| RUN-12 | medium | A request longer than 600 characters is cut silently: its last instructions never reach the model | fixed: at the input in `36a4f11` (longer than 2,000 characters is refused with the reason), the whole request in the prompt in `9c4b2ca`. Read again on 25 December for every other way in: an answer, a skill's instructions and values, a workflow's task, Siri and Shortcuts, a paired device and the voice refuse what is too long and say so; none of them cuts |
| RUN-13 | medium | A question asked a second time is answered "Done (saved routine)." instead of with the answer | fixed in 4d0dfbd |
| RUN-14 | low | Text typed into a focused field that shows no value is reported as "failed: nothing changed", and the model types it again | fixed in `22ded05` |
| RUN-15 | low | The same tool call or the same question can be repeated 40 times without a warning | fixed: questions in `1b2f929`, tool calls in `a86879f` |

## RUN-1. A learned routine taps a switch without looking at its state: it does the opposite and reports success

`core/jarvis-memory/src/replayer.rs:183`, high

**Scenario.** 1. The owner says "Turn on the living room light". The app shows a switch with value 0. The model taps it (0 to 1) and says done. The session is a Success and the routine is stored under these words.
2. Later the light is already on (value 1). The owner says the same words again.
3. The routine finds the switch by its fingerprint and taps it.

**What happens.** The light goes off (1 to 0). The outcome is Success "Done (saved routine).", with 0 model calls and no question. The Settings case: "Turn off Wi-Fi" said while Wi-Fi is already off asks `Turn on "Wi-Fi" in Settings, screen "Wi-Fi"`; if approved, Wi-Fi goes on and the outcome is again Success. Every false success raises `successes`, so the retirement rule (3 uses and more failures than successes) never applies. The owner cannot delete a routine: FlowStore, the FFI and the app have no function for it.

**What should happen.** A switch that is already in the wanted state is not tapped. The routine hands over to the model, or counts the step as done.

**Proposed fix.** Store the target's state in `FlowStep` (switch value, `selected`; serde default None) where recorder.rs:203 pushes the step. In `resolve_step` (replayer.rs:183, and the LongPress arm) return a Divergence when the state on screen differs from the recorded one, and also when a switch has no recorded state (old routines). The model then decides.

**Test.** Learn "Turn on the living room light" with the switch at 0, then replay with the switch at 1: no tap may be sent, and the outcome must not be "Done (saved routine).".

**Trace.** session.rs:3038-3043 (`replayer.next`, then `propose(Source::Replay)`), replayer.rs:183 (Tap only needs an element), `verify` session.rs:4990 sees a change and calls `record_success`, the replayer advances, `Next::Complete` finishes Success at session.rs:3041-3042. `FlowStep` (core/jarvis-memory/src/flow.rs:147-171) holds no state of the target. Retirement: flow.rs:207-209. Existing tests do not contradict this: PlaygroundAgentTests starts from a fresh app state, and switch_already_on.json covers only the model path. Run in a scratch copy: review_replay.rs, tests r1 (Wi-Fi) and r4 (light); the results are as described.

## RUN-2. A command that was carried out but answered too late is recorded as failed: the routine learned from it leaves that step out, and a sent message is reported as not sent

`core/jarvis-agent/src/session.rs:1274`, high

**Scenario.** 1. The owner says "Clock me in". The model taps "Clock in". XCUITest performs the tap and then waits for the app to idle. This repo's own simulator runs measured 60 s for that wait after an event (Shell/App/JarvisUITests/TreeFactProbeTests.swift:940, and Contacts' edit form in TreeFactProbe3SystemTests.swift:831).
2. The runner server gives up after 16 s and answers "act timed out after 16.0 seconds".
3. The core tells the model: `tap [3] "Clock in" -> failed: Jarvis's runner could not do it: act timed out after 16.0 seconds`.
4. The model sees that time tracking runs, taps "Back" and says done. Success.
5. The next day the owner says "Clock me in" again.

**What happens.** The stored routine is only [tap Back]. On the second day Jarvis taps Back and reports Success "Done (saved routine)." with 0 model calls; "Clock in" is never tapped.
Two variants:
- An approved Send that is answered late, followed by done, ends Failed: "Not confirmed: the last step failed (tap (3) 'Send' ...)", although the message went out. The owner will send it again.
- When the model repeats `type ... submit` after the late Return, the message goes out twice. The second question reads exactly like the first.

**What should happen.** The same treatment as a lock during a command (session.rs:2140, `unknown_result`): "it may or may not have happened, check the screen", not a failure, and nothing is learned from the session.

**Proposed fix.** In SessionDriver.swift:320-334, give a timeout, and a connection error after the command was written, its own failure kind (for example `RunnerFailure::Unknown`) instead of a plain `ok: false`. In `on_act`, before line 1269, handle that kind with `unknown_result(&pending, ...)` and `observe(AfterCommand, Decide)`. `unknown_result` already sets `lock_uncertain`, so no routine is stored. Tool timeouts (`callTool`, then `record_tool` session.rs:1288) need the same.

**Test.** A tap whose transition changes the screen but whose answer is a timeout, then a working tap, then done: `memory.flows` must stay empty. The same with done directly after the late answer: the outcome must not say "the last step failed".

**Trace.** RunnerTiming.swift:54 (16 s), RunnerServer.swift:270 (deadline), then `.error`, JarvisRunnerClient.swift:179 (`runnerFailed`), PhoneRunner.swift:169 (passes the error on), SessionDriver.swift:334 (`ok: false`), session.rs:1269-1276 (`record_failure`). The recorder never gets the step, and `update_memory` (session.rs:5277) checks only `lock_uncertain`. Its comment gives the reason that applies here too: "it may lack a step that did happen". The transport already respects this uncertainty: JarvisRunnerClient.swift:271-276 never sends a `perform` twice. No test covers a timed-out command in the core, and Known gaps does not mention it. Run with a scripted timeout, not on a phone: review_unknown_flow.rs k1; review_unknown.rs u1 and u2.

## RUN-3. `wait` counts as "something worked": after a declined purchase or a failed step the task still ends as Success, and the incomplete routine is learned

`core/jarvis-agent/src/session.rs:5159`, high

**Scenario.** 1. The owner says "buy headphones". The model opens Shop and taps "Buy now". The owner declines the question.
2. The model answers `wait`.
3. The model answers `done` "All done".

**What happens.** The outcome is Success "All done". The routine [open Shop, wait] is stored. Saying the same again gives Success "Done (saved routine)." with 0 model calls and 0 questions; nothing is bought.
The same happens after a failed tap ("failed: nothing changed on screen"), wait, done: Success. And 20 failing taps alternated with waits never reach the limit of 4 failures in a row; the run ends only at "Step budget used up (40 steps)."

**What should happen.** Blocked "Not done: the owner declined ..." and Failed "Not confirmed: the last step failed ..." (docs/ARCHITECTURE.md:537: "with no successful action since", "with nothing working since"), and giving up after 4 failed actions in a row.

**Proposed fix.** In `record_success`, clear `declined_open` and `last_failed` and call `budget.record_success()` only when the step had to change something (`pending.expect_change`) or was a tool call. That covers every step that need not change anything (commands.rs:547-557): wait, open_app of the app in front, press_home on the Home Screen, clear of an empty field.

**Test.** open_app, a declined "Buy now", wait, done must be Blocked and store no routine. A failed tap, wait, done must be Failed.

**Trace.** `verify` (session.rs:4990): for `wait`, `expect_change` is false, so the else branch calls `record_success` (5157-5168), which clears both fields. `done` then finds nothing at 3203 and 3210 and finishes Success. The tests that pin the intended rule (small_models.rs:719 and :765) only use a `done` directly after the decline or the failure. Run: review_run.rs, tests c1_wait_after_a_decline, c1_wait_after_a_failed_step (fails today, on purpose) and c1_fail_wait.

## RUN-4. A session in which the owner declined a step still teaches a routine under the same words: the next request "succeeds" without doing anything

`core/jarvis-agent/src/session.rs:5277`, high

**Scenario.** 1. The owner says "Buy the headphones". The model opens Shop and taps "Buy now". The owner declines, for example because the colour is wrong.
2. The model goes home (this works) and says done: "You declined the purchase, so I went back". The outcome is Success.
3. The owner says "Buy the headphones" again.

**What happens.** The routine [open Shop, Home] was stored. The second request opens Shop, goes home and reports Success "Done (saved routine)." with 0 model calls and 0 questions. Nothing is bought. Each run counts as a success, so the routine never retires, and the owner cannot delete it.

**What should happen.** A session with a declined step teaches nothing. The second request goes to the model, and the purchase question comes again.

**Proposed fix.** Set a session flag in `apply_decline` (session.rs:1472; it covers risk, first-use and flow declines) and check it next to `!self.lock_uncertain` at line 5277.

**Test.** Decline "Buy now", then press_home and done: `memory.flows` must be empty. The same task again must call the model.

**Trace.** `apply_decline` sets `declined_open` (session.rs:1483). The successful press_home clears it (5159). `done` ends Success (3194-3218). `update_memory` stores the recording; line 5277 only looks at `lock_uncertain` and the task's origin. This is separate from the `wait` finding: it also happens when the step after the decline really worked. Run: review_replay.rs, test r3.

## RUN-5. The stuck counter runs over the whole task: a task with three equal rounds fails after two

`core/jarvis-agent/src/session.rs:3244`, medium

**Scenario.** 1. The owner says "Add this photo to the albums Family, Travel and Summer".
2. For each album the model taps "Options" on the photo screen, chooses "Add to album", picks the album and is back on the same photo screen.
3. The third tap on "Options" is the third time that this screen and this action come together.

**What happens.** The tap is refused as "not done: repeated action". The model is told "You chose the same action on the same screen 3 times and nothing changed", which is false: every tap changed the screen. When it chooses the tap again, the task ends Failed: "Stuck: the same action kept being chosen on an unchanged screen." Only Family and Travel were added. Three rounds of open_app from the same screen end the same way.

**What should happen.** Repeating a step in a new round is allowed. The detector fires only when nothing changes; docs/MODEL-EVAL.md:40 says it "fires only on an unchanged screen".

**Proposed fix.** When a (screen, action) pair is chosen for the first time and its step changes the screen, that is progress: set the other counts in `repeats` back to 1 and `stuck_hinted` to false (in `record_success`). A loop between known screens has no new pair, so it still adds up and is caught.

**Test.** Three rounds through the same menu with a different album each time must end with all three albums added.

**Trace.** `propose` (session.rs:3239-3279) counts per (screen hash, action). `repeats` (field at 523) and `stuck_hinted` (524) are never cleared; the only decrement is in `set_aside` (2126). docs/ARCHITECTURE.md:535 ("Same screen hash + same action 3 times") does not say whether the three must be in a row. The existing tests (session_safety.rs:216 and :264) use a screen that never changes. Run with the default policy: review_stuck.rs s2; also s1 (three open_app).

## RUN-6. Text that a field formats by itself (phone number, card, date, amount) is deleted, typed again and reported as failed, although the entry is right

`core/jarvis-agent/src/typing.rs:113`, medium

**Scenario.** 1. The owner says "Enter the phone number 5551234567". The model types it into a phone field that formats while typing.
2. The field shows "(555) 123-4567".
3. The model says done.

**What happens.** The core looks twice, sends 14 Deletes, types again and records: "failed: the typed text did not arrive intact (extra characters appeared): expected "5551234567", the field shows "(555) 123-4567"; it was typed again once". The outcome is Failed "Not confirmed: the last step failed". A model that clears and types again ends "Stuck" with the field empty. With `submit`, Return is never pressed. These are mismatches too: "+49 170 1234567", "4242 4242 4242 4242", "12/27", "$25", "1,200", "24.12.2026" and an IBAN in groups of four.

**What should happen.** The step is ok when every typed character is there in order and the field only added separators, brackets or a currency sign.

**Proposed fix.** In `check_typed`, before line 113: when the typed text contains a digit, is a subsequence of the field's text, and the added characters are only spaces, brackets, hyphens, slashes, dots, commas, a plus or a currency sign, return `Match`. Keep a mismatch when a dot or comma was added right before the last two digits: "1250" shown as "12.50" is a different amount.

**Test.** A table in tests/typing.rs with the values above must give `Match`; "1250" shown as "12.50", and "12.50" shown as "1250", must stay mismatches.

**Trace.** typing.rs:81-116 (exact comparison; `classify` returns Extra). session.rs:4441 `verify_typing`: only `Match` and `Unverifiable` reach `gate_return` (4484); a mismatch goes through the correction and then `record_failure`. docs/ARCHITECTURE.md:228 names "reformatting" only as a cause of a mismatch, and Known gaps does not list it. Run: review_fields.rs f1 (whole session) and review_format.rs g1 (the table). The formatting was simulated in the test, not read from a phone.

## RUN-7. The correction of a mistyped text deletes characters the owner wrote

`core/jarvis-agent/src/typing.rs:132`, medium

**Scenario.** 1. A draft holds "Hello Anna, " with a space at the end. The model types "see you at Annas place".
2. Autocorrection turns "Annas" into "Anna's", so the check sees a stable mismatch and sends the correction (Deletes, then the text again).

**What happens.** The core never sees the draft's last space, because compaction trims it. It therefore counts 24 appended characters although 23 were added, and deletes the owner's space as well. The field then holds "Hello Anna,see you at Anna's place".
It is worse with emoji. iOS removes a composed emoji with one Delete, but the core counts its code points. The draft "Dinner at 7, table for 2. " plus a family emoji (5 code points) and " teh" becomes "Dinner at 7, table fo" followed by the emoji and " the".

**What should happen.** Exactly the appended text is deleted (docs/ARCHITECTURE.md:121). When the count is not certain, nothing is deleted.

**Proposed fix.** In `correction_deletes`, return None (no correction, the model is told what the field shows) in two cases: when `rest` starts with whitespace that the typed text does not start with, and when it contains U+200D, U+FE0F, a skin tone, a regional indicator or a combining mark. Counting whole grapheme clusters and leaving out that whitespace is the fuller fix.

**Test.** Both drafts above with an autocorrected word: the draft must be unchanged at the start of the field afterwards.

**Trace.** core/jarvis-observe/src/compact.rs:129 (`clean` collapses and trims whitespace in values). typing.rs:123-134 (`rest.chars().count()`). session.rs:4523-4553 sends that many Deletes and types again. Run: review_space.rs h1 (plain text) and review_format.rs g2 (24 instead of 22 Deletes, and 10 instead of 5). That one Delete removes a whole composed emoji is simulated in the test.

## RUN-8. When pressing Return fails after the typing, the model is not told that the text is already in the field; repeating the step sends the text twice in one message

`core/jarvis-agent/src/session.rs:1274`, medium

**Scenario.** 1. The owner says "Tell Mom: On my way". The model answers `type` "On my way" with submit. The text is typed.
2. The runner refuses Return: "no software keyboard and no focused element in "Messages"; tap a text field first".
3. The model does the step again.

**What happens.** The history says only `type [2] "Message" "On my way" +return -> failed: no software keyboard ...`. The second typing is appended to the first. The check accepts it, because old text plus typed text is a match. Return is pressed and "On my wayOn my way" is sent. The second question does show the doubled text, but the outcome is Success "Sent".

**What should happen.** The message that the other reasons already give (`RESULT_RETURN_HELD`, `RESULT_RETURN_LOCKED`, `RESULT_RETURN_STALE`): the text was typed, Return was not pressed, check the screen.

**Proposed fix.** In `on_act`, at line 1274: when `pending.stage == Stage::Return`, write "not done: the text was typed, but Return was not pressed: {error}". For a timeout, write that it may have been pressed.

**Test.** `type ... submit` whose Return answers with an ordinary error: the next prompt must say that the text was typed.

**Trace.** session.rs:1269-1276 uses one message for every stage. prompt.rs:213, 221 and 271 hold the texts for the other causes. The refusal comes from XCUITestPhoneRunner.swift `typingRefusal`, which checks again before every key. No existing test fails a Return with an ordinary error. Run: review_unknown.rs u3.

## RUN-9. Return alone can never be pressed: `type` with an empty text and submit is always refused

`core/jarvis-agent/src/session.rs:3630`, medium

**Scenario.** 1. A search field already holds "lamps": the owner typed it, or Jarvis typed it and held Return back.
2. The model answers {"action":"type","element":2,"text":"","submit":true}. The parser and the validator allow this form.

**What happens.** "failed: not allowed: text is empty". Nothing is sent, and each try counts as a failed step. The search can only be started by clearing the field and typing it all again. This is also the natural next step after the core's own message "the text was typed ... Return was not pressed".

**What should happen.** Return is pressed in that field, after the gate has judged it.

**Proposed fix.** Split a `type ... submit` into its two parts only when the text is not empty (add `if !text.is_empty()` to the match arm above line 3630). The empty one then stays `Stage::Whole`: `plan` already gives [Tap if not focused, PressKey Return], and the gate sees `submit: true`.

**Test.** A field that holds text, then `type ""` with submit true: exactly one PressKey Return is sent (plus a focusing tap when the field is not focused), and the gate is asked with submit true.

**Trace.** session.rs:3618-3635: for an empty text `egress_is_owners` is true, so the typing part is gated with `submit: false`. validate.rs:262-265 then returns `EmptyText`, although its rule is "non-empty unless only pressing Return". commands.rs `plan` handles the empty text correctly but is never reached. Run: review_type.rs t1 (focused field) and t2 (unfocused field).

## RUN-10. A text longer than about 230 tokens can never be typed: the reply is cut at 256 tokens and the model is told that its thought was too long

`core/jarvis-agent/src/session.rs:1173`, medium

**Scenario.** 1. The owner says "Write Tom a long email that explains the plan".
2. The model puts the whole email, about 200 words, into one `type` action.
3. The runtime stops at `max_tokens` = 256, before the JSON object closes.

**What happens.** The model reads "Your last reply was cut off ... Reply again with a much shorter thought (at most 12 words)", and then twice "Reply with exactly one JSON object". It sends the same long text again. After 4 model calls the task ends Failed: "The model's reply could not be understood: the reply was cut off before the JSON object closed." Nothing is typed. Neither the system prompt nor the notes say that a long text can be typed in parts, while `type` itself allows 2,000 characters.

**What should happen.** The model learns the real reason and the way out: type the text in parts, each `type` appends to the field.

**Proposed fix.** In the Truncated branch (session.rs:1173): when the cut reply is a `type` whose text had begun, use a note such as "The text was too long for one reply. Type at most 400 characters now and the rest with the next type action." Add the same rule as one line to `system_prompt`.

**Test.** A cut `type` reply must give a note that names the text, not the thought. A script that then types two parts must finish with both parts in the field.

**Trace.** prompt.rs:20-28 (the cap was measured on 16 tasks with complete replies of at most 91 tokens). session.rs:3166 (`max_tokens`). session.rs:1173-1199 (one note about the thought, two generic ones, then Failed). prompt.rs:92-98 (the note's text). Run: review_cut.rs n1; the cut was simulated at 1,024 characters.

## RUN-11. `clear` reports "ok" while text is left in the field, so the new text is added to the old one

`core/jarvis-agent/src/commands.rs:210`, medium

**Scenario.** 1. A note holds 148 characters. The owner says "Replace the note with: Meeting cancelled".
2. The model answers clear, then type "Meeting cancelled", then done.

**What happens.** `clear` sends 64 Deletes and is recorded as `ok; changed: ... "Dear team, the meeting is moved..." -> "Dear team, the meeting is moved..."`. Both quotes look the same, because the change is at the end of the text. The typing is ok and the outcome is Success, but the field holds the first 84 characters of the old note, directly followed by "Meeting cancelled".
A note of 500 characters cannot be cleared at all: five clears remove 320 characters, and the sixth ends the task as "Stuck" with 180 left.

**What should happen.** A clear that leaves text says so. Repeating it is not "stuck" while the text gets shorter.

**Proposed fix.** In `verify` (session.rs:4990): after `Action::Clear`, when the target field (by fingerprint) still has a value, record a failed step "only part of the text was deleted, N characters are left", or send further Deletes in bounded rounds before the result is recorded. Leave `clear` out of `repeat_key` while the value shrinks.

**Test.** clear on a field with 148 characters: either the field is empty afterwards, or the history line says that text is left.

**Trace.** commands.rs:200-217 (at most `MAX_CLEAR_DELETES` = 64). session.rs:5001-5018 (any change of the screen is "ok"). session.rs:378 `repeat_key` counts clear, and `repeat_check` ends the sixth. ARCHITECTURE.md mentions the 64 characters only for the typed-text correction. Run: review_type.rs t3 and review_fields.rs f3.

## RUN-12. A request longer than 600 characters is cut silently: its last instructions never reach the model

`core/jarvis-agent/src/prompt.rs:409`, medium

**Scenario.** 1. The owner pastes a request of 1,198 characters into the app: "Send Mom this message: ... Do not send it to Dad, and ask me before you send it."
2. The session starts.

**What happens.** Every prompt holds only the first 599 characters and an ellipsis. Neither the model nor the owner is told. The message would be typed without its second half, and the last two instructions are missing. The approval questions still apply. A paired device may send up to 2,000 characters, which are accepted and then cut the same way.

**What should happen.** The whole request reaches the model, or the task is refused at the start with a clear reason.

**Proposed fix.** Raise `MAX_TASK_CHARS` (prompt.rs:34) to the remote hub's limit of 2,000. In `on_idle` (session.rs:1088) finish Failed with "This request is too long (N characters, the limit is 2,000)" when the task is longer.

**Test.** A task of 1,198 characters: the first prompt must contain its last sentence. A task over the limit must end before the first look, with a summary that names the limit.

**Trace.** prompt.rs:34 and 407-410 (`neutralize_user_text(parts.task, MAX_TASK_CHARS)`). core/jarvis-safety/src/sanitize.rs:191-207 (cuts and adds the ellipsis). Shell/App/Jarvis/Views/AskView.swift:155 has no limit. core/jarvis-remote/src/hub.rs:121 and 2315 accept 2,000. ARCHITECTURE.md does not mention the cut. Run: review_long.rs l1.

## RUN-13. A question asked a second time is answered "Done (saved routine)." instead of with the answer

`core/jarvis-agent/src/session.rs:3042`, medium

**Scenario.** 1. The owner asks "What will the weather be tomorrow?". The model opens Weather and says done: "Rain, 12 degrees". The routine [open Weather] is stored.
2. The next day the owner asks the same.

**What happens.** Weather opens and the outcome is Success "Done (saved routine)." with 0 model calls. There is no answer.

**What should happen.** The answer, read from the screen as it is now.

**Proposed fix.** At `Next::Complete`, when the task is a question (it ends with "?" or starts with a question word), drop the replay and let the model decide, so it can read the screen and answer. Alternatively, do not learn a routine from such tasks.

**Test.** Learn from "What will the weather be tomorrow?", ask it again: the second run must call the model, and its summary must be the model's answer.

**Trace.** session.rs:3041-3042 finishes with a fixed summary. `Flow` stores only steps, so the answer of the first run is not marked as the point of the task. Run: review_replay.rs r2.

## RUN-14. Text typed into a focused field that shows no value is reported as "failed: nothing changed", and the model types it again

`core/jarvis-agent/src/session.rs:4490`, low

**Scenario.** 1. A document editor is open. Its text view has the focus, the keyboard is up, and accessibility reports no value for it.
2. The model types "Milk, eggs". The text arrives, but the element list looks the same as before.

**What happens.** The step is recorded as "failed: nothing changed on screen". The model types again, and the document holds "Milk, eggsMilk, eggs". The outcome is Failed.

**What should happen.** docs/ARCHITECTURE.md:121 says that a field without a value "cannot be checked and is skipped", and typing.rs warns that "retyping on a guess could double the text".

**Proposed fix.** At line 4490: when the verdict is `Unverifiable` and the stage is not `Typing`, call `record_success` with a result such as "ok; typed, but this field does not show its text, so it could not be checked", instead of going on to `verify`.

**Test.** `type` into a focused text view without a value: the history line must not say "failed".

**Trace.** session.rs:4484-4491 hands `Unverifiable` to `verify` without a check. There `diff` finds no change and `settles` is false for `type`, so 5001-5007 records RESULT_NO_CHANGE as a failure. With `submit` this does not happen (the Return part follows). Run: review_fields.rs f2.

## RUN-15. The same tool call or the same question can be repeated 40 times without a warning

`core/jarvis-agent/src/session.rs:3240`, low

**Scenario.** 1. A small model answers `call_tool` with the same name and arguments after every "ok: added", or `ask_user` "Which contact do you mean?" after every answer.

**What happens.** 40 identical tool calls, or 40 identical questions to the owner, until "Step budget used up (40 steps)." The model gets no note about the repetition. At this commit the app registers only a clock tool, so real harm starts with the first tool that writes something; the native tools are being built now.

**What should happen.** The same handling as for repeated taps: a note after 3, a last warning after 5, then stop.

**Proposed fix.** Add `CallTool` (name and arguments) and `AskUser` (question) to `repeat_key` (session.rs:378), and count them in `record_tool` and `record_answer`, because `count_repeat` runs only in `verify`.

**Test.** The same `call_tool` proposed 10 times: the tool may run at most 5 times, and the outcome must be "Stuck".

**Trace.** session.rs:3240 counts only UI actions and `look`. `repeat_key` returns None for everything else. `count_repeat` (5095) is called only from `verify`, which neither tools nor questions reach. Registered tools: JarvisCoordinator.swift:219. Run: review_fields.rs f4 (40 calls) and review_format.rs g3 (40 questions).

## Suspicions that turned out to be handled

- Cancel is honoured in every state, also while the phone is locked; a finished session keeps returning the same outcome.
- Locked time is not charged to the time budget; each wait for an unlock is bounded (30 minutes) and then ends as Interrupted.
- A first command refused because the phone is locked gives the step and its stuck count back.
- One late reply is absorbed while the phone is locked; an approval is never carried across a lock, a decline is honoured.
- A lock during a screenshot look costs one step: the history says "screenshot taken", but the model may look again.
- Steps given back after a stale screen or a moved focus are bounded (MAX_REPLANS), and so are the extra looks of the stale-screen guard.
- A failed or declined step of a routine ends the replay, so "Done (saved routine)." does not follow it.
- Parse retries, model errors and unreadable screens are all bounded and end with a clear reason.
- `done` on the last allowed step still counts as done.
- A loop between two known screens is caught by the stuck counter; the fix proposed for that counter keeps this.
- Waiting 8 times on an unchanged screen gives a hint and then stops.
- A question to the owner, a tool call or a tap_point makes a recording unusable as a routine, so none is stored.
- A clock that jumps back buys no extra time in the budget.
- The driver has a limit of 2,000 effects and refuses contradictory lock answers.
- A Return that does nothing is recorded as ok, but the same line shows "field now ...", and the prompt says that Return does not send in a message field.
- Answers in the final summary reach the owner: phone numbers, order and tracking numbers, codes, amounts and links stay whole; only an IBAN and a password were hidden, by the redaction rule.
- A long answer is cut at 300 characters, with an ellipsis that shows it.
- The runner connection never sends a command twice by itself; the duplicate in the late-answer finding comes from the model being told "failed".
