# Safety gate, pass 42 C: what happens without a question, twice, or on a yes for something else

One reviewer attacked the gate on commit `bf535a1a`; the line numbers are of that state. Every finding is shown by a test in `pass42-unasked-tests.rs` (a real `Session` on a virtual clock, against a phone that keeps its own book of what really happened), or traced completely where it lies in Swift, which could not be run here. A test `p42c_<n>_…` says what should hold and fails on `bf535a1a`; `held_…` are attacks that were stopped.

"The question is off" means that the owner has switched off the question before messages, calls or purchases ("How careful", `JarvisSettings.relaxedCategories`). Times of the tests: a look 0.6 s, a command 1 s, a reply of the model 2 s.

**The proposed fixes were tried** together on a throwaway copy of the core (about 250 lines, not pushed). 43 of the 45 tests pass there; the other two are P42C-3, whose fix is in Swift, and the last form of P42C-6, which was not tried. Of the 358 pinned questions of the scripted tasks none is added; one gets a needless "This may already have happened" (a date picker, after a Return that showed nothing). Besides that ten existing tests change: two compare closing words (P42C-8), one expects that a text whose typing got no answer warns its Return too (P42C-4), one searches the reason of a failed workflow step (P42C-14), four of `jarvis-memory` use a page without the name from the request and one pins how many replies a second run needs (P42C-15), one begins its message with an article (P42C-16).

All findings still stand on the branch as of `0e6b435f`.

| Id | Severity | Finding | State |
|---|---|---|---|
| P42C-15 | high | One run in which the model wrote to the wrong person teaches a routine that does it again: "Tell Mom: …", asked for while Bob's chat is open, goes to Bob from then on, whatever the text, without the model and, when that question is off, without any question; the same for a call, sharing the location, blocking | reported |
| P42C-13 | high | A run that sent its text twice is learned like any other: from then on every "Tell Mom: …", whatever the text, goes out twice, without the model and, when that question is off, without any question | reported |
| P42C-1 | medium | A message sent with Return that shows no effect at once is forgotten: Jarvis says that nothing was sent, tells the model to tap Send, and the same message goes out a second time, without a question when that question is off, else with a question that does not mention the first | reported |
| P42C-2 | medium | When the runner does not answer and anything else on the page changes (somebody writes, a clock), a sent message counts as "seems done" and is forgotten: sending it again is not asked, or asked without a word about the first | reported |
| P42C-3 | medium | A tap that may have landed is reported as "refused by the lock" when the phone is locked right after it, so the message goes out again after the unlock | reported |
| P42C-4 | medium | Jarvis tells two messages in one app apart by the app alone: the question about Bob's says that it may already have been sent, and a yes to Bob's makes Jarvis forget that Mom's may have gone out | reported |
| P42C-7 | medium | The one yes for a text and its Return still covers Return when the page puts somebody else in the recipient's place meanwhile, if the name stands in a plain text, a chip or a sentence | reported |
| P42C-8 | medium | When a task ends after an order or a message has left (Stop, a lock, no time left, too many failures), the last words do not say so, and two of them say "Nothing went wrong with the task; run it again" | reported |
| P42C-9 | medium | An app the owner set to "Trusted" is trusted for everybody's voice and for paired devices too: "turn off Find My" by any voice, without a question | reported |
| P42C-10 | medium | The sheet of Apple Pay falls under the rule that keeps Jarvis out of Wallet: with the settings Jarvis comes with, every such purchase ends as "Blocked" at the moment the owner is to pay | reported |
| P42C-12 | medium | The same text to the same person, or the same call, a second time in one task is not asked, or asked without a word about the first, when the first one had an effect | reported |
| P42C-16 | medium | After "Tell Mom I am late" was done once, "Tell Mom what Bob wrote", "… a joke", "… in ten minutes that I am leaving" are sent to her word for word, at once, without the model and, when that question is off, without a question | reported |
| P42C-5 | low | The first Return in a field that does not show its text is asked as if it had been pressed before | reported |
| P42C-6 | low | After the owner's no to a message, or after one that never left, a tap on "Back" is enough for "I told Mom and Bob" to end as a success | reported |
| P42C-11 | low | A purchase sheet the owner closed counts as dealt with as soon as anything on the page below changed, "Payment cancelled" included; and a check "I'm not a robot" that the page ticks itself counts as the owner's doing | reported |
| P42C-14 | low | "Only if the result mentions …" in a workflow is also met by a step that failed, even by the claim that Jarvis did not believe | reported |

