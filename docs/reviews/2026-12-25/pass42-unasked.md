# Safety gate, pass 42 C: what happens without a question, twice, or on a yes for something else

One reviewer attacked the gate on commit `bf535a1a`; the line numbers are of that state. Every finding is shown by a test in `pass42-unasked-tests.rs` (a real `Session` on a virtual clock, against a phone that keeps its own book of what really happened), or traced completely where it lies in Swift, which could not be run here. **First version: the review goes on, more follows.**

"The question is off" means that the owner has switched off the question before messages ("How careful", `JarvisSettings.relaxedCategories`). Times of the tests: a look 0.6 s, a command 1 s, a reply of the model 2 s.

| Id | Severity | Finding | State |
|---|---|---|---|
| P42C-1 | medium | A message sent with Return that shows no effect at once is forgotten: Jarvis says that nothing was sent, tells the model to tap Send, and the same message goes out a second time, without a question when that question is off, else with a question that does not mention the first | reported |
| P42C-2 | medium | When the runner does not answer and anything else on the page changes (somebody writes, a clock), a sent message counts as "seems done" and is forgotten: sending it again is not asked, or asked without a word about the first | reported |
| P42C-3 | medium | A tap that may have landed is reported as "refused by the lock" when the phone is locked right after it, so the message goes out again after the unlock | reported |
| P42C-4 | medium | Jarvis tells two messages in one app apart by the app alone: the question about Bob's says that it may already have been sent, and a yes to Bob's makes Jarvis forget that Mom's may have gone out | reported |
| P42C-5 | low | The first Return in a field that does not show its text is asked as if it had been pressed before | reported |
| P42C-6 | low | After the owner's no to a message, a tap on "Back" is enough for "I told Mom and Bob" to end as a success | reported |

## P42C-1. A sent Return is forgotten, and Jarvis advises to send again

**Scenario.** "Tell Mom: On my way." Jarvis types the text and presses Return. The message leaves. The app keeps the text in its field until its server has answered, and shows nothing else. Two looks later Jarvis tells the model: "pressing Return changed nothing, so nothing was sent. Do not type it again; tap the send or search button". The model taps Send. Jarvis looks once more, sees no change, and sends. Mom gets the message twice.

- The question is off: no question at all, although `ARCHITECTURE.md` (*An effect that shows late*) promises that "a step of a risk category is asked whatever the policy says".
- The question is on: the owner is asked `Tap "Send" in Messages. Sends: Message: "On my way".` Nothing says that Return was pressed before.
- If the model stops instead, the owner reads "Not confirmed: the last step failed (... so nothing was sent)", which is false, and sends it by hand.

How slow the app has to be: 6 s when the model answers in 2 s, 9 s at 5 s, 15 s at 11 s. The same with Send pressed twice is caught (control test).

**Trace.** `tried` (`core/jarvis-agent/src/session.rs:7487`) gives a Return no key ("recognised by its risk alone"). `record_unseen` (7270) stores it as `Silence::Unseen`, and for those `tried_before` compares keys only (`evidence.rs:403`), so a Return never matches anything, not even the same Return. `asked_as_tried` (session.rs:1160) and the note in `risk_question` (3878) both find nothing. The fresh look of `act_on_reply` does come (`may_show_late` goes by the category), but it helps only when the effect shows by then. The text is `prompt::RESULT_RETURN_NO_EFFECT` (`prompt.rs:420`).

**Proposed fix.** In `tried_before`, let an unseen Return match by category and app, as an unanswered one does, and let a step without a key match an unseen step of its category (Send after Return, Return after Send). The reason given in the code, that half of a form's controls are of one category, does not hold for Return: it sends the form it stands in. Better still with P42C-4's identity (page and text). Say in the result and in the summary what is known: "Return was pressed and nothing shows yet; it may have been sent", without the advice to tap Send before a look.

**Cost.** One question more after a Return that really did nothing, when the model then taps Send and the question is off. With the question on: no question more, one sentence more in it.

**Tests.** `p42c_1_*`.

## P42C-2. Without an answer, any change on the page counts as the effect

**Scenario.** Jarvis taps Send, the message leaves, the runner does not answer. On the look after it somebody has written "Where are you?". Jarvis tells the model "seems done: no answer from the phone's runner, but the screen shows a change". The text still stands in the field, so the model taps Send again. The question is off: sent twice, unasked. On: a second question exactly like the first.

**Trace.** `record_unanswered` (session.rs:2943) with `changed`: `evidence.worked(..)` (2963) and nothing else. Only the other branch goes through `unknown_result`, which remembers the step. The rule in `ARCHITECTURE.md` (*What became of a command*) that such a step is asked before it is done a second time is therefore kept only when nothing at all moved.

