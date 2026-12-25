# Would the tests notice a broken line?

A test suite can pass and still not look at a line. This page says which lines of the Rust
core nobody looked at, what was done about them and what is left. It was measured by changing
the code: one small change at a time (`&&` becomes `||`, `<` becomes `<=`, a function always
returns `true`), then the tests run. If a test fails, somebody looks at that line. If all pass,
the line could break without anyone noticing.

The numbers are a picture of one state of the code and are not kept up to date. The goal is
not a percentage: it is that nothing that decides (ask or allow, refuse, who may approve, which
screen a yes is for, what is hidden) can break unseen.

## The numbers

Measured on commit `549924d8`, and jarvis-safety on `b31854b`. "Before" is with the tests
that were there, the slow ones included; "now" is with the ones written for this page as well.
A change that makes a test run without end counts as noticed.

| Crate | Changes | Set aside | Noticed | Ran too long | Not noticed before | Not noticed now | Looked at |
|---|--:|--:|--:|--:|--:|--:|--:|
| jarvis-safety | 5669 | 266 | 4025 | 64 | 1314 | 298 | all |
| jarvis-agent | 2927 | 196 | 2203 | 17 | 511 | 88 | all |
| jarvis-remote | 1140 | 162 | 909 | 2 | 67 | 17 | all |
| jarvis-runner | 508 | 85 | 370 | 1 | 52 | 13 | all |
| jarvis-voice | 562 | 4 | 505 | 7 | 46 | 8 | all |
| jarvis-memory | 417 | 19 | 345 | 5 | 48 | 11 | all |
| jarvis-observe | 1303 | 45 | 959 | 9 | 290 | 287 | no |
| jarvis-skills | 712 | 35 | 609 | 6 | 62 | 16 | all |
| jarvis-viewer | 1325 | 102 | 928 | 0 | 295 | 131 | all |
| jarvis-proto | 230 | 22 | 187 | 0 | 21 | 0 | all |
| jarvis-ffi | 670 | 340 | 294 | 0 | 36 | 15 | all |
| jarvis-backup | 331 | 49 | 279 | 0 | 3 | 3 | all |
| jarvis-wake | 520 | 76 | 409 | 1 | 34 | 34 | no |
| jarvis-sim | 2529 | 106 | 1238 | 10 | 1175 | 1175 | no |
| Sum | 18843 | 1507 | 13260 | 122 | 3954 | 2096 | |

### What was not run, and what was not looked at

- **jarvis-safety on the newer commit.** There only the quick tests from before ran: 1,206
  of 5,985 changes were not noticed. The tests written for this page and the slow ones were
  not run against that state, so the table shows the older one, where everything left was
  looked at. The slow tests did not run there either: some changes counted as "before" may be
  noticed by one of them.
- **jarvis-observe, jarvis-wake, jarvis-sim.** What is left there (287, 34 and 1,175) is
  counted, but nobody has looked at it line by line. In jarvis-observe it is mostly the
  building of the list (`compact.rs`, 102), what covers what (`cover.rs`, 60) and the
  keyboard's area (`layout.rs`, 59): that decides what Jarvis reads, so it comes first when
  somebody goes on. Two tests on the digest were written after the last run and are not in the
  numbers. jarvis-sim is a tool for tests.
- **Slow tests** (74 that take more than 1.6 seconds) ran at a smaller size, only against what
  the quick ones had missed, and not for jarvis-safety and jarvis-sim. 23 of them, which bound a
  time or compare two versions of the same code, were left out.
- **97 changes** (78 of them in jarvis-observe) were stopped after 25 seconds without a failure
  and count as not noticed.
- **Set aside:** what only prints for debugging, test fixtures, the generators of the bindings
  and code that is compared with a second version of itself.
- **Not changed at all:** constants, tables and code inside macros; `jarvis-llm` and
  `jarvis-testkit`. cargo-mutants itself does change constants: on jarvis-runner 12 such
  changes were missed, and nobody has looked at them.

## Mistakes in the code that this found

- **A key behind a name was not masked.** `KEY=sk-…`, `?key=AIza…`, `DB_PASSWORD=…` and keys
  inside links reached prompts and logs as they were. Fixed, with tests.
- Four functions that nothing called are gone.
- Reported to whoever works on the rules, not changed here: "see you at 8" and "gate 12" are
  taken for an amount of money; "Fr" is not known as a currency; the question about Return
  alone has a cut sentence; swiping a row asks more often than it has to.
- Small and still there: the note about a screen that is too deep begins with "Note: Note:",
  and the note at the end of a saved routine says that steps marked "(saved)" are done although
  the last of them may have failed.

## Holes that are closed now

Each of these lines could have been broken without a test failing.

- **What is asked.** That an amount could not be read; a message with numbers or money for an
  owner who relaxed the rules; Return on a keyboard whose Return key is unknown; a tool that
  names one app but reaches others; which total and which recipient the question names.
- **What a yes is for.** The same control, question and kind, on the same screen; a yes to
  passing something on is no yes to sending it; an app that is off limits by now is not brought
  back; questions that cannot name all places are asked in parts.
- **What is hidden.** A password field that says so by its kind or its flag alone; no screen
  text of a locked phone leaves the bridge; typed text in the live view is hidden by a single
  sign, and shown only right after a tap on a plain field; a link is named by its real host.
- **Which screen it was.** No text of a screen can pass for the next one in the digest, no
  password enters it, and the name that a question gives its screen was looked at by no test,
  though 575 of them used it.
- **Opposites.** "Turn on the lights" could have run the skill that turns them off: only the
  other direction was tested.
- **Other devices.** Progress goes only to a device that follows; losing one permission takes
  only what it showed; a cancelled code pairs nobody; a device refuses what does not fit.
- **The owner's words.** A text counts as heard before only when it begins with the earlier
  words; otherwise new words would have been swallowed.
- **Doing something twice.** A text is not typed a second time after a lock; a tool that did
  not answer is written down as such.

## Why the rest stays

Everything left in the crates below was looked at. A reason names the check in front when a
line is only a second one. Files and functions are given, not line numbers, because those move.