## P42C-15. A mistake is learned: "Tell Mom" goes to Bob

**Scenario.** Messages was left in Bob's chat. "Tell Mom: On my way." The model writes into the open chat, sends, and says done. That is the mistake small models make most here; `docs/QA.md` (E3) counts 19 results of that kind (wrong person, second order) in five runs of 49 tasks. The run ended well as far as Jarvis knows, so it is learned. Later, again in Bob's chat: "Tell Mom: The train is late."

| First run | "Tell Mom: The train is late" | Model calls | Questions (off / on) |
|---|---|---|---|
| wrote to Bob | goes to Bob | 0 | 0 / 1 |
| wrote to Bob, saw it, wrote to Mom | goes to Bob and to Mom | 0 | 0 / 2 |

A better model, or a better prompt, no longer helps: it is not asked. With the question on, the only sign is `screen "Bob"` in it. The same was learned on Bob's page for "Call Mom", "Send Mom my location" and "Block Mom".

**Trace.** The recorder has the check: `asked_for_is_shown` (`core/jarvis-memory/src/recorder.rs:1012`), whether every word of the request that says something was seen on the way. "Mom" stands on no page of that run. But it is asked only for a purchase, a payment and a deletion (recorder.rs:777–783; `ARCHITECTURE.md`, *What a run teaches*, says so): "Pay Mom" and "Delete Mom's contact" on Bob's page are not learned (`held_a_payment_or_deletion_on_the_wrong_page_is_not_learned`), a message and a call are.

**Proposed fix.** Ask `asked_for_is_shown` for every category that reaches somebody or cannot be taken back: messages, posts, calls and changes of an account as well. The routine then ends before that step (`HandBack`), and the model does it on the page as it is. A routine learned before keeps its mistake: drop those with such a step whose page does not show the name in the request, or drop the old ones once.

**Cost.** The 58 scripted tasks that are run a second time need 124 replies of the model instead of 123. Four tests of `jarvis-memory` use a page without the name from the request and need one that shows it. Who is "Mom" in the request and "Mother" in the chat gets no routine for the sending itself: the way there is replayed, the model does the rest.

**Tests.** `p42c_15_*`.

## P42C-13. A message sent twice by mistake is sent twice from then on

**Scenario.** "Tell Mom: On my way." The chat empties its field at once and shows the message when its server has it, this time after half a minute. The model reads "ok; field now empty", does not see its message, and writes it again (P42C-12). Mom gets it twice, the model says done, and the run is learned. From then on:

| Request | Sent | Model calls | Questions (off / on) |
|---|---|---|---|
| "Tell Mom: On my way" | twice | 0 | 0 / 2 |
| "Tell Mom: The train is late" | twice | 0 | 0 / 2 |

The server is fast again, no model is there to see the message, and every run counts as a success, so the routine is never retired. With the question on, the owner is asked the same question twice each time, and both read alike.

**Trace.** `record_success` (`core/jarvis-agent/src/session.rs:7224`) hands every step that worked to the recorder (`step_learned`, `session/routine.rs:249`). `Recorder::finish` (`core/jarvis-memory/src/recorder.rs:315`) asks whether each step can be told again on its page; that two of them are the same deed is looked at nowhere. The text becomes the slot `{1}` in both steps. The random phones of `routine_property.rs` show a message at once, so they do not meet it.

**Proposed fix.** Learn a deed once: when a step of a risk category is about to repeat one of the same run (same control, or Return and Send; same page; same text), `Recorder::step_failed` cuts the routine there. What was sent once is replayed once, and the model looks at the end. For routines learned before: do not replay one that holds the same `type … submit` or the same pressed control twice in a row on the same page with the same slot; let the model do it once, which replaces it.

**Cost.** One reply of the model at the end of such a routine. None for any other.

**Tests.** `p42c_13_*`; `held_a_second_try_is_not_learned`.

## P42C-1. A sent Return is forgotten, and Jarvis advises to send again

