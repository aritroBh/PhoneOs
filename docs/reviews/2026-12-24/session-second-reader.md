# The run itself: second reader, 2026-12-24

Somebody who did not write `session.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `session.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| RUN-16 | high | Any step that worked but was recorded as failed is missing from the learned routine, without any runner error; the next day the routine says Success and leaves the step out | fixed in 4d0dfbd |
| RUN-17 | high | A routine learned from a skill still runs after the owner edited the skill: it does what the old text said | fixed in 4d0dfbd |
| RUN-18 | high | A routine depends on the starting value: a stepper pressed twice from 1 gives 5 from 3, a search is typed behind the old word | fixed in 4d0dfbd |
| RUN-19 | high | A decline during a replay replaces the good routine with the declined one | fixed in 4d0dfbd |
| RUN-20 | medium | The owner cannot get rid of a wrong routine: Stop during a replay does not count against it and nothing deletes it | fixed in 4d0dfbd8 (Stop counts) and e5330e5c (the owner sees and forgets them: `RoutineListTests`) |
| RUN-21 | medium | A routine whose last tap leads to an error message still reports success | fixed in 4d0dfbd |
| RUN-22 | medium | The time the owner needs to answer uses up the task's 10 minutes: a purchase is carried out and then reported as failed | fixed in `da2b4cd` |
| RUN-23 | medium | Long final answers fail or are cut at 300 characters | fixed: the note names what was too long since `21febef`; up to 2,000 characters, and an answer cut off twice is given as far as it came, in `378f4496`; a workflow's condition on such an answer in `39842999` |
| RUN-24 | medium | Two more silent cuts of the owner's words: answers after 300 characters, skill instructions after 24 lines | fixed in `9c4b2ca` |
| RUN-25 | medium | A harmless tool call after a decline turns the result into Success | fixed in `da2b4cd` (a tool that declares no risk counts as reading) |
| RUN-26 | medium | `clear` of a short text with blank lines leaves characters and reports ok | fixed in `22ded05` |
| RUN-27 | medium | In a text view with several lines `type` writes into the middle and `clear` keeps the last line, both reported as ok (rests on where iOS puts the caret) | fixed in `22ded05` |
| RUN-28 | low | A typed text with two spaces in a row never matches, and its correction sends one Delete too few | fixed in `22ded05` |
| RUN-29 | low | A number typed into a row of one-character boxes is reported as failed although every box is filled | fixed in `22ded05` |

**RUN-16.** HIGH. core/jarvis-agent/src/session.rs:5185 and :5277. Any step that worked but was recorded as failed is missing from the learned routine; no runner error is needed. Run A: "Clock me in": open_app, tap "Clock in" (the app shows the effect only after the two looks, 0.8 s apart, so "failed: nothing changed on screen"), wait (now "Working since 9:00"), done. Stored routine: [open app, wait]. Next day: Success "Done (saved routine).", 0 model calls, "Clock in" never tapped. Run B: "Log 1200 calories": the field shows "1,200", the typing is recorded as failed, "Log entry" works. Stored routine: [tap Log entry]. Next day an empty entry is logged, Success, no question. Fix: the shared "recording is incomplete" flag, set whenever a command was sent and its step did not end as a success, checked at 5277.

**RUN-17.** HIGH. core/jarvis-agent/src/session.rs:1093. A routine is looked up by the task's words only, also when a skill runs. Run: the skill "evening light" says "Turn on the ceiling lamp only" and a routine is learned. The owner edits it to "Turn on the reading lamp. Never the ceiling lamp." The same phrase still taps the ceiling lamp and leaves the reading lamp off: Success, 0 model calls. Nothing removes routines when a skill is edited. Fix: store the skill id and a hash of its instructions and arguments with the routine, and do not replay when they differ.

**RUN-18.** HIGH. core/jarvis-memory/src/replayer.rs:183 and :195. Routines depend on the starting value in ways that finding 1's fix does not catch. Stepper run: "Set the guests to three" learned from 1 with two taps on "Increment"; replayed from 3 it gives 5, "Done (saved routine).", 0 model calls. Text run: "Search the shop for chairs" while the search field still holds "lamps" searches for "lampschairs", Success (the question showed the text). Fix: diverge when the field of a recorded `type` holds text it did not hold when recorded; do not replay repeated taps on the same control without comparing the values shown beside it.