| Crate | Makes no difference | A second check behind another | Exactly at a limit | Only time or memory | Only words or drawing | Known and left |
|---|--:|--:|--:|--:|--:|--:|
| jarvis-safety | 97 | 48 | 61 | 62 | 0 | 30 |
| jarvis-agent | 26 | 14 | 22 | 1 | 13 | 12 |
| jarvis-remote | 11 | 2 | 1 | 1 | 0 | 2 |
| jarvis-runner | 0 | 11 | 2 | 0 | 0 | 0 |
| jarvis-voice | 4 | 0 | 2 | 2 | 0 | 0 |
| jarvis-memory | 7 | 2 | 2 | 0 | 0 | 0 |
| jarvis-skills | 11 | 2 | 1 | 0 | 2 | 0 |
| jarvis-viewer | 10 | 18 | 9 | 13 | 72 | 9 |
| jarvis-ffi | 2 | 3 | 0 | 0 | 1 | 9 |
| jarvis-backup | 2 | 0 | 0 | 0 | 1 | 0 |

### Makes no difference

**jarvis-safety**

- `classify.rs` `element_text`: A blank after the label is no word.
- `classify.rs` `read_targets`, `tap_point_uncached`, `many_controls` (3): A point that is no number lies in no frame.
- `classify.rs` `reacts_to_drag`: A wheel is an adjustable control, which the last arm says too.
- `classify.rs` `level`: No category is as severe as that bound.
- `classify.rs` `side_by_side`, `stacks_with` (2): Nothing divided by nothing is below every share.
- `classify.rs` `position`: The element is always one of the list.
- `evaluate.rs` `carry`: A category listed twice, or none, decides nothing where the list is read.
- `evaluate.rs` `grid_widths`: A cell is never beside itself, so starting at itself adds nothing.
- `evaluate.rs` `crossed_rows` (2): A cell without a width is too narrow either way.
- `evaluate.rs` `sends_slot`, `summarize_with` (3): A form without fields counts none.
- `evaluate.rs` `revealed_rows`, `crossed_rows` (4): A node's parent always stands before it in the tree, so the second check never decides.
- `evaluate.rs` `recipients_slot`, `fit_rows` (2): A text that was not cut is split into the same rows.
- `evaluate.rs` `what_is_sent` (2): A typing with Return is classified as Return anyway.
- `evaluate.rs` `recipient_cut`: Head and tail always add up to the room less three.
- `evaluate.rs` `what_is_sent` (5): One field alone has no order, and only the order uses this.
- `evaluate.rs` `alert_of`: The alert itself is no text.
- `evaluate.rs` `recipient_name_words`: The apostrophe before was trimmed already.
- `evaluate.rs` `compact_amounts`: The count starts at one, so it is never zero here.
- `evaluate.rs` `revealed_rows`: The two halves of the key share no bit.
- `evaluate.rs` `split_cut`: What is left after a cut is never longer than the last row.
- `evaluate.rs` `item_texts`: With one text the container that holds it holds all of them.
- `flow.rs` `home_menu_row`: A control without a raw node has no ancestors either.
- `flow.rs` `scan_chrome`: A host is read only when one single node looks like an address, so a second one of that frame cannot count.
- `flow.rs` `picker`: A picker's place is only ever set together with the app under it.
- `flow.rs` `home_menu_row`: The cell itself is no list.
- `flow.rs` `spotlight_app_icon`: The row itself is a cell, never a button.
- `flow.rs` `places_of`: Web views are listed in ascending order, each once.
- `gestures.rs` `shortened`: At exactly the limit both ways give the same length.
- `hit.rs` `scrolled_under`: A bar is no scrolling page.
- `norm.rs` `compat_fold`, `in_block`, `base_of`, `is_mark`, `is_emoji`, `expanded` (13): Letters below that bound are in no table either, so the shortcut only saves time.
- `phrases.rs` `max_risk`: Of two equal risks either is right.
- `redact.rs` `luhn`: A doubled digit is never exactly nine.
- `redact.rs` `labelled_secret_spans`: After a word the search goes on behind it, so it never stands inside one.
- `redact.rs` `key_spans`: Behind the end there is nothing to look at.
- `redact.rs` `entropy`: Gives every ASCII sign another slot, one each.
- `redact.rs` `card_spans`, `labelled_secret_spans`, `key_spans`, `words`, `code_spans`, `seed_spans` (6): Reading one place past the end finds nothing.
- `redact.rs` `card_spans`: The next place is always further than the first.
- `redact.rs` `labelled_secret_spans`: The sign before the value is never one of these.
- `redact.rs` `code_spans` (2): The word itself lies between the two bounds.
- `redact.rs` `card_spans`: Without a separator the next sign is no digit, or it would belong to the group.
- `sanitize.rs` `neutralize_keyword`: Reading one place past the end finds nothing.
- `sets.rs` `go`: A match that ends where it starts is empty.
- `sets.rs` `build_units`: A second separator beside one adds nothing.
- `sets.rs` `sym_of`: Digits and letters keep different numbers either way.
- `sets.rs` `build_units` (2): Each letter sets its own bit once.
- `sets.rs` `build_units`, `match_units` (3): Reading one place past the end finds nothing.
- `shape.rs` `links_in`: A link found twice is checked twice.
- `text.rs` `fold_styled`: 0x1D400 is a multiple of 52.
- `text.rs` `fold_letterlike`, `fold_upper_confusable` (13): The small letter of this sign folds to the same letter.

**jarvis-agent**