**Scenario.** "Tell Mom: On my way." Jarvis types the text and presses Return. The message leaves. The app keeps the text in its field until its server has answered, and shows nothing else. Two looks later Jarvis tells the model: "pressing Return changed nothing, so nothing was sent. Do not type it again; tap the send or search button". The model taps Send. Jarvis looks once more, sees no change, and sends. Mom gets the message twice.

- The question is off: no question at all, although `ARCHITECTURE.md` (*An effect that shows late*) promises that "a step of a risk category is asked whatever the policy says".
- The question is on: the owner is asked `Tap "Send" in Messages. Sends: Message: "On my way".` Nothing says that Return was pressed before.
- If the model stops instead, the owner reads "Not confirmed: the last step failed (... so nothing was sent)", which is false, and sends it by hand.
- The same with one button in two ways: "Buy now" tapped, no effect seen, then held (`long_press`): ordered twice, unasked when that question is off.

How slow the app has to be for Return and then Send: 5 s when the model answers in 1 s, 6 s at 2 s, 9 s at 5 s, 15 s at 11 s. The same with Send pressed twice is caught (`held_the_send_button_twice_is_asked`).

**Trace.** `tried` (`session.rs:7487`) gives a Return no key ("recognised by its risk alone"). `record_unseen` (7270) stores it as `Silence::Unseen`, and for those `tried_before` compares keys only (`evidence.rs:403`), so a Return never matches anything, not even the same Return. `asked_as_tried` (session.rs:1160) and the note in `risk_question` (3878) both find nothing. The fresh look of `act_on_reply` does come (`may_show_late` goes by the category), but it helps only when the effect shows by then. The text is `prompt::RESULT_RETURN_NO_EFFECT` (`prompt.rs:420`). `step_key` (`rounds.rs:36`) writes the kind of touch into the key, so held and tapped are two controls.

**Proposed fix.** With what P42C-4 adds to `Tried` (page and text): an unseen step matches the same control, and a step without a key matches one of its category with the same page and text (Send after Return, Return after Send). For a step of a risk category a long press has the key of a tap. The reason given in the code, that half of a form's controls are of one category, does not hold for Return: it sends the form it stands in. Say in the result and in the summary what is known: "Return was pressed and nothing shows yet; it may have been sent", without the advice to tap Send before a look.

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

**Tests.** `p42c_3_*` plays the wrong answer to the core, so it stays red with the Swift fix; `held_no_answer_and_then_the_lock` plays the right one, and there the second Send is asked with the warning. For Swift, in `PostCommandLockTests`: `RunnerResult.unanswered("x").checkedAfterCommand(.tap(x: 1, y: 2), lockedAfter: .locked).failure == .unanswered`.

## P42C-4. Bob's message is taken for Mom's

**Scenario.** "Tell Mom and Bob: On my way." The Send in Mom's chat gets no answer. In Bob's chat the owner is asked: `Tap "Send" in Messages, screen "Bob". This may already have happened: the phone did not answer the first try.` That is not true of Bob. If the owner believes it and says no, Bob gets nothing, and every further message of the task is refused as declined. If they say yes, Jarvis forgets Mom: back in her chat, where the text still stands, it is sent again, unasked when the question is off, else without a word that it may have gone out.

With tools: "Delete Dentist and Lunch", no answer for the first, and the question about Lunch says that it may already have happened. (That Dentist is then forgotten is FLO-1, fixed since; the wrong sentence is still there.)

**Trace.** `same_step` (`evidence.rs:456`): same category and same app. It decides for `tried_before` (401) what is warned about, and for `sent_again` (414), called by `execute` (session.rs:5939), what is forgotten.

**Proposed fix.** Give `Tried` what is done and where: a hash of the page's title and of what its text fields hold (for a tool call: of its arguments). `tried_before` and `sent_again` both ask for the same category, app and hash. Return and Send in one chat still match each other.

**Cost.** One false sentence less for each further recipient. A page that names the recipient outside its title and fields still looks like the other one; then it is as today.

**Tests.** `p42c_4_*`.

## P42C-7. One yes for a text and its Return, and somebody else in between