**RUN-19.** HIGH. core/jarvis-agent/src/session.rs:5277 with core/jarvis-memory/src/store.rs:147. A decline during a replay replaces a good routine. Run: the good routine [open Shop, Add to cart, Buy now] is replayed, the owner declines "Buy now" once, the model goes home and says done. The new recording [open Shop, Add to cart, Home] is not longer, so it replaces the good one. The third "Buy the headphones" adds to the cart, goes home and reports Success with 0 questions. The flag from finding 4 fixes it if it also stops this replacement.

**RUN-20.** MEDIUM. core/jarvis-agent/src/session.rs:5246-5250. The owner cannot get rid of a wrong routine. Trace only: a stopped task is neither `success` nor `failed`, so pressing Stop during a wrong replay never counts against it; a replay that completes counts as a success; a new recording is only stored after a divergence; there is no delete function in the core, the FFI or the app. The same words run the wrong routine for good. Fix: count Stop during a replay as a failure of that routine, and add "Forget" to the learned flows in Activity.

**RUN-21.** MEDIUM. core/jarvis-agent/src/session.rs:3041. A routine whose last tap leads to an error message still reports success. Run: "Turn all lights off" replayed while the hub is offline ends on the alert "No connection to the hub. The lights were not changed." with Success "Done (saved routine).", 0 model calls. Fix: store `screen_signature` of the end screen when learning, and at `Next::Complete` hand over to the model when it differs or an alert is in front.

**RUN-22.** MEDIUM. core/jarvis-agent/src/session.rs:980-985. The time the owner needs to answer uses up the task's 10 minutes. Run with the default policy: a "yes" after 590 s carries out the purchase, then the task ends Failed "Time budget used up.", so the owner may buy again; a "yes" after 599 s does nothing and ends the same way. The driver waits up to 600 s for the answer (DriverConfiguration.swift:74), and answers in one task add up. Fix: `budget.skip(now)` while waiting for a confirmation or an answer, as already done for a locked phone (line 971).

**RUN-23.** MEDIUM. core/jarvis-agent/src/session.rs:1173 and :5226. Long final answers fail or are cut. Run: "What appointments do I have this week?" with a `done` summary longer than 256 tokens: the model is told to shorten its thought, and after 4 model calls the task ends Failed "The model's reply could not be understood". An answer that fits the reply but is longer than 300 characters is cut with an ellipsis by `finish`, and the rest is lost. Fix: name the summary in the cut-off note, state a length in the system prompt, and raise the 300 limit for the final answer.

**RUN-24.** MEDIUM. core/jarvis-agent/src/session.rs:1532 and core/jarvis-agent/src/prompt.rs:324. Two more silent cuts of the owner's words, like finding 12. Run: an answer of 599 characters to `ask_user` reaches the model as 300; the last sentence "do not mention the price" is missing (QuestionSheet has no limit). Run: skill instructions of 503 characters in 31 lines reach the model as 24 lines; the last rule "Never pay with the company card" is missing and nobody is told (the store accepts 2,000 characters and any number of lines). Fix: allow 2,000 characters for an answer; for a skill, join lines or refuse at saving instead of dropping lines.

**RUN-25.** MEDIUM. core/jarvis-agent/src/session.rs:1302. A harmless tool call after a decline turns the result into Success. Run: "Buy now" declined, `call_tool` clock answers, done "The headphones are bought": outcome Success instead of Blocked. The fix proposed for finding 3 keeps this open. Fix: a tool that only reads must not clear `declined_open`.

**RUN-26.** MEDIUM. core/jarvis-agent/src/commands.rs:200-217 with core/jarvis-observe/src/compact.rs:129. `clear` of a short text with blank lines leaves characters. Run: "Buy milk / blank line / Call Tom / blank line / Pay rent" has 28 characters, the collapsed value has 26, so 26 Deletes leave "Bu"; reported ok, then "BuMeeting cancelled" with Success. Fix: after `clear`, check that the field is empty instead of trusting the count.

**RUN-27.** MEDIUM, plausible (rests on iOS placing the caret where the tap lands). core/jarvis-agent/src/commands.rs:176-217. In a text view with several lines `type` taps the centre and `clear` taps the right edge at half height, which is the end of the text only for one line. Run with a simulated caret: "Add eggs to the note" writes "and eggs" into the third of five lines, and `inserted` (typing.rs) accepts it as ok. `clear` of a three-line note keeps the last line, reports ok, and the note ends as "Meeting cancelled / Pay rent", Success. Fix: tap near the bottom right of a text view, tell the model when text was inserted before existing text, and check that `clear` left nothing.

