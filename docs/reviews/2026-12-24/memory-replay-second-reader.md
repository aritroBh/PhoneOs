# Learned routines: second reader, 2026-12-24

Somebody who did not write `memory-replay.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `memory-replay.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| FLOW-18 | high | A step that the owner's own rules refuse is left out of the learned routine: after the rule is lifted nothing is ordered and the answer is "Done" | fixed in 4d0dfbd8 (`flow_18_a_step_the_owners_rules_refused_is_not_left_out`) |
| FLOW-19 | high | Text that arrived in another form ("1,500", an expanded shortcut) counts as failed and is missing from the routine: every later run saves an empty entry and reports "Done" | fixed in 4d0dfbd8 (`flow_19_a_text_the_field_writes_in_its_own_way_is_typed_again`) |
| FLOW-20 | high | Swipes on a wheel or slider are replayed from wherever it stands: the alarm is set for the wrong hour, without a question | fixed in 4d0dfbd8 (`flow_20_a_wheel_is_not_turned_from_where_it_stands_today`) |
| FLOW-21 | high | The website a routine was learned on is never compared: the booking for one site is typed into another | fixed in cc7d1d45 (`flow_21_a_routine_of_one_website_types_nothing_into_another`) |
| FLOW-22 | medium | When a control is gone it is taken by its name alone, whatever row it stands in: cat food instead of oat milk | fixed in 4d0dfbd8 (`flow_22_a_button_is_not_taken_by_its_name_alone`) |
| FLOW-23 | medium | Links are stored word for word: a sign-in token stays in clear text, and yesterday's tracking link opens again | fixed in 4d0dfbd8 (`flow_23_a_link_of_the_model_is_not_stored_and_not_opened_again`) |
| FLOW-24 | medium | A message sent by a routine loses what follows its last word: question mark, euro sign, emoji | fixed in 4d0dfbd8 (`flow_24_a_message_keeps_what_follows_its_last_word`) |
| FLOW-25 | medium | One run that starts on the page already open ruins a good routine | fixed in 4d0dfbd8 (`flow_25_a_run_from_the_open_page_does_not_ruin_a_good_routine`) |
| FLOW-26 | medium | A routine with 40 successes that an app update broke has to fail 41 times before it is given up | fixed in 4d0dfbd8 (`flow_26_a_routine_an_update_broke_is_given_up_soon`): three misses in a row |
| FLOW-27 | medium | The history keeps the task as typed, with a password in it, although the core's own log blacks it out | fixed in `385b341c` (with PRIV-1) |
| FLOW-28 | medium | Saving a learned task as a skill copies a secret in its words into the skill | fixed in 4d0dfbd8: such a routine is not stored, and dropped from an old file (`a_private_routine_of_an_old_memory_is_not_made_a_skill`) |
| FLOW-29 | low | The same words learned in two apps switch the routine off for good, and the owner can delete neither | fixed in cc7d1d45 (`flow_29_the_same_words_in_two_apps_are_not_the_models_for_good`) |
| FLOW-30 | low | Routines Jarvis has given up are still listed as running without the model | fixed in e5330e5c (a routine given up is listed as not used now) |

**FLOW-18.** High. core/jarvis-agent/src/session.rs:3797 (with 3480-3493 and 5277): a step that the owner's own rules refuse is left out of the learned routine, like a declined one. Purchases are forbidden in Control; for 'Order my usual coffee' the model opens Shop, 'Place order' is refused, it presses Home and ends with done. Learned: [open Shop, press Home]. Later the owner allows purchases and gives the same task: 0 model calls, no question, nothing ordered, 'Done (saved routine).' (probe). Fix: set the flag of the declined-step finding there too.