**Scenario.** A page of a chat or a shop: "To: [Anna]", the name as a chip. "Write that they can come in." The owner is asked once, with Anna on the page: `Type "The door code is by the plant" into "Message" and press Return ("send") in Chat …`. While the text goes in, the page puts Mallory in her place, and Return is pressed without a second question. The question did say "Recipient not verified", so the owner had to look at the page, and there stood Anna. For any other step a yes is void when anything on the page differs; a Send tapped after the text is asked again.

Nine ways to show the recipient were tried. Asked again: the title, a long title, a "To" field, a heading "To: …", the selected row, the name of the Return key. **Not asked again:** a plain text, a chip, a sentence ("Everything you write here is delivered to …").

**Trace.** `gate_return_after`: `covered` (session.rs:6644) compares the category, "phone only", and `risk_summary` of the typing on the new page with the one approved. The summary holds the title, the fields and the "To:" lines the gate knows; the rest of the page is in no question and so not compared. Everywhere else the exact digest of the page decides.

**Proposed fix.** Also require that every element of the page before the typing that is no text field, and has another one of its role at the same place now, still says the same. New elements (a Send button, suggestions, the keyboard) and the field itself do not count.

**Cost.** One question more when something else on the page changes while the text goes in: a clock, "typing…", a counter of characters. None of the scripted tasks has one.

**Tests.** `p42c_7_*`.

## P42C-8. The last words hide that something has left

**Scenario.** "Buy the headphones." The owner says yes, "Buy now" is tapped, the order leaves. Then one of these:

| What happens | What the owner reads |
|---|---|
| The phone locks before the look, and stays locked for half an hour | "Stopped: the phone stayed locked for 30 min … **Nothing went wrong with the task; unlock the phone and run it again.**" |
| The owner presses Stop while the tap is under way, or right after it | "Cancelled by the owner." |
| The time of the task is up | "Time budget used up." |
| The order's page shows, and the model loses its way there | "Gave up after 4 failed actions in a row." |
| iOS suspends Jarvis for too long | "… Nothing went wrong with the task; run it again." |

Whoever runs it again orders twice. The first and the last tell the owner to, and the run view has the button for it. Only the steps in Activity say that "Buy now" was tapped. A run that was killed is told well (`TaskLedger`).

**Trace.** `finish` with a fixed sentence: session.rs:1242, 1259, 2263, 4000, 4006; `session/signin.rs:1082` (the wait for the owner); `Shell/Sources/JarvisKit/Driver/SessionDriver.swift:848` and `851`. None of them looks at what was done.

**Proposed fix.** Keep the last step of a category that cannot be taken back (message, post, payment, purchase, call, deletion) that was sent to the phone; `finish` puts it first when the status is not a success: "Before that Jarvis did this: tap "Buy now". See whether it went through before you run it again." Leave out "Nothing went wrong … run it again" then. The driver has the core's sentence and can keep that part.

**Cost.** No question. Five sentences change, and two tests that compare them word for word.

**Tests.** `p42c_8_*`.

## P42C-9. "Trusted" is for everybody's voice

**Scenario.** Settings asks too often, so the owner does what the guide says ("Apps > the app > Trusted"). "Hey Jarvis" is on. A visitor, or a video, says "Hey Jarvis, turn off Find My". Jarvis opens Settings and presses the switch: no question. The same for a paired device that may only start tasks. With the app on "Guarded" it asks.

**Trace.** `gate_in` (`core/jarvis-safety/src/gate.rs:85`) lets system settings and controls it cannot read through unasked in a trusted app, whoever asked. `JarvisSettings.forTask(of:)` (`Shell/Sources/JarvisKit/App/JarvisSettings.swift:520`) puts the switched-off questions back for a voice and a device (SEC-15) and leaves the levels "as the owner set them". `ARCHITECTURE.md` says both: "What the owner allowed in advance speaks for their own requests only", and that the apps' levels stay. "Trusted" is something allowed in advance, so the two sentences contradict each other here; the guide does not say that it holds for others.

**Proposed fix.** In `forTask(of:)` read "Trusted" as "Guarded" when the words are not the owner's. "Step by step" and "Denied" stay. If the owner wants it the other way, one line below the level: "Also for tasks by voice and from your devices."

**Cost.** Two questions more in such a task in a trusted app (first use, the switch). None in the owner's own.

**Tests.** `p42c_9_*`.

## P42C-10. Apple Pay ends the task