**RUN-28.** LOW. core/jarvis-agent/src/typing.rs:113 and :132. A typed text with two spaces in a row never matches, because the field's value is read with whitespace collapsed; the correction then sends one Delete too few. Run: "I am late.  Start without me." ends as "II am late.  Start without me.", Failed. Fix: collapse whitespace on both sides before comparing, and do not correct when the typed text contains such a run.

**RUN-29.** LOW. core/jarvis-agent/src/typing.rs:113. A number typed into a row of one-character boxes is reported as failed although every box is filled. Run: "482913" into six boxes: "failed: ... the end is missing", and `done` ends Failed "Not confirmed". No Deletes are sent, because the focus moved. Fix: when the field shows only the first character and the next inputs of the same group hold the following ones, accept it.

## The findings in `session.md`

**RUN-1. A learned routine taps a switch without looking at its state: it does the opposite and reports success** confirmed, high.

Traced and ran it (r1, r4). With the light already on, the second request sends the tap, the switch goes to "0", and the outcome is Success "Done (saved routine)." with 0 model calls and 0 questions. In the Wi-Fi case the owner is asked to turn Wi-Fi on although he asked for off. I looked for a guard and found none: replayer.rs:183 only needs an element, the fingerprint holds neither value nor `selected`, and `verify` only checks that something changed. PlaygroundAgentTests relaunches the app before the second run, so it does not contradict this. There is no way out for the owner: store.rs, the FFI and the app have no function that removes a routine.

Fix: As proposed: store the target's state in `FlowStep` (serde default None) and diverge in the Tap and LongPress arms when it differs, or when a switch has no recorded state. Do it for every non-text control that reports a value or `selected` (checkbox buttons, sliders, pickers), not only switches. This does not cover steppers or fields that already hold text (see `missed`). Also give the owner a way to delete a routine.

**RUN-2. A command that was carried out but answered too late is recorded as failed: the routine learned from it leaves that step out, and a sent message is reported as not sent** confirmed, high.

Ran k1, u1 and u2. The stored routine is only [tap Back], and the next day ends Success with "Clock in" never tapped. A Send that went out ends Failed "Not confirmed: the last step failed". A repeated `type ... submit` sends the message twice. My own run with a late TypeText: the draft holds the text twice, and the outcome is Success with no question. Swift side traced: `deadlined` answers after 16 s while the synchronous XCUITest call keeps running, the client reports `runnerFailed`, SessionDriver sends `ok: false`, and session.rs:1269-1276 records a failure. That the app can block that long is measured in this repo on the simulator only (60 s idle waits), not on a phone.

Fix: As proposed: a separate failure kind for a timeout, and for a connection error after the command was written, handled before line 1269 with `unknown_result` and a new look; the same for tool timeouts. Additions: (1) call `budget.record_failure()` there too, without setting `last_failed`; otherwise a hung runner uses 16 s for each of up to 40 steps. (2) For `Stage::Return` say that the text was typed and Return may have been pressed. (3) The runner's `perform` should refuse a command whose task was already cancelled; today it never checks, so a command that timed out before it started can still run later.

**RUN-3. `wait` counts as "something worked": after a declined purchase or a failed step the task still ends as Success, and the incomplete routine is learned** confirmed, high.

Ran the c1 tests. Decline, wait, done gives Success "All done" and stores [open Shop, wait]; the second request ends Success with 0 questions and nothing bought. Failed tap, wait, done also gives Success. 20 failing taps alternated with waits end only at the 40-step limit. `verify` takes the else branch because `expect_change` is false, and `record_success` (5157-5168) clears both marks and the failure count. The tests in small_models.rs only cover a `done` directly after the decline or failure. `look` does not have the problem (I ran it: still Blocked).

Fix: In `record_success`, clear `declined_open` and `last_failed` and reset the failure count only when `pending.expect_change` is true. Do not add the proposed exception "or was a tool call" for `declined_open`: I ran decline, clock tool, done, and it ends Success "The headphones are bought". A tool call may reset the failure count, but only a tool that writes something may clear the decline.