**FLOW-19.** High. core/jarvis-agent/src/session.rs:5185 (reached from 4441-4594, 4481, 4509, 4706): text that arrived but not letter for letter, or whose Return was held back, counts as a failed step and is missing from the flow. 'Log 1500 ml of water': the field shows '1,500', the model taps Save, done. Learned: [Save]; every later run saves an empty entry and reports Done, 0 calls, no question. The same with text replacement ('Text Anna omw' becomes 'On my way'; the next run offers to send an empty message) and with a search whose Return was held back (probes). Fix: the flag in record_failure, for every result but the end of a scroll.

**FLOW-20.** High. core/jarvis-memory/src/replayer.rs:228-231: swipes on a wheel or slider are replayed from wherever it stands. An hour wheel learned from 5 to 7 ends at 11 when it starts at 9: the alarm is set for the wrong hour, no question, 0 calls, Done (probe). Fix: learn nothing from a swipe on a picker or slider.

**FLOW-21.** High. core/jarvis-agent/src/session.rs:3040 with core/jarvis-memory/src/flow.rs:165-170: the website of a step is stored (place) but never compared before a replay. 'Change my booking to 12 guests' is learned on hotel.example; later '... to 10 guests' is given while restaurant.example is open in Safari: 10 is typed there without a question, the question for Update does not name the site, then Done (probe). Fix: compare place before propose, as in the finding about notes and chats.

**FLOW-22.** Medium. core/jarvis-memory/src/replayer.rs:294-318: when the fingerprint is gone, a control is taken by its name alone, whatever row it stands in. 'Put oat milk in my basket' is learned in a list; later only Cat food is listed: its 'Add to basket' is tapped, 0 calls, no question. 'Join the team standup' offers to join the board call instead (asked). Both are probes. Fix: this search only for list rows (Role::Cell).

**FLOW-23.** Medium. core/jarvis-memory/src/recorder.rs:163 and replayer.rs:234: links are stored word for word. A sign-in link with its token stays in the flow in clear text although the question showed it redacted. 'Open the tracking link in this mail' opens the old parcel (/t/111) again while the mail now shows /t/222, after a question (probes). Fix: record a hand-back when owner_gave_url is false; checked in the prototype, no further test breaks.

**FLOW-24.** Medium. core/jarvis-memory/src/intent.rs:368-370: a slot's value ends with its last word, so a message loses what follows it. After 'Text Anna on my way', 'Text Anna are you still coming?' sends 'are you still coming', 'I owe you 20' goes out without its euro sign, and a closing emoji is gone; 0 calls, and the question before Send can only show the shortened text (probe). The corrected symbol rule covers the currency sign and the emoji, not the question mark. Fix (not tried): keep a closing question mark in a slot at the end of the key.

**FLOW-25.** Medium. core/jarvis-memory/src/store.rs:151-161: one run that starts on the already open page ruins a good routine. [open Shop, Account, Notifications, switch] with 4 successes became [open Shop, switch]; from the Home Screen every later run then needs 4 model calls (probe). Fix: the replace of the finding about flows that no longer fit heals it after one run (checked).

**FLOW-26.** Medium. core/jarvis-memory/src/flow.rs:207-209: retirement weighs the whole history. A routine with 40 successes that an app update broke has to fail 41 times before it is retired (count checked by probe). Fix: retire after two failures in a row, reset by a success.

**FLOW-27.** Medium. Shell/Sources/JarvisKit/App/JarvisCoordinator.swift:386 with TaskHistory.swift:88-98: history.json keeps the task text as typed (up to 200 entries, shown in Activity, no way to clear them), while the core redacts the same text in its own log (session.rs:5283). 'Connect to CafeNet, the password is hunter22' stays there in clear text (read, not run). Fix: store the redacted text, and let the owner delete entries.

**FLOW-28.** Medium. core/jarvis-skills/src/store.rs:304-351: saving a learned task as a skill copies the flow's key into the trigger, into flow_keys and, when no name is given, into the skill's name. A secret in the key is copied with it and outlives the flow (read, not run). Fix: refuse to promote a flow whose key redact changes.