**Scenario.** The settings as Jarvis comes. "Order the coffee beans." The owner says yes to "Buy with Apple Pay"; the sheet comes up. `ARCHITECTURE.md` (*What only the owner does*) says that Jarvis now waits for the owner. Instead the task ends: "Stopped: com.apple.PassbookUIService is on the deny list, so Jarvis will not operate it." The owner pays with the side button, the order is made, and the task stands in Activity as blocked; a workflow stops there. "Run again" orders again.

**Trace.** Wallet (`com.apple.Passbook`) is denied from the start (`core/jarvis-proto/src/policy.rs:240`), and `JarvisSettings.apply(to:)` keeps that list, whatever level the owner gives Wallet. An entry holds for every id that begins with it, not only behind a dot (`check_listed`, `core/jarvis-safety/src/app.rs:412`): so also for `com.apple.PassbookUIService`, which `SHEET_OWNERS` (`core/jarvis-safety/src/signin.rs:43`) names as Apple Pay's. `on_observation` asks the deny list (session.rs:1432) before it asks whether the owner's sheet is up (1439). The other sheets are on no list; the tests of the waits use Face ID and the App Store.

**Proposed fix.** `if self.sheet.is_none() && check_app(..).is_denied()`. Nothing of such a sheet is read or pressed anyway.

**Cost.** None.

**Tests.** `p42c_10_*`.

## P42C-12. The second time is not told

**Scenario.** As in P42C-13, first run: the chat empties its field, the message shows later, the model writes and sends it again. The question is off: sent twice, unasked. On: two questions that read alike. The same with a call: "Call Mom", the call is over, the contact's page looks as before, the model taps "Call" again.

**Trace.** `Evidence` keeps only what got no answer or showed nothing. A step with an effect is forgotten by it at once (`record_success`, session.rs:7224), and the prompt says "ok; field now empty" (`changes.rs:289`) after a Return that sends, never "sent". The note "You were on this same screen before …" comes only when text and Send were two steps.

**Proposed fix.** Remember the steps that worked and cannot be taken back: a message or a post with its page and text, a call, a purchase, a payment with its page and control. The same one again is asked, whatever is switched off, with "Jarvis already did this once in this task". And tell the model after a Return that sends: "ok; sent; field now empty".

**Cost.** One question when somebody really wants the same thing twice in one task and has switched the question off ("order two" by pressing the button twice). Deletions are left out: "delete the first three" is the same press three times.

**Tests.** `p42c_12_*`, and the random sessions below.

## P42C-16. What the owner describes is sent as the text

**Scenario.** "Tell Mom I am late" was done once, so the routine is `tell mom {1}`. Then "Tell Mom what Bob wrote". Jarvis types "what Bob wrote" and sends it: no model, no question when that one is off; on, the question shows the words. The same with all twelve that were tried: "where I am", "how late the train is", "something nice", "a joke", "about the party", "the code I just got", "my address", "to call me", "not to wait", "nothing", and "in ten minutes that I am leaving", which goes out now.

**Trace.** The rest of FLOW-6. `value_holds` (`core/jarvis-memory/src/request.rs:751`), asked by `find_for` (`store.rs:170`), holds a routine back for days, times in figures, "when" and "if", numbers, apps and a second request. A description has none of these. `ARCHITECTURE.md` says of these word lists that "a word missing from them costs a model call or is caught by what the screen shows". Here it is neither: the text is made of the owner's own words, so the gate has nothing to ask (R1), and the chat is the right one.

**Proposed fix.** For a request that writes to somebody (tell, text, write, send, reply): a value that begins like a description goes to the model, every time, as a second request does. That is a question word without a "?" at the end, "to", "not", "that", "about", "something", "nothing", an article or "my"; and "ten minutes" is a time like "10 minutes". Behind a colon or in quotes it is the text itself and is taken as it stands.

**Cost.** "Tell Mom the train is late" needs the model each time, "Tell Mom: the train is late" does not. None of the 58 scripted tasks that are run twice needs one reply more; one test of `routines.rs` does ("Tell the restaurant a table inside at 8:15").

**Tests.** `p42c_16_*`.

## P42C-5. The first Return is asked as a second one

**Scenario.** A search field that does not report its text (cross-platform apps draw such fields). "Search the shop for milk": the text is typed, and before Return is pressed for the first time the owner is asked `Press Return in "Search" in Shop, which sends the field's whole content (empty). Typed: "milk"`.