- `act.rs` `here`: An empty list for the unnamed app adds nothing to what is typed here.
- `dates.rs` `date`: A text of exactly ten characters is taken as a date in the next step anyway.
- `dates.rs` `hm`: The whole text has five characters and one colon, so one right length makes the other right.
- `dates.rs` `ymd` (3): The whole text has ten characters and two dashes, so two right lengths leave no room for a wrong third.
- `lenient.rs` `value`: Where no word stands an empty one is read, and the sign behind it is refused.
- `owner.rs` `show`: The loop ends at the end of the text either way: there is no character to read.
- `parser.rs` `placeholder_in`: A text with only one of the two brackets is no placeholder of an example.
- `parser.rs` `gives_two_values`: A value is never different from itself.
- `parser.rs` `interpret_object`: The place of a found name is always inside the list.
- `reply.rs` `pieces`: A piece always ends behind its beginning.
- `rounds.rs` `of`: The first of several equal controls gets a mark too, the same one at every look.
- `session.rs` `flow_targets`: The places of an action that touches nothing are every place on the screen, here and in the function behind it.
- `session.rs` `dispatch`: The task ends there; a blocked task counts against the routine whether the replay was ended before or not.
- `session.rs` `flow_for`: With one destination and none that only watches, both functions word it as "here".
- `session.rs` `on_confirm`: A first yes is kept only for the first-use question that follows it.
- `session.rs` `exact_value`: The node itself is found by the comparison before this one.
- `session.rs` `infer`: The request is built a second time with the same length.
- `tools.rs` `words`: Both the word and the tool's words are cut the same way, so two short stems still meet.
- `typing.rs` `arrived_inside` (2): An empty text, an empty field and a field that shows just the text are not found inside anything.
- `typing.rs` `common_start`: No common start is what is left over anyway.
- `typing.rs` `classify` (2): Two texts of one length of which one is part of the other are the same text, and that was compared before.
- `typing.rs` `check_typed`: With nothing in the field before, the rest is the whole text, compared already.

**jarvis-remote**

- `client.rs` `handle`: The next arm reports an unknown type the same way: the viewer decoder answers UnknownType for every type outside its list.
- `codec.rs` `from_hex`, `base32_encode`, `base32_decode` (3): The two halves have no bit in common, so | and ^ give the same number.
- `codec.rs` `push`: With nothing consumed, giving back zero bytes changes nothing.
- `hub.rs` `fail_capped`: A counter that is already zero is set to zero.
- `hub.rs` `receive` (2): Cannot happen: a buffer holds one whole record, so there is always room once complete records are taken out. A guard against an endless loop.
- `viewer.rs` `base64_encode`, `base64_decode` (3): The two halves have no bit in common, so | and ^ give the same number.

**jarvis-voice**

- `parse.rs` `parse_utterance`: One round past the last word finds no phrase and ends the loop.
- `parse.rs` `parse_utterance`: With no wake phrase the loop finds none either and the length stays 0.
- `session.rs` `reconcile`: The microphone button switches the wake word off first, so a push to talk never listens on the wake word's stream.
- `stream.rs` `hear`: While somebody speaks the share decides nothing: the text changed, whatever it holds.

**jarvis-memory**

- `intent.rs` `mark_fillers`: One round past the last word finds no phrase and ends the loop.
- `intent.rs` `mark_fillers`: Two different phrases of the same length cannot both start at the same word.
- `log.rs` `clamp`, `push` (2): Dropping zero entries changes nothing.
- `recorder.rs` `extract_slots` (2): Spans are whole words, so two different ones never touch: 'ends where the other begins' does not occur.
- `recorder.rs` `record_at`: The same function returns without recording for these actions a few lines further down.

**jarvis-skills**

- `matcher.rs` `match_slotted`: For the last slot both ways give the number of words.
- `matcher.rs` `match_literal`, `match_slotted` (4): No score comes near the exact one: words end at 800, slots at 980 of 1,000.
- `matcher.rs` `match_slotted`: The two parts share no bit.
- `schedule.rs` `minutes_since_last`: The day is taken modulo seven once more.
- `store.rs` `remove`: Every skill has its place in the second list.
- `text.rs` `mark_fillers`: The loop ends at the end of the list either way.
- `utterance.rs` `resolve_utterance`: An empty list has no first match and needs no choice.
- `workflow.rs` `plus`: The day is taken modulo seven once more.

**jarvis-viewer**

- `approval.rs` `element_mark`: A frame that has an area is finite.
- `delta.rs` `wire_version_1`: A version that is missing is as old as version 1 or older, both are read.
- `delta.rs` `apply_body`: Right after a new beginning no screen is held that could go.
- `delta.rs` `push_step` (2): There is never more than one step too many.
- `privacy.rs` `label`: A label of exactly the longest length is not cut either way.
- `privacy.rs` `key`: The two halves share no bit.
- `prompt.rs` `parse_element`: The core writes no other text there.
- `reducer.rs` `apply`: Only a command is answered with a result.
- `wire.rs` `wire_version_1`: A version that is missing is as old as version 1 or older, both are read.

**jarvis-ffi**

- `live_remote.rs` `stream_run`: The two halves share no bit.
- `viewer.rs` `viewer_wire_version`: The version is 1 today.

**jarvis-backup**

- `format.rs` `read`: The version is another one here, so it is greater or it is not.
- `part.rs` `version`: Every part has version 1 today.

### A second check behind another

**jarvis-safety**

- `classify.rs` `sign_in_words`, `element_risk_plain` (2): The reading by look-alike characters sees the same words.
- `evaluate.rs` `revealed_rows`: A cell without a frame fails the checks on shape and width that follow.
- `evaluate.rs` `revealed_rows`: A container and a loose button never share a list, so their keys cannot be mixed up.
- `evaluate.rs` `crossed_rows`: A drawn row in that band is found by the next check too.
- `evaluate.rs` `amount_facts` (2): A key or a field for a code is no amount field either.
- `evaluate.rs` `navigated_links`: A link that only one of the two tests knows is found in the text by the next step.
- `evaluate.rs` `submitted_link_text`: A text without a scheme is no link and does not come here.
- `evaluate.rs` `recipient_field_head`: A word of that list is neither a heading nor a qualifier, so the closed rule refuses the name anyway.
- `evaluate.rs` `display_name`: Control characters are gone after the text was cleaned.
- `evaluate.rs` `fact_candidate` (2): Keys and protected fields hold no heading, and fields were left out before.
- `evaluate.rs` `sent_amount_unclear`: Money on the screen makes the same send unclear right after.
- `evaluate.rs` `crossed_rows`: The height was checked against the shape just before.
- `evaluate.rs` `revealed_rows`, `shape_height` (4): The keyboard is in no list of an app, a button in a cell is left out again because the list's child is then a cell, and one without a frame is too narrow for a row.
- `evaluate.rs` `grid_widths`, `crossed_rows` (7): The pass over the whole list finds the same pairs, and a row that is too tall is refused later.
- `evaluate.rs` `crossed_rows`: The raw node already says whether it lies in a cell.
- `evaluate.rs` `other_slot` (2): The words beside a button are taken out again when they do not fit.
- `evaluate.rs` `alert_of` (2): The words of the label without their punctuation are compared as well.
- `evaluate.rs` `credential_pair` (2): Typing into a protected field is a credential before this is asked.
- `flow.rs` `menu_pager`: An item of a menu hands the selection on and asks for that reason.
- `gestures.rs` `capped` (2): The area a drag may use is cut to the screen before.
- `norm.rs` `word_intruder_in`: A digit is no letter, so the next arm says the same.
- `phrases.rs` `match_whole`, `match_label_read` (2): The reading by look-alike characters sees the same words.
- `redact.rs` `iban_spans` (2): A number longer than the longest is refused by the check itself.
- `sets.rs` `build_units` (2): A sign without look-alikes adds an empty set.
- `sets.rs` `build_units` (4): Digits are looked up by their value, not by this field.
- `text.rs` `fold_styled`: Digits of another drawing are folded once more by the next step.