**FLOW-29.** Low. core/jarvis-memory/src/store.rs:123-127: the same words learned once in each of two apps ('Turn on dark mode' in Shop and in Acme) make find return None for good: the model does the task every time, and the owner can delete neither flow (probe). The replace of the finding about flows that no longer fit also cures this (checked).

**FLOW-30.** Low. Shell/Sources/JarvisKit/App/TaskHistory.swift:189-236 with Shell/App/Jarvis/Views/ActivityView.swift:56-66: LearnedFlow does not read 'retired', so routines that Jarvis has given up are still listed under 'Learned flows' as running without the model (read, not run). Fix: read the field and leave them out or mark them.

## The findings in `memory-replay.md`

**FLOW-1. From the second run on, a question or a workflow check gets "Done (saved routine)." instead of its answer** confirmed, high.

Traced to the end. The flow is found by the task text alone (session.rs:1094). After the last saved step, Next::Complete ends the run with the fixed sentence (3041-3043) and a success is counted (5264-5267). That sentence is what Siri returns, what a spoken task answers (VoiceService.swift, taskEnd) and what a workflow condition searches (jarvis-skills/src/run.rs:533-545). My own probe with another example: 'How much is left on my gift card?', balance changed to 3.50 before the second run: 0 model calls, 'Done (saved routine).', 2 successes counted. I found no guard; the existing tests that expect zero model calls all use tasks that change something. My probes are in (scratch copy) (verify_flows.rs, verify_flows2.rs, verify_flows3.rs, verify_flows4.rs). The same copy holds a prototype of the fixes, switched by the environment variable JV_RULES. 'No test breaks' below means: all tests of jarvis-memory, the replay-related tests of jarvis-agent and jarvis-sim and the ffi session tests, not the whole suite.

Fix: As proposed, with one correction: put 'tell me' in the word list, not 'tell'. With 'tell', 'Tell Alice I'm on my way' no longer replays and sixth_review.rs:622 fails. Keep the second half of the rule (the summary holds a word or number that is on the last screen and not in the task text): it also works without a question mark and in other languages. With the flag set, at session.rs:3041 drop the replay without setting replay_diverged, add the note and call infer. For every fix in this list that adds a field to Flow or FlowStep: serde default; also add it where jarvis-skills/tests/skills.rs:499-518 builds them by hand; and drop the flows stored before once on load, because they lack the new data (each is learned again in one run).

**FLOW-2. A saved routine reports success although its last tap ended in an error or on a new page** confirmed, high.

verify takes any change on the screen as a step that worked (session.rs:5001-5017), record_success advances the replay, and the next decision is Complete (3041), counted as a success at 5264. Own probes: 'Reserve the table', where the second run only shows the line 'No tables left' on the same page: Success, 0 calls, counted. A last tap that does nothing at all while a clock on the page moves on: Success too. I found no test whose last step leads somewhere else.

Fix: The proposal is not enough. Alert and page title are the same in both of my probes, and with only that check the dead tap still ended in Success. What stopped both in the prototype: store with the flow the hashes of the labels that the last step brought up (on the last screen, not on the screen before it; leave out labels with a digit and labels that hold typed text). At session.rs:3041, when one of them is missing now, add the note and call infer. Keep the check for an alert or sheet, and when the last step brought up no label compare the title and whether its control is still there. Also compare which numbers of the task text stood on the last screen: 'Set the table to 4 guests' must end on a screen with a 4. No existing test breaks. Cost: a task that ends on a page with changing text needs one model call per run.

**FLOW-3. After one "no" the learned routine leaves out the declined step and still reports Done** confirmed, high.

apply_decline (session.rs:1472) writes history and declined_open only. The next step that works clears declined_open (5159), so 'done' passes the guards at 3203-3216, and 5277 stores what is left. upsert replaces an equally long flow (store.rs:151-161). Own probes: a no to Send teaches [type {1}, press Home]; the second run types, asks nothing, sends nothing and reports Done. A no to 'Let Jarvis act in Shop?' teaches [press Home]; the same task then reports Done every time and never asks again.