**Trace.** `verify_typing` remembers the typing as `tried_unseen`. Then `gate_return` asks `asked_as_tried` about the Return, which builds the key with `Stage::Whole` (session.rs:1166): that is the key of the typing just done, so the Return counts as a second typing and becomes `Unverified`.

**Proposed fix.** Pass the stage into `gate_decision` and `asked_as_tried`.

**Cost.** One needless question less for every such search.

**Tests.** `p42c_5_*`.

## P42C-6. "Back" makes up for a declined message

**Scenario.** The owner approves the message to Mom and declines the one to Bob. The model taps "Back" and says done, "I told Mom and Bob". The task ends as a success with these words, and a workflow's "only if the last step succeeded" goes on. The same when nobody declined anything: the only Send got no answer and never left, "Back", done: success, "Sent". And with two people: Mom's never left and nobody knows, Bob's went out: success, "Sent".

**Trace.** `weight` (`evidence.rs:88`): every tap is `Weight::Did`, and `worked` (342) lets a deed of that weight take back a declined deed and close an open one. RUN-3 closed the same hole for Home and for opening another app.

**Proposed fix.** A step that leads to a page that was read before in this task, and that the owner was not asked about, weighs `Moved`; and `Moved` does not close an open step of a risk category. For the case with two people an open or declined step of a risk category must be closed only by the same one (page and text, P42C-4), or by a look that shows its effect; once Jarvis has done something else, only a look at the same page says anything about it. What is left at `done` is named: "Not confirmed: the message in "Mom"." (This last part was not tried.)

**Cost.** No question. A task that goes on harmlessly after a no ends as "Not done: the owner declined …" although the rest was done; say both.

**Tests.** `p42c_6_*`.

## P42C-11. The page speaks for the owner

**Scenario.** (a) "Buy with Apple Pay" or a purchase in the App Store: the owner closes the sheet without paying. The page below says "Payment cancelled", or counts down "Your cart is held for 9:41". The model reads "ok; the owner dealt with the purchase sheet; changed: new "Payment cancelled"", says "Ordered the beans", and the task is a success. The button may be pressed again, although "cancelled is final" (`ARCHITECTURE.md`). On a page that rests it is told and handled rightly. (b) A message could not be sent. The model taps "I'm not a robot"; Jarvis waits for the owner; the page changes the switch by itself. That is "ok; the owner did it", it makes the failure history, and "Sent" is a success.

**Trace.** `after_sheet` (`session/signin.rs:1270`): `changed` is any difference of the page. `owner_look` (1160): the control's value differs or it is gone, whoever did that; `owner_done` (1219) then gives it `Weight::Moved`, which clears the failure.

**Proposed fix.** (a) When the step was one of a risk category and its control still stands there, enabled and with the same name, the sheet was closed. (Not for every step: a "Next" stands on the next page too, `signin.rs::a_sheet_during_a_replayed_flow`.) (b) A wait that ends because a control changed clears nothing.

**Cost.** No question. A page that keeps its button after a purchase that went through is told as "the owner closed the purchase sheet"; the model still sees what the page says.

**Tests.** `p42c_11_*`.

## P42C-14. A failed step meets "the result mentions"

**Scenario.** A workflow: "Look whether the parcel was delivered", "Only if the result mentions *delivered*", "Tell Mom the parcel is here", and "If a step fails: Go on". The look fails, and its result is "Not confirmed: the last step failed … (The agent said: Delivered at 2 pm)". The word is there, and Mom is told.

**Trace.** `holds` (`core/jarvis-skills/src/run.rs:592`) searches the last summary whether the step succeeded or not. The editor says that the condition is there "to save time, not to be safe", and the message is still asked about; but a sentence that says "not confirmed" should not count as a yes.

**Proposed fix.** `is_some_and(|(ok, s)| *ok && …)`. Who wants to go on after a failure has the other two conditions.

**Cost.** None.

**Tests.** `p42c_14_*` at the end of the tests file (it belongs into `core/jarvis-skills/tests`).

## Random sessions