**jarvis-agent**

- `dates.rs` `ymd`: The lengths of the three parts are checked next: no other text passes them.
- `lenient.rs` `array`, `object` (2): A comma too many is passed over by the next round.
- `parser.rs` `flatten`: The outer name of the action stands for it anyway.
- `parser.rs` `parse_model_output`: The reading of the whole reply passes over the same signs.
- `prompt.rs` `build` (3): The room for the screen is reckoned two tokens short, so the first text fits; behind it a request that does not fit is refused (does_not_fit).
- `reply.rs` `call_args`: A comma too many is passed over by the next round.
- `session.rs` `flow_for`: A touch on a screen Jarvis cannot read goes to that screen alone, so no other destination stands beside an undecidable one.
- `session.rs` `holds_exactly`: A password's value is never read, and typing into something that is no input is refused before.
- `session.rs` `follow_field`: A plain tap types nothing, so there is no field to follow.
- `session.rs` `propose`: A routine has no step that ends the task.
- `session.rs` `on_confirm`: Without the field's identity the input with the focus is taken, which is the field the text went into.

**jarvis-remote**

- `crypto.rs` `open_inner`: A frame shorter than its tag is refused by the cipher itself; the counter cannot reach its end (2^64 frames).
- `hub.rs` `session_finished`: The text is cleaned once more when it is told (finished_message).

**jarvis-runner**

- `message.rs` `screenshot_len`, `write_snapshot` (11): A few bytes more or less in the reckoned size of a picture; the 4 KiB kept free of every frame cover them.

**jarvis-memory**

- `recorder.rs` `record_at` (2): The same limit is checked again once the step is made, and a third time when the flow is kept; this one saves copying a name of megabytes.

**jarvis-skills**

- `matcher.rs` `highest_bit`, `match_slotted` (2): Too many places are taken for possible; the walk behind it finds no word there and gives no match.

**jarvis-viewer**

- `delta.rs` `feed`: Steps the phone no longer has are forgotten a few lines later.
- `delta.rs` `wire_screen` (3): The parts are chosen to fit before; this loop is for a mistake in that reckoning.
- `prompt.rs` `prompt_elements`: A line that is no row of the list is passed over by the reader of the rows.
- `reducer.rs` `steps_signature` (12): Every place that changes the steps says so itself.
- `reducer.rs` `is_secure_role`: The core's own rule hides the value of a password field by its role as well.

**jarvis-ffi**

- `viewer.rs` `next_instance` (2): A new view's first timeline has no step and no screen, and that begins a new stream as well.
- `viewer.rs` `event_for_viewer`: The live view itself draws and keeps nothing while the phone is locked.

### Exactly at a limit

**jarvis-safety**

- `classify.rs` `reacts_to_drag`: A slider exactly as high as it is wide.
- `classify.rs` `context` (2): Two elements with one number, which a listed screen never has.
- `classify.rs` `stacks_with`: Two frames that touch at exactly one line.
- `evaluate.rs` `sent_field`: A value of thousands of blanks shows nothing either way.
- `evaluate.rs` `clean_label`, `amount_facts`, `amount_alone`, `compact_amounts`, `summarize_with` (9): An amount in words has no value; only its place among amounts under 1 differs.
- `evaluate.rs` `clean_label` (3): An amount that ends or begins exactly at the cut stays whole either way.
- `evaluate.rs` `amounts_slot`: An equal amount takes no second place; only which entry of equal value stays differs.
- `evaluate.rs` `fact_screen`: At exactly 200 fields.
- `evaluate.rs` `link_place`, `action_line` (2): At exactly the longest host or text shown whole.
- `evaluate.rs` `planned_path`, `revealed_rows`, `grid_widths`, `shape_height`, `crossed_rows`, `same_row` and 4 more (23): Differs only at exactly the limit (a point or a tenth of it).
- `evaluate.rs` `fit_names`: How many names of places fit, at exactly the limit.
- `evaluate.rs` `selected_facts` (2): Only the order of options beside a key or a placeless number differs.
- `evaluate.rs` `what_is_sent` (4): Only which 200 of more than 200 fields are read for a press on nothing.
- `evaluate.rs` `presumed_money`: The form's own label is no text inside the form.
- `evaluate.rs` `where_on` (6): The side or part of the screen at exactly a third or a half.
- `flow.rs` `home_screen_mode`: Which of two signs names the screen when both are there.
- `norm.rs` `word_unknown` (2): A direction mark that is the first or the last sign of a word.

**jarvis-agent**

- `changes.rs` `volatile`: A line of text whose middle is exactly on the border of the status bar.
- `changes.rs` `describe_return`: One more or one less at the limit itself: at how many changes the list is cut, at how many characters an answer is too long, when an old step or a tool leaves the prompt.
- `commands.rs` `text_end`: A text view less than 32 points high is tapped 3 points further in.
- `lenient.rs` `open_key`: A reply cut off behind a colon that has no key before it.
- `lenient.rs` `object`: An object with a value and no key is refused either way, with another reason.
- `lenient.rs` `value` (2): One level of nesting or one opening brace more or less than the limit.
- `parser.rs` `parse_model_output`: A reply of exactly the longest length.
- `parser.rs` `millis`: Exactly 60 of a unit that was not said.
- `prompt.rs` `answer_problem`, `build` (3): One more or one less at the limit itself: at how many changes the list is cut, at how many characters an answer is too long, when an old step or a tool leaves the prompt.
- `reply.rs` `breaks_off`: A sentence of exactly the shortest length that is looked at.
- `reply.rs` `call_args`: An argument without a name before its sign is refused either way.
- `reply.rs` `pieces` (2): One level of nesting or one opening brace more or less than the limit.
- `rounds.rs` `mask`: Which characters between two digits belong to the number: 3a4 and 3b4 would read as the same number.
- `session.rs` `ingest`, `place_for` (4): Another way to mix two numbers into the key of a screen; only a collision of two screens could show it.
- `tools.rs` `coerce`: Exactly nine quadrillion.