Fix: As proposed; the flag in apply_decline covers both callers (1453, 1747) and the first-use question. Set the same flag where the owner's rules refuse a step: Decision::Deny (3797), a refused Return (4795) and Reject::AppDenied (see the first entry under missed). Do not set it in reject as a whole: that breaks profile_placeholder_is_substituted_and_never_reaches_a_prompt in session_flow.rs. Nothing else breaks.

**FLOW-4. A saved tap turns off an alarm that is already on** confirmed, high.

FlowStep keeps neither value nor selected state (flow.rs:147-171), resolve_step checks only the app and whether the control is enabled (replayer.rs:156-180), and verify takes any change as success. Own probes: the 07:00 alarm that is already on is switched off by 'Turn on my 7 o'clock alarm', no question, 0 calls, Done. An hour wheel learned as two swipes from 5 to 7 ends at 11 when it starts at 9, no question, Done. The gate asked for one other switch label, but with the opposite verb ('Turn off ...'), so it is no protection.

Fix: Store a hash of value and selected state for switches, sliders, pickers, segmented controls and buttons; for a text field only whether it was empty; not for rows, whose values change by themselves. Diverge when it differs. 'The same control twice in a row' is not enough: a single press on a stepper and swipes on a wheel have the same fault. Learn nothing from a swipe on a picker or slider, and use the number check from the finding about the last tap for steppers. No existing test breaks.

**FLOW-5. A learned flow replays without reading the skill: other values and changed instructions are ignored** confirmed, high.

config.skill is used neither at the lookup (session.rs:1094) nor when storing (5277). Skill::task_text takes the first trigger whose slots are filled (skill.rs:450-467), and submitArguments keeps the typed text (AppModel.swift:506-526). Own probe: same text, drink = Flat white: the saved tap puts Oat latte into the basket, 0 calls, no question. The existing c9_replay_stays_confined (skill.rs:404) only checks the apps.

Fix: As proposed; no existing test breaks, that one included. A variant that keeps such skills fast: store with the flow a hash of the skill id, its instructions and the argument values that are not in the task text, and use the flow only when the hash is the same now. It also stopped the wrong tap and broke no test.

**FLOW-6. A short learned key takes over longer tasks and types the rest of the sentence** confirmed, high.

match_slotted gives a slot at the end all remaining words (intent.rs:349-350, 368-370), and find returns it as the only match (store.rs:128-141). Own probes after 'Remind me to call mom': '... take my pills tomorrow at 9', '... water the plants when I get home' and '... call dad and delete the old reminder about mom' were each typed whole as the title: 0 calls, no question, Done.

Fix: As proposed, with two corrections. 'and' alone must not stop a replay, or voice_breakit2.rs:118 ('Search knives and forks') fails: stop at 'and' or 'then' only when an order word follows (open, delete, send, add and so on). And add when, if, every, before, after and until to the day and time words. These words are English; digits and names of known apps work in every language. A slot between fixed words ('Add eggs and bread to my list') is typed as meant and can stay.

**FLOW-7. A saved step types into whatever note or chat is open** confirmed, high.

resolve_step compares only the app id (replayer.rs:156), and the field has the same fingerprint in every note and chat. Own probes: with the boss's chat open, the text for Anna is typed there without a model call; with the question for sending switched off it was also sent there. The same happens on another website, see missed.