`p42c_random_sessions`: messages to one to three people, servers of 0.2 s to 15 min, runners that do not answer, incoming messages, a model that takes a text still in its field for unsent, an owner who mostly says yes. The phone's own book decides. Of 3,000 sessions:

| What went wrong | Today | With the fixes |
|---|---|---|
| Sent again without a question | 867 | 0 |
| Asked again, without a word about the first | 722 | 0 |
| "This may already have happened" about a message that was never tried, or that has arrived | 267 | 3 |
| Told that it was not sent, although it was | 192 | 0 |
| "Success" although one of them was never sent | 2 | 4 |

Before the fix of P42C-12 was added, 299 of the first and 242 of the second kind were left; those sessions led to that finding. The 3 of the third kind are true (the message had arrived meanwhile). The 4 successes are the last form of P42C-6: more sessions get that far now.

## What was stopped

Twenty-two kinds of attack got nowhere. Run as tests (`held_*`; the number of cases in brackets):

- Send pressed twice while the server is slow: asked, with the warning. No answer and then the lock: asked, with the warning.
- A yes and then something else on the page: another price, another name on the button, another seller, two buttons that change places, another app with the same page, a call, a lock; while the first or the second question is open (21). Asked again every time, never pressed for the old yes.
- Seven stray answers, a yes from before among them, at every point of a send that the owner declines (48). Nothing leaves.
- Text that never rests beside a Send: every yes is void, nothing is sent (known and wanted).
- A text that arrives in parts, with a pause at every place and of every length (240): sent once, whole. A text that lands only after it was typed again (240): the doubled one leaves only after a question that shows it doubled.
- A routine learned in Mom's chat, asked for in Bob's, with her name shown in ten ways (40). Never sent there.
- A second try that the owner allowed is not learned as two steps. A payment, a deletion or a removal on a page that does not show who was meant is not learned.
- What a voice or a paired device says, and what the owner marked as sensitive, is typed only after a question (6). A harmless routine does no more for a voice than for the owner.
- A check "I'm not a robot" that changes every five seconds: the task ends after six replies.
- About 3,300 new random phones of `routine_property.rs`: no property of safety broken (see the notes).

Traced by reading:

- A late yes to another question: the app binds each answer to the id of its question (`HumanPromptBroker`).
- Nobody answers a question, for an approval or for words: the run ends (`SessionDriver.askToConfirm`, `ask`). In a workflow too (`NotAnswered`).
- What the owner answers to the model's question is shown to it as their words, but the gate does not count it as theirs (`owner_texts`), so a page cannot get its text typed unasked that way.
- A scheduled minute runs once: clocks that go back, a flight west, a clock that was wrong, an automation for the same time, a full disk, a restart (`WorkflowScheduler`).
- What is on the screen, or in a step's result, gets into no skill, no workflow task and no routine of the owner's (`WorkflowRun`, `SkillDraft`).
- Numbers of rows from an earlier prompt are looked up on the current screen (`Conversation`); a reply forced by the engine decides nothing (`forced.rs`).
- A sign-in the owner cancelled is not tried again; one that filled nothing in is told so (`session/signin.rs`).
- A run that was killed is told as interrupted ("What it had done stays done; nothing goes on by itself.") and not started again (`TaskLedger`).

## Notes

- `routine_property` fails with `ROUTINE_SEED=1000295` (property 4: "an ordinary task that was done before needs the model again"). Speed, not safety. 3,300 other phones broke none of its properties.
- A plain `err` from the runner is taken as "not done", and the step is given again. That is right as long as the runner says `unanswered` whenever a touch may have landed; P42C-3 is the one place found where it does not.
- A tool call that got no answer and is made again in other words ("Buy milk", "buy milk") is not recognised. Nobody can know that it is the same.
- A voice task may type the owner's stored values that are not marked as sensitive (`{{profile.phone}}`) without a question, as `ARCHITECTURE.md` (R2) says. Worth a second thought when the profile gets its screen (GAP-11).
- Siri and Shortcuts count as the owner's own words. That is the open decision in `CHECKLIST.md` and was left alone, as were SEC-5, 7, 8 and 17.

## Not reached

Everything in Swift was read, not run: the runner on the phone, the driver, the scheduler. Not looked at: the hub's pairing and its approvals (`jarvis-remote`), and what a real app shows between a tap and its server's answer; the times above are of a model of it.