**jarvis-remote**

- `hub.rs` `enqueue`: The queue never holds more than its limit either way; at exactly the limit one more message fits or a snapshot is asked for.

**jarvis-runner**

- `channel.rs` `open`: Only an authentic frame that carries no message at all is this short; it is refused either way, here or by the message decoder.
- `message.rs` `plan_tree`: A tree that fills the byte budget exactly is sent whole or cut by its last node; both fit the frame, and a cut is flagged.

**jarvis-voice**

- `stream.rs` `hear` (2): Exactly one second of silence counts as a pause or not.

**jarvis-memory**

- `recorder.rs` `record_at` (2): Exactly at the limit of the text a flow may hold.

**jarvis-skills**

- `workflow_store.rs` `wait_that_leaves_too_little`: Exactly five minutes left for each step.

**jarvis-viewer**

- `delta.rs` `wire_screen`, `snapshot` (2): Exactly at the largest size of a piece.
- `privacy.rs` `key`: Another way to mix two numbers into the key of a remembered label.
- `reducer.rs` `add_step`, `swipe_caption`, `wait_caption` (6): One step fewer is kept, a drag of exactly half a point, a wait of exactly a second.

### Only time or memory

**jarvis-safety**

- `classify.rs` `too_soft`, `too_long`, `element_risk_plain`, `typing_unreadable`, `submit_risk`, `stacked_cards` (8): A cheap test first; the exact one follows.
- `classify.rs` `tap_point_in`: Whether a found element is remembered.
- `evaluate.rs` `screen_money`, `read_capped` (2): A text read twice says the same twice.
- `evaluate.rs` `folded_words`, `recipient_name_words` (2): Bounds how much of a name is read.
- `evaluate.rs` `fact_candidate`, `fact_screen` (10): Bounds the texts that are looked at on a very long page.
- `evaluate.rs` `revealed_rows` (2): Bounds the work on a page with very many rows.
- `evaluate.rs` `compact_amounts`, `amount_noted` (3): Only bounds how many entries are tried.
- `evaluate.rs` `ancestors`, `beside_password` (5): Only stops a walk over a tree whose parents run in a circle; none is built.
- `flow.rs` `of_node` (3): Only stops a walk over a tree whose parents run in a circle; none is built.
- `hit.rs` `near` (3): A cheap test first; the exact one follows.
- `hit.rs` `scrolled_under`, `top_path` (5): Only stops a walk over a tree whose parents run in a circle; none is built.
- `norm.rs` `piece` (3): Which slot of the memory holds a letter; the letter is compared before it is used.
- `phrases.rs` `join_spelled`, `match_tokens` (2): A shortcut for texts without single letters; the long way gives the same.
- `phrases.rs` `with_compiled` (4): Finds the same prepared table by its content, or prepares it again.
- `redact.rs` `card_spans` (2): A number of more than 19 digits is no card number anyway.
- `sets.rs` `with_trie`, `tries` (6): Finds the same prepared table by its content, or prepares it again.
- `text.rs` `has_money_in`: A cheap test first; the exact one follows.

**jarvis-agent**

- `evidence.rs` `any_tried`: Only spares the search: an empty list knows no step.

**jarvis-remote**

- `hub.rs` `viewer_update`: Skips encoding when nobody watches; without the check the loop over no watchers does nothing.

**jarvis-voice**

- `stream.rs` `holds` (2): Texts longer than any that is read are compared word for word only to save time.

**jarvis-viewer**

- `delta.rs` `same_gesture`, `same_element` (2): A place that is no number is sent once more with another change of the step.
- `delta.rs` `snapshot`: Old steps leave one at a time instead of a tenth.
- `live.rs` `after_change` (5): The list of step numbers is made anew although it is the same.
- `privacy.rs` `label`: Remembered labels are thrown away more often.
- `reducer.rs` `focused_input_secure`, `focused_field`, `target_node` (3): How many nodes of a huge tree are looked at.
- `wire.rs` `step_index`: A step is looked for in the whole list instead of at its place.

### Only words or drawing

**jarvis-agent**

- `changes.rs` `describe_return`, `besides_the_field` (4): How a sentence reads: which element a change is told by, the word new, the words behind a cut list, the correction for the only element.
- `prompt.rs` `right_form`, `steps_list`, `typing_failed`, `guidance` (6): How a sentence reads: which element a change is told by, the word new, the words behind a cut list, the correction for the only element.
- `session.rs` `propose` (2): Whether a question's summary says how often the step was repeated while Jarvis waits.
- `session.rs` `verify_clear`: Which of two results is told for a field that does not show its text.

**jarvis-skills**

- `skill.rs` `parse_trigger` (2): A closing brace before the opening one is refused either way, in other words.

**jarvis-viewer**