Fix: Before propose at session.rs:3040, two comparisons. (a) The page title, stored as a hash in FlowStep and read the way the question reads it (screen_title, jarvis-safety/src/evaluate.rs:7602: static text in the top navigation bar, else the bar's label). For a chat that shows the name as a button in the bar, use that button's label. Do not use changes.rs:75, which falls back to any text at the top. A title known then and missing now counts as different. (b) FlowStep.place, which already holds the app or website but is never compared for this. No existing test breaks.

**FLOW-8. Codes, passwords and card numbers are stored in clear text in learned flows** confirmed, high.

record_at turns only a secure field or a registered profile value into a hand-back (recorder.rs:165-188); everything else is stored as a literal, and the key is the task text (243). Own probes: the literal 482913 after an approved sign-in; the key 'connect to cafenet password is hunter22' while the task log redacts the same text; a sensitive profile value that the owner wrote in the task stands in the key while the log writes {{profile.phone}}. The proposed fix misses the most usual case: for fields named 'Code', 'Enter code', '6-digit code' and 'Recovery code' the gate's question has the category SendMessage, not Credential, and redact leaves a bare 482913 unchanged, so the code would still be stored.

Fix: One rule at recording that does not depend on the field's name: in record_success (session.rs:5157), when typed text is not the owner's words (egress_is_owners, session.rs:870), record a hand-back instead of the text. A {{profile.KEY}} placeholder stays as it is. In the prototype no code was stored any more for any of these names; the replay stops there and the model takes over. The same rule fixes the finding about old text. Also hand back when credential_like_field(element) or contains_secret(text) is true, for a secret that the owner dictated. Store no flow when redact(mask(task text)) or redact of a step's label changes the text, and drop such stored flows on load. Only fifteenth_review.rs:649 must change, on purpose. The same text also stays in history.json and in promoted skills, see missed.

**FLOW-9. Text the model wrote for one run is typed again in the next** confirmed, medium.

The stored literal is typed again as it is (replayer.rs:210, session.rs:3040). Own probe: 'Tell Anna when my train arrives' sends the old 'My train arrives at 17:04' again after the same question as the first time, 0 calls. The owner is asked, so it is not high, but nothing in the question says that the text is old.

Fix: Better at recording than at replay: the rule from the finding about codes (typed text that is not the owner's words becomes a hand-back) stops it at the source, and nothing old is stored. For links use the gate's own test owner_gave_url (jarvis-safety/src/evaluate.rs:2311); egress_is_owners accepts every link. Containment in the task text alone would differ from the gate's rule. fifteenth_review.rs:649 must change on purpose: before, the old text was offered again with a question; after, that run teaches nothing and the model writes the text anew. No other test breaks.

**FLOW-10. Buttons with the same name are told apart by position, so a saved tap can press another product's button** confirmed, medium.

The fingerprint counts equal controls in screen order (jarvis-observe/src/fingerprint.rs:81-88). Own probe with plain containers in another order: cat food in the basket, 0 calls, no question, Done. Rows that are list cells came out right in another order.

Fix: The proposal is incomplete. When only one other product is left there is no twin on the screen any more, and the saved tap still presses that product's button, in list cells too (probe). Store at recorder.rs:203 that another element with the same role and label was on the recorded screen, and return Ambiguous when that flag is set or a twin is there now. Also limit the search by name (replayer.rs:294-318) to Role::Cell. No existing test breaks.

**FLOW-11. "Latest" and "tomorrow" replay the row or the day of the first run** confirmed, medium.

The key keeps 'latest', the step keeps the row's label and fingerprint (recorder.rs:203-206, 243), and as long as the old row is on the screen resolve_target finds it (replayer.rs:269-281, 304-310). Own probe: 'Play the latest episode' plays Episode 41 although Episode 42 is out, 0 calls, no question, Done.

Fix: As proposed; no test breaks. The word list is English only and also stops harmless routines ('Skip to the next song'), which only costs model calls. An addition that works in every language and broke no test: store the place of a tapped row among the list rows when its label holds a word that is not in the task, and stop when that row now stands in another place. It catches the episode and the mail. It does not catch 'tomorrow', because a day in a calendar keeps its place, so the word list is still needed.

**FLOW-12. A step that worked without a visible change is missing from the learned flow** confirmed, medium.

record_failure (session.rs:5185-5202) does not tell the recorder, the next step that works clears last_failed (5160), and 5277 stores the shorter flow. Own probe: 'Use the letter paper size' teaches [Apply]; the second run sets A4: Success, 0 calls, counted.

Fix: The proposal is incomplete: every step that was sent and then counted as failed has this effect, not only RESULT_NO_CHANGE (second entry under missed). Set the flag in record_failure itself for every result except RESULT_SCROLL_END, and add it to the filter at 5277. No existing test breaks. Cost: a run with a failed step teaches nothing; the next clean run does.

**FLOW-13. Minus signs, decimal points and symbols are lost, so a replay types or opens something else** confirmed, medium.

words() keeps only letters, digits and apostrophes (intent.rs:127-151), and a slot's value is cut from its first to its last word (368-370). Own probes after 'Set the heating to 21.5 degrees': '-5' types 5, '.5' types 5, '+3' types 3, each with 0 calls. The owner is asked once, for Set, and sees the wrong number.

Fix: The rule as worded breaks 14 existing tests, because the hyphen in 'Wi-Fi' counts as a lost symbol (for example record_a_flow_then_replay_it_with_zero_model_calls and the sim and ffi replay tests). Exempt a symbol that stands between two word characters (Wi-Fi, and/or, 3.5, a@b). With that exemption nothing breaks, and -5, .5, +3, '20 %', a closing euro sign and an emoji all go to the model.

**FLOW-14. A flow that no longer fits is never replaced, counted or retired** confirmed, medium.

A success after a divergence is not counted (session.rs:5264), a failure only when the run failed (5269), and upsert keeps the shorter stored flow (store.rs:151-157). It never gives a wrong result, only time and battery, but for good. The other fixes make divergences more common, so this one has to land with them. Own probe of a worse variant: see the entry on store.rs:151-161 under missed.

Fix: As proposed: replace(old_id, flow) after a run that diverged and succeeded, but only when the new flow has the same key; otherwise just upsert. In the prototype the routine healed after one run, and no test broke.

**FLOW-15. The owner cannot remove a wrong routine, and stopping it counts nothing** confirmed, medium.

FlowStore has no remove, the ffi and the Shell have none either, and Cancelled is neither success nor failure in update_memory (session.rs:5246-5250). Own probe: five stops, counts unchanged, find still returns the flow.

Fix: remove(id), its ffi function and 'Forget' in Activity as proposed. Counting a stop as a failure is not enough: retirement needs more failures than successes over the whole history (flow.rs:207-209), so a routine with 40 successes needs 41 stops (probe). Retire after two failures or stops in a row, and let a success reset that count.

**FLOW-16. When 200 flows are stored, the most used one is forgotten first** confirmed, low.

Every run gets a fresh SystemMonotonicClock (JarvisCoordinator.swift:352-355, SessionDriver.swift:39, MonotonicClock.swift:14-25), so last_used_ms is the length of the run, and evict removes the smallest (store.rs:178-187). Own probe: the favourite with 6 successes is stamped 1450, a task done once 1700, so the favourite goes first.

Fix: As proposed (highest stamp in the store plus one, for finish and both record_result calls). No test breaks.

**FLOW-17. The name of a row from an earlier task enters a later prompt, outside the screen data** confirmed, low.

The text of a Divergence carries the stored label (replayer.rs:61-79), diverge only cleans it (session.rs:3072-3078), and the note stands before the marked screen data. Own probe: 'A saved routine for this task stopped (control 'Episode 41: My diagnosis' not on screen)', and the row was nowhere else in the prompt. It breaks the rule at ARCHITECTURE.md:278; risky steps still go through the gate.

Fix: As proposed, for all three reasons that carry a label: missing, ambiguous and disabled. The existing tests only check how the note begins (session_flow.rs:841, sim replay.rs:158); nothing breaks.