**Proposed fix.** Remember the step in both branches (`remember(step, Silence::Runner)` without opening a doubt). The text for the model can stay.

**Cost.** A question when the model repeats a risky step, a tool call or a switch whose first try got no answer: rare, and wanted.

**Tests.** `p42c_2_*`.

## P42C-3. "It may have happened" becomes "it did not happen" when the phone is locked

**Scenario.** Jarvis taps Send. XCTest reports a problem with the touch, or the call does not come back in time, so the runner says `unanswered`: it may have landed. The phone has locked itself meanwhile. The result becomes `deviceLocked`, "the phone locked before the tap could run". The core takes the runner at its word: the step is given back, the model reads "not done: the phone locked first", and after the unlock the message goes out again, with the question off unasked, with it on without a word about the first.

**Trace.** `RunnerResult.checkedAfterCommand` (`Shell/Sources/JarvisKit/Runner/PhoneRunner.swift:474`): `guard !ok, lockedAfter == .locked, failure != .deviceLocked` lets `.unanswered` through to `.deviceLocked(..)`. It is used by the runner on the phone (`Shell/App/RunnerXCUITest/XCUITestPhoneRunner.swift:1231`, whose `send` at 1429 answers `.unanswered("XCTest reported a problem with it")`) and by `LockCheckingRunner`. TAP-1 corrected the same function for `ok` results only. In the core: `interrupt`, first command refused (session.rs:2167), `set_aside`. Swift part by reading, the core's part by a test that answers `device_locked` to a tap that landed.

**Proposed fix.** `guard !ok, lockedAfter == .locked, failure != .deviceLocked, failure != .unanswered`. The look after it meets the lock, and the core already does the right thing then ("may or may not have happened").

**Cost.** None.

**Tests.** `p42c_3_*` (core); for Swift, in `PostCommandLockTests`: `RunnerResult.unanswered("x").checkedAfterCommand(.tap(x: 1, y: 2), lockedAfter: .locked).failure == .unanswered`.

## P42C-4. Bob's message is taken for Mom's

**Scenario.** "Tell Mom and Bob: On my way." The Send in Mom's chat gets no answer. In Bob's chat the owner is asked: `Tap "Send" in Messages, screen "Bob". This may already have happened: the phone did not answer the first try.` That is not true of Bob. If the owner believes it and says no, Bob gets nothing, and every further message of the task is refused as declined. If they say yes, Jarvis forgets Mom: back in her chat, where the text still stands, it is sent again, unasked when the question is off, else without a word that it may have gone out.

**Trace.** `same_step` (`evidence.rs:456`): same category and same app. It decides for `tried_before` (401) what is warned about, and for `sent_again` (414), called by `execute` (session.rs:5939), what is forgotten.

**Proposed fix.** Give `Tried` what is sent and where: the page's title and the text of the form's fields (hashes). Warn when both agree or one of them is unknown; in `sent_again` drop only the entry that agrees in both. Return and Send in one chat still match each other.

**Cost.** One false warning less for each further recipient.

**Tests.** `p42c_4_*`.

## P42C-5. The first Return is asked as a second one

**Scenario.** A search field that does not report its text (cross-platform apps draw such fields). "Search the shop for milk": the text is typed, and before Return is pressed for the first time the owner is asked `Press Return in "Search" in Shop, which sends the field's whole content (empty). Typed: "milk"`.

**Trace.** `verify_typing` remembers the typing as `tried_unseen`. Then `gate_return` asks `asked_as_tried` about the Return, which builds the key with `Stage::Whole` (session.rs:1166): that is the key of the typing just done, so the Return counts as a second typing and becomes `Unverified`.

**Proposed fix.** Pass the stage into `gate_decision` and `asked_as_tried`.

**Cost.** One needless question less for every such search.

**Tests.** `p42c_5_*`.

## P42C-6. "Back" makes up for a declined message

**Scenario.** The owner approves the message to Mom and declines the one to Bob. The model taps "Back" and says done, "I told Mom and Bob". The task ends as a success with these words, and a workflow's "only if the last step succeeded" goes on.

**Trace.** `weight` (`evidence.rs:88`): every tap is `Weight::Did`, and `worked` (342) lets a deed of that weight take back a declined deed. RUN-3 closed the same hole for Home and for opening another app.

**Proposed fix.** A tap that only leads back or elsewhere (`goes_back` exists for the routines; else: a tap without a risk category after a declined one of a category) weighs `Reached`. Or, simpler: after a declined step of a risk category only a step of a risk category makes up for it, and the summary otherwise names what was declined.

**Cost.** No question. A task that goes on harmlessly after a no ends as "Not done: the owner declined ..." although the rest was done; say both.

**Tests.** `p42c_6_*`.