- `approval.rs` `mark_for` (2): The words under the picture when a question has no control to outline.
- `cursor.rs` `ease`, `glide_ms`, `fraction`, `pose` (7): Where and how the live view draws the cursor and the screen, and how its replay moves; nothing is decided by it.
- `geometry.rs` `is_finite`, `distance`, `is_usable`, `is_landscape`, `smin`, `has_area` and 5 more (42): Where and how the live view draws the cursor and the screen, and how its replay moves; nothing is decided by it.
- `live.rs` `position_text` (2): The words Step 2 of 3 under the live view, a screen's title without a name, the words while it waits for a yes.
- `live.rs` `in_view`, `screen_size` (3): Where and how the live view draws the cursor and the screen, and how its replay moves; nothing is decided by it.
- `reducer.rs` `app_name`: An app known without a name is shown without one instead of by its id.
- `reducer.rs` `kind`, `swipe_caption` (2): How a part of the screen is tinted, how a drag straight down is named.
- `replay.rs` `elapsed_ms`, `step_forward`, `scrub_fraction`, `toggle_play`, `index_in` (8): Where and how the live view draws the cursor and the screen, and how its replay moves; nothing is decided by it.
- `scene.rs` `make`, `needs_frames_for` (2): Where and how the live view draws the cursor and the screen, and how its replay moves; nothing is decided by it.
- `wire.rs` `display_name`, `caption` (2): The words Step 2 of 3 under the live view, a screen's title without a name, the words while it waits for a yes.
- `wire.rs` `is_idle`: Where and how the live view draws the cursor and the screen, and how its replay moves; nothing is decided by it.

**jarvis-ffi**

- `runner.rs` `empty_root`: The label on the root of a screen that could not be read; the app is named beside it.

**jarvis-backup**

- `routine.rs` `describe`: How a step on a control without a name is worded in the list the owner reads.

### Known and left

**jarvis-safety**

- `evaluate.rs` `debug_rows_hold_their_lines` (4): A check for debug builds, it changes nothing.
- `evaluate.rs` `evaluate_confined` (3): No product code calls this function (evaluate_confined), only tests.
- `hit.rs` `contests` (23): Only decides in two variants of the rule that tests measure; a real tap uses another.

**jarvis-agent**

- `prompt.rs` `beyond_estimate` (2): How many tokens the owner's words take beyond the estimate: matters only for another script in a window that is nearly full.
- `schema.rs` `same_length` (4): Only the lower bounds 1, 300 and 1000 are ever asked for (elements, a wait, a long press); the general rule stays for a new one.
- `state.rs` `eq` (6): Nothing compares two plans; the states of a session derive equality and need it.

**jarvis-remote**

- `crypto.rs` `drop` (2): Wiping a key on drop cannot be observed from safe Rust.

**jarvis-viewer**

- `approval.rs` `element_mark`: Closed since by a newer test of tests/approval.rs that names the row (runner_text_takes_labels_from_the_prompt_only).
- `delta.rs` `seq`, `cursor` (3): Removed: nothing called it.
- `privacy.rs` `len`, `is_empty` (4): A count that only tests ask for.
- `wire.rs` `step_before`: Removed: nothing called it.

**jarvis-ffi**

- `llm.rs` `local_models_built_in`, `warm_up`, `set_in_front`, `set_cpu_limits`, `cancel` (6): The model inside the app: needs llama.cpp built in and a model file; the tests of jarvis-llm check it.
- `remote.rs` `debug_poison`: A hook for the app's own tests.
- `session.rs` `debug_panic_on_next_step`: A hook for the app's own tests.
- `viewer.rs` `timeline_proto`: A hook for the app's own tests.

## How to run it again

On GitHub: Actions, "mutants", "Run workflow". Choose a crate, and files or more test crates
if you like. It runs on free Linux machines, at most eight at a time, and only by hand. The
summary and the artifacts list what was missed; `core/.cargo/mutants.toml` says what is set
aside. On your own machine:

```
cd core
cargo install cargo-mutants --locked --version 27.1.0
cargo mutants --package jarvis-voice --file jarvis-voice/src/stream.rs
```

The numbers here come from the list of cargo-mutants, but were run another way to save time:
all changes were built into one program and switched on one at a time, and each ran only
against the tests that reach it. On jarvis-runner both ways agreed, constants aside.

How to judge a change that no test notices: write a test with an input that a person
understands (a screen, an answer) and the decision that is expected; one strong test is better
than one for each change. If the code makes no difference, remove it. If it is a second check,
say which one stands in front. The tests written for this page are in files named `strength`.

## File by file