**RUN-4. A session in which the owner declined a step still teaches a routine under the same words: the next request "succeeds" without doing anything** confirmed, high.

Ran r3: the routine [open Shop, Home] is stored, and the second "Buy the headphones" ends Success with 0 model calls and 0 questions; nothing is bought. The filter at session.rs:5277 checks only `lock_uncertain` and the task's origin. The same path also destroys a good routine (see `missed`).

Fix: As proposed: a session flag set in `apply_decline` and checked at 5277. Better as one shared flag "the recording is incomplete", set by a decline, by an unknown result, and by every sent command that was recorded as failed. That closes the learning half of findings 2, 3 and 4 and the first entry in `missed` in one place.

**RUN-5. The stuck counter runs over the whole task: a task with three equal rounds fails after two** confirmed, medium.

Ran s2 and s1. Only Family and Travel are added, then Failed "Stuck"; the model is told "nothing changed" although every tap changed the screen. Three rounds of open_app end the same way. `repeats` and `stuck_hinted` are never cleared (3239-3279). ARCHITECTURE:535 leaves open whether the three must be in a row; MODEL-EVAL.md:40 says the detector fires only on an unchanged screen. The existing tests use a screen that never changes.

Fix: As proposed: the first use of a (screen, action) pair whose step changed the screen resets the other counts to 1 and `stuck_hinted` to false. Limit it, though: on a screen with live text (a clock, a counter) every pair is new, so a loop that passes through such a screen would never be caught. Key the "new" test on the layout instead of the full hash, or allow only a fixed number of resets.

**RUN-6. Text that a field formats by itself (phone number, card, date, amount) is deleted, typed again and reported as failed, although the entry is right** confirmed, medium.

Ran f1 and g1. The core sends 14 Deletes, types again and ends Failed "Not confirmed"; all nine formats in the table are mismatches. `check_typed` compares exactly after `norm`, which keeps separators. The formatting itself is simulated. The consequence is worse than reported: the failed typing is also missing from the learned routine (first entry in `missed`).

Fix: Compare both sides with spaces, brackets, hyphens, slashes, dots, commas, plus and currency signs removed, and only when what remains of the typed text is mostly digits. The proposed subsequence test misses a typed "555-123-4567" that is shown as "(555) 123-4567". Keep a mismatch when the decimal part differs, in both directions ("1250" and "12.50").

**RUN-7. The correction of a mistyped text deletes characters the owner wrote** confirmed, medium.

Ran h1 and g2. "Hello Anna, " becomes "Hello Anna,see you at Anna's place". With a composed emoji 24 Deletes are sent instead of 22, or 10 instead of 5, and the draft loses its last characters. Cause: compact.rs:129 trims and collapses the value, and `correction_deletes` counts code points of that value. The space case follows from the code alone. The emoji case rests on iOS removing a composed emoji with one Delete. The focus check before the correction (session.rs:4523) works, but does not help here.

Fix: As proposed: `correction_deletes` returns None when the rest starts with whitespace that the typed text does not start with, or when it contains a joiner, variation selector, skin tone, regional indicator or combining mark. Also return None when the typed text contains two whitespace characters in a row, because compaction hides one of them.

**RUN-8. When pressing Return fails after the typing, the model is not told that the text is already in the field; repeating the step sends the text twice in one message** confirmed, medium.

Ran u3, plus my own run with the retry a model would naturally try. After the refused Return the model asks for Return alone (refused, finding 9), then repeats the step, and "On my wayOn my way" is sent with outcome Success "Sent". The second question does show the doubled text. `runner_stale` has the right message for `Stage::Return`; the plain error branch at 1269-1276 uses one message for every stage.

Fix: As proposed: for `Stage::Return` write "not done: the text was typed, but Return was not pressed: ..."; for a timeout write that it may have been pressed. Fix it together with finding 9, otherwise the message suggests a step that is refused.

**RUN-9. Return alone can never be pressed: `type` with an empty text and submit is always refused** confirmed, medium.

Ran t1 and t2: "failed: not allowed: text is empty", nothing is sent. I then tried the proposed fix in a scratch copy. It works in an ordinary field, focused or not, but has two gaps. (1) When the focusing tap puts the focus into another field, Return goes out without a look (acts: Tap, Return), because `types_after_focus_tap` (5357-5372) names only TypeText and Delete. (2) In Spotlight with a denied app among the results the owner gets a useless question; `recheck_approved` (2026-2033) then refuses, and the model reads "the screen changed", which is not the reason. The denied app was not opened.