| File | Changes | Set aside | Noticed | Ran too long | Not noticed before | Not noticed now |
|---|--:|--:|--:|--:|--:|--:|
| safety/actuation.rs | 3 | 1 | 1 | 0 | 1 | 0 |
| safety/app.rs | 92 | 6 | 82 | 1 | 3 | 0 |
| safety/approval.rs | 57 | 3 | 43 | 0 | 11 | 0 |
| safety/budget.rs | 26 | 1 | 23 | 0 | 2 | 0 |
| safety/classify.rs | 580 | 23 | 455 | 5 | 97 | 24 |
| safety/confine.rs | 14 | 1 | 13 | 0 | 0 | 0 |
| safety/evaluate.rs | 2239 | 76 | 1442 | 10 | 711 | 143 |
| safety/first_use.rs | 22 | 1 | 20 | 0 | 1 | 0 |
| safety/flow.rs | 534 | 33 | 412 | 0 | 89 | 11 |
| safety/gate.rs | 42 | 7 | 30 | 0 | 5 | 0 |
| safety/gestures.rs | 117 | 6 | 102 | 0 | 9 | 3 |
| safety/hit.rs | 263 | 20 | 170 | 0 | 73 | 32 |
| safety/lib.rs | 4 | 1 | 3 | 0 | 0 | 0 |
| safety/norm.rs | 246 | 58 | 158 | 0 | 30 | 19 |
| safety/phrases.rs | 85 | 9 | 66 | 0 | 10 | 9 |
| safety/redact.rs | 410 | 2 | 317 | 30 | 61 | 19 |
| safety/sanitize.rs | 92 | 0 | 81 | 8 | 3 | 1 |
| safety/sets.rs | 275 | 4 | 213 | 9 | 49 | 20 |
| safety/shape.rs | 207 | 4 | 153 | 1 | 49 | 1 |
| safety/text.rs | 306 | 8 | 191 | 0 | 107 | 16 |
| safety/validate.rs | 55 | 2 | 50 | 0 | 3 | 0 |
| agent/act.rs | 51 | 12 | 21 | 1 | 17 | 1 |
| agent/changes.rs | 102 | 5 | 76 | 0 | 21 | 6 |
| agent/commands.rs | 111 | 8 | 60 | 0 | 43 | 1 |
| agent/dates.rs | 91 | 0 | 81 | 0 | 10 | 6 |
| agent/evidence.rs | 44 | 2 | 41 | 0 | 1 | 1 |
| agent/history.rs | 19 | 2 | 16 | 0 | 1 | 0 |
| agent/lenient.rs | 150 | 7 | 122 | 4 | 17 | 7 |
| agent/owner.rs | 102 | 0 | 96 | 1 | 5 | 1 |
| agent/parser.rs | 261 | 16 | 210 | 0 | 35 | 7 |
| agent/profile.rs | 44 | 3 | 39 | 1 | 1 | 0 |
| agent/prompt.rs | 152 | 4 | 124 | 1 | 23 | 14 |
| agent/reply.rs | 160 | 8 | 119 | 9 | 24 | 6 |
| agent/rounds.rs | 108 | 6 | 86 | 0 | 16 | 2 |
| agent/schema.rs | 61 | 4 | 52 | 0 | 5 | 4 |
| agent/session.rs | 1188 | 114 | 833 | 0 | 241 | 18 |
| agent/state.rs | 9 | 0 | 3 | 0 | 6 | 6 |
| agent/tools.rs | 67 | 2 | 47 | 0 | 18 | 2 |
| agent/typing.rs | 207 | 3 | 177 | 0 | 27 | 6 |
| remote/announce.rs | 12 | 6 | 6 | 0 | 0 | 0 |
| remote/client.rs | 76 | 14 | 61 | 0 | 1 | 1 |
| remote/codec.rs | 169 | 31 | 134 | 0 | 4 | 4 |
| remote/crypto.rs | 135 | 32 | 93 | 0 | 10 | 3 |
| remote/error.rs | 2 | 1 | 1 | 0 | 0 | 0 |
| remote/hub.rs | 466 | 37 | 389 | 2 | 38 | 6 |
| remote/message.rs | 22 | 3 | 14 | 0 | 5 | 0 |
| remote/pairing.rs | 32 | 13 | 19 | 0 | 0 | 0 |
| remote/permissions.rs | 9 | 0 | 9 | 0 | 0 | 0 |
| remote/store.rs | 82 | 15 | 64 | 0 | 3 | 0 |
| remote/text.rs | 26 | 0 | 26 | 0 | 0 | 0 |
| remote/viewer.rs | 109 | 10 | 93 | 0 | 6 | 3 |
| runner/channel.rs | 104 | 25 | 72 | 0 | 7 | 1 |
| runner/crypto.rs | 61 | 14 | 44 | 0 | 3 | 0 |
| runner/frame.rs | 18 | 0 | 18 | 0 | 0 | 0 |
| runner/lib.rs | 10 | 10 | 0 | 0 | 0 | 0 |
| runner/message.rs | 268 | 36 | 189 | 1 | 42 | 12 |
| runner/wire.rs | 47 | 0 | 47 | 0 | 0 | 0 |
| voice/parse.rs | 137 | 1 | 121 | 7 | 8 | 2 |
| voice/phrases.rs | 22 | 0 | 20 | 0 | 2 | 0 |
| voice/session.rs | 332 | 3 | 307 | 0 | 22 | 1 |
| voice/stream.rs | 71 | 0 | 57 | 0 | 14 | 5 |
| memory/flow.rs | 42 | 2 | 38 | 0 | 2 | 0 |
| memory/intent.rs | 125 | 4 | 107 | 5 | 9 | 2 |
| memory/log.rs | 24 | 1 | 18 | 0 | 5 | 2 |
| memory/profile.rs | 36 | 2 | 33 | 0 | 1 | 0 |
| memory/recorder.rs | 82 | 1 | 58 | 0 | 23 | 7 |
| memory/replayer.rs | 32 | 4 | 24 | 0 | 4 | 0 |
| memory/store.rs | 76 | 5 | 67 | 0 | 4 | 0 |
| observe/compact.rs | 508 | 11 | 396 | 0 | 101 | 101 |
| observe/cover.rs | 136 | 10 | 66 | 0 | 60 | 60 |
| observe/diff.rs | 25 | 0 | 22 | 0 | 3 | 3 |
| observe/digest.rs | 112 | 6 | 76 | 2 | 28 | 25 |
| observe/fingerprint.rs | 20 | 1 | 16 | 0 | 3 | 3 |
| observe/layout.rs | 228 | 8 | 161 | 0 | 59 | 59 |
| observe/lookup.rs | 6 | 3 | 3 | 0 | 0 | 0 |
| observe/render.rs | 136 | 1 | 116 | 5 | 14 | 14 |
| observe/runner_text.rs | 79 | 5 | 61 | 2 | 11 | 11 |
| observe/yields.rs | 53 | 0 | 42 | 0 | 11 | 11 |
| skills/error.rs | 2 | 2 | 0 | 0 | 0 | 0 |
| skills/matcher.rs | 196 | 7 | 158 | 0 | 31 | 8 |
| skills/run.rs | 77 | 13 | 57 | 3 | 4 | 0 |
| skills/schedule.rs | 48 | 3 | 44 | 0 | 1 | 1 |
| skills/skill.rs | 91 | 1 | 87 | 0 | 3 | 2 |
| skills/store.rs | 81 | 1 | 74 | 0 | 6 | 1 |
| skills/text.rs | 68 | 3 | 60 | 3 | 2 | 1 |
| skills/utterance.rs | 9 | 1 | 7 | 0 | 1 | 1 |
| skills/workflow.rs | 41 | 1 | 36 | 0 | 4 | 1 |
| skills/workflow_store.rs | 99 | 3 | 86 | 0 | 10 | 1 |
| viewer/approval.rs | 50 | 16 | 30 | 0 | 4 | 4 |
| viewer/cursor.rs | 68 | 3 | 58 | 0 | 7 | 7 |
| viewer/delta.rs | 250 | 23 | 142 | 0 | 85 | 16 |
| viewer/geometry.rs | 239 | 1 | 196 | 0 | 42 | 42 |
| viewer/live.rs | 46 | 3 | 28 | 0 | 15 | 10 |
| viewer/privacy.rs | 90 | 2 | 70 | 0 | 18 | 8 |
| viewer/prompt.rs | 36 | 2 | 32 | 0 | 2 | 2 |
| viewer/reducer.rs | 238 | 17 | 150 | 0 | 71 | 26 |
| viewer/replay.rs | 84 | 0 | 76 | 0 | 8 | 8 |
| viewer/scene.rs | 39 | 3 | 34 | 0 | 2 | 2 |
| viewer/shown.rs | 26 | 10 | 16 | 0 | 0 | 0 |
| viewer/wire.rs | 159 | 22 | 96 | 0 | 41 | 6 |
| proto/action.rs | 12 | 0 | 12 | 0 | 0 | 0 |
| proto/compact.rs | 33 | 3 | 15 | 0 | 15 | 0 |
| proto/geometry.rs | 61 | 3 | 57 | 0 | 1 | 0 |
| proto/policy.rs | 14 | 5 | 9 | 0 | 0 | 0 |
| proto/runner.rs | 28 | 3 | 25 | 0 | 0 | 0 |
| proto/session.rs | 20 | 4 | 16 | 0 | 0 | 0 |
| proto/task.rs | 3 | 0 | 3 | 0 | 0 | 0 |
| proto/tool.rs | 9 | 0 | 6 | 0 | 3 | 0 |
| proto/ui.rs | 50 | 4 | 44 | 0 | 2 | 0 |
| ffi/api.rs | 21 | 4 | 13 | 0 | 4 | 0 |
| ffi/backup.rs | 28 | 13 | 15 | 0 | 0 | 0 |
| ffi/convert.rs | 181 | 130 | 49 | 0 | 2 | 0 |
| ffi/guard.rs | 3 | 1 | 2 | 0 | 0 | 0 |
| ffi/lib.rs | 3 | 3 | 0 | 0 | 0 | 0 |
| ffi/live_remote.rs | 13 | 4 | 7 | 0 | 2 | 1 |
| ffi/llm.rs | 27 | 20 | 1 | 0 | 6 | 6 |
| ffi/remote.rs | 117 | 32 | 75 | 0 | 10 | 1 |
| ffi/runner.rs | 10 | 8 | 1 | 0 | 1 | 1 |
| ffi/runner_channel.rs | 36 | 18 | 18 | 0 | 0 | 0 |
| ffi/session.rs | 21 | 9 | 11 | 0 | 1 | 1 |
| ffi/skills.rs | 45 | 13 | 32 | 0 | 0 | 0 |
| ffi/viewer.rs | 60 | 36 | 16 | 0 | 8 | 5 |
| ffi/voice.rs | 19 | 15 | 4 | 0 | 0 | 0 |
| ffi/wake.rs | 16 | 7 | 9 | 0 | 0 | 0 |
| ffi/workflows.rs | 70 | 27 | 41 | 0 | 2 | 0 |
| backup/collect.rs | 26 | 10 | 16 | 0 | 0 | 0 |
| backup/crypt.rs | 56 | 8 | 48 | 0 | 0 | 0 |
| backup/format.rs | 99 | 19 | 79 | 0 | 1 | 1 |
| backup/part.rs | 28 | 4 | 23 | 0 | 1 | 1 |
| backup/restore.rs | 50 | 4 | 46 | 0 | 0 | 0 |
| backup/routine.rs | 46 | 4 | 41 | 0 | 1 | 1 |
| backup/scan.rs | 26 | 0 | 26 | 0 | 0 | 0 |
| wake/gate.rs | 34 | 0 | 29 | 0 | 5 | 5 |
| wake/math.rs | 61 | 0 | 58 | 0 | 3 | 3 |
| wake/mel.rs | 105 | 6 | 97 | 0 | 2 | 2 |
| wake/model.rs | 124 | 11 | 101 | 0 | 12 | 12 |
| wake/net.rs | 144 | 55 | 89 | 0 | 0 | 0 |
| wake/spotter.rs | 52 | 4 | 35 | 1 | 12 | 12 |
| sim/app.rs | 3 | 0 | 0 | 0 | 3 | 3 |
| sim/bench/budget.rs | 58 | 4 | 17 | 0 | 37 | 37 |
| sim/bench/fixtures.rs | 38 | 2 | 33 | 0 | 3 | 3 |
| sim/bench/gen.rs | 148 | 3 | 75 | 3 | 67 | 67 |
| sim/bench/memory.rs | 43 | 2 | 26 | 0 | 15 | 15 |
| sim/bench/mod.rs | 35 | 1 | 16 | 3 | 15 | 15 |
| sim/bench/report.rs | 70 | 3 | 1 | 0 | 66 | 66 |
| sim/bench/stages.rs | 92 | 8 | 10 | 0 | 74 | 74 |
| sim/bench/stats.rs | 37 | 4 | 14 | 0 | 19 | 19 |
| sim/builtin.rs | 19 | 7 | 12 | 0 | 0 | 0 |
| sim/cli.rs | 84 | 5 | 60 | 1 | 18 | 18 |
| sim/driver.rs | 51 | 2 | 34 | 0 | 15 | 15 |
| sim/engine.rs | 218 | 2 | 123 | 0 | 93 | 93 |
| sim/eval.rs | 75 | 3 | 26 | 0 | 46 | 46 |
| sim/expr.rs | 185 | 11 | 140 | 2 | 32 | 32 |
| sim/faults.rs | 18 | 0 | 10 | 0 | 8 | 8 |
| sim/harness.rs | 9 | 3 | 2 | 0 | 4 | 4 |
| sim/http.rs | 53 | 6 | 33 | 1 | 13 | 13 |
| sim/human.rs | 19 | 8 | 9 | 0 | 2 | 2 |
| sim/input.rs | 112 | 0 | 91 | 0 | 21 | 21 |
| sim/ios26.rs | 666 | 4 | 191 | 0 | 471 | 471 |
| sim/local.rs | 19 | 2 | 0 | 0 | 17 | 17 |
| sim/main.rs | 1 | 0 | 0 | 0 | 1 | 1 |
| sim/model.rs | 78 | 1 | 48 | 0 | 29 | 29 |
| sim/phone.rs | 322 | 22 | 236 | 0 | 64 | 64 |
| sim/runner_text.rs | 10 | 0 | 10 | 0 | 0 | 0 |
| sim/screens.rs | 59 | 3 | 15 | 0 | 41 | 41 |
| sim/tools.rs | 7 | 0 | 6 | 0 | 1 | 1 |