Fix: Do not leave it as `Stage::Whole`. For a focused field go straight to `gate_return` (Stage::Return), which already checks denied search results before asking. For an unfocused field: tap, check the focus as for typing, then `gate_return`. If the proposed one-line fix is kept, add `PressKey Return` to `types_after_focus_tap` and check `denied_search_result` before the question. Also useful: when the field already holds exactly the text Jarvis typed and Return was held back, treat the same `type ... submit` as Return only.

**RUN-10. A text longer than about 230 tokens can never be typed: the reply is cut at 256 tokens and the model is told that its thought was too long** confirmed, medium.

Ran n1: 4 model calls, nothing typed, Failed "The model's reply could not be understood: the reply was cut off before the JSON object closed." The note (prompt.rs:92-98) speaks only of the thought, and the system prompt says nothing about length. The same cut hits long final answers, which is probably the more common case (see `missed`).

Fix: As proposed, but let the note name the field that was open when the reply was cut: `text` (type at most 400 characters now, the rest with the next type action), `summary` or `question` (say it shorter), otherwise the thought. Add one line on length to the system prompt; it must stay under its 700-token test.

**RUN-11. `clear` reports "ok" while text is left in the field, so the new text is added to the old one** confirmed, medium.

Ran t3: outcome Success, the field holds 84 characters of the old note directly followed by "Meeting cancelled". Ran f3: 500 characters end as "Stuck" with 180 left. commands.rs sends at most 64 Deletes, and `verify` takes any change as ok. Nothing checks that the field is empty.

Fix: As proposed: after `Clear`, a value that is left (and is not the placeholder) is a failed step "only part of the text was deleted, N characters are left", or send more Deletes in bounded rounds; do not count it as stuck while the text shrinks. Judge by whether the field is empty, never by the expected count, because the counted value has its line breaks collapsed (see `missed`).

**RUN-12. A request longer than 600 characters is cut silently: its last instructions never reach the model** confirmed, medium.

Ran l1: a request of 1,198 characters ends in the prompt with an ellipsis, its last sentence is missing, and no notice is given. I checked the three limits: prompt.rs:34 cuts at 600, the hub (hub.rs:121) accepts 2,000, and the composer in AskView.swift has no limit. The approval questions still apply, so a send is not silent, but an instruction such as "do not send it to Dad" is lost.

Fix: As proposed: raise the limit to 2,000, and end a longer request before the first look with a message that names the limit. Check that task and skill guidance together still fit the smallest context window in use.

**RUN-13. A question asked a second time is answered "Done (saved routine)." instead of with the answer** confirmed, medium.

Ran r2: the second run opens Weather and ends "Done (saved routine)." with 0 model calls and no answer. session.rs:3041-3043 has a fixed summary, and nothing marks a task whose result is an answer.

Fix: Recognising questions by "?" or a question word is too narrow ("Tell me ...", "Check ...", "Read ..."). Hand over to the model at `Next::Complete` whenever the routine only navigated (open app, scroll, wait, home, taps that only changed the view), so it can read the screen and answer. That still saves the calls for the way there.

**RUN-14. Text typed into a focused field that shows no value is reported as "failed: nothing changed", and the model types it again** confirmed, low.

Ran f2: the document holds "Milk, eggsMilk, eggs" and the outcome is Failed. `Unverifiable` falls through to `verify` at 4490, which sees no change and records a failure, against ARCHITECTURE:121 and the module text of typing.rs. It needs an app whose text view reports no value, so it is rare.

Fix: As proposed: for `Unverifiable` with a stage other than `Typing`, record "ok; typed, but this field does not show its text, so it could not be checked". Only when the field was found on the screen, and keep `count_repeat` so that repeated typing is still noticed.

**RUN-15. The same tool call or the same question can be repeated 40 times without a warning** confirmed, low.

Ran f4 and g3: 40 identical calls and 40 identical questions, each ending with "Step budget used up (40 steps)." `repeat_key` returns None for both, and `count_repeat` is called only from `verify`, which neither reaches. Low today because only a clock tool is registered; it rises with the first tool that writes something.

Fix: As proposed: `repeat_key` for `CallTool` (name and arguments) and `AskUser` (question), counted in `record_tool` and `record_answer`.
