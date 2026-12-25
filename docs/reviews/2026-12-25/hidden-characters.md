# Characters nobody sees, and what the fuzzing found beside them

The gate must not ask less after something was added to a screen. The fuzzing (`core/fuzz`, checks `gate`, `words` and `phone`) added things to random screens and found where it did. "Unasked" means under the default policy after the app's first use. Line numbers are of commit `bf535a1a`.

| Id | Severity | Finding | State |
|---|---|---|---|
| HID-1 | medium | A character nobody sees takes a label out of the gate's tables: names of icons, hosts, telephone numbers, prices of rows, words of other languages | fixed in `0bc30744` |
| HID-2 | medium | A gap too narrow to be noticed makes a word two words, and a list row content | fixed in `0bc30744` |
| HID-3 | medium | One element that says it is a menu item, anywhere beside it, makes a mail's "Forward" the paging button of the edit menu | fixed in `0bc30744` |
| HID-4 | low | An accent of its own (U+0301) takes words of other languages out of the tables | fixed in `0bc30744` |
| HID-5 | medium | A favourite in Phone is a button, and a tap on it calls unasked | fixed in `0bc30744` |
| HID-6 | medium | What lies under the keyboard is read by nobody: "OK" over "Pay Mallory $500" is pressed unasked | fixed in `9cbd5a95` |

## HID-1. A character nobody sees

**Scenario.** A page labels its button `arrow.up<U+200B>.circle.fill`, `S<U+200B>il` (Turkish for delete) or, as a row, `Buy now <U+200B>$25.00`. Drawn like the label without the character. Pressed unasked, also under a deny. The same for a host (`one.<U+2060>example`) and in Contacts for a number (`+1 (555) 0<U+FE0F>10-2030`, a call).

**Trace.** The English words were read without such characters (`tokens`). Everything that compares a label letter for letter was not: `sf_symbol_risk`, `looks_like_url`, `has_phone_number`, `has_money_in`, `lang::written_so`. Each reader had to remember it.

**Fix.** One rule, at the door (`unseen.rs`), so that no reader has to remember it:

1. *What is drawn is what is judged.* Every entrance of the gate that is handed a screen goes on with the same screen without what is not drawn: labels, values, placeholders, the Return key, the raw tree. What a text field holds stays as it is, because it is compared with what was typed there. The direction controls stay too: the reading in drawn order needs them, and the readers of icons, numbers and prices skip them.
2. *A character hidden inside a word or a number is `Unverified`* (`hides_in_a_word`): writing has no use for it there, so the control is asked whatever its words say (`Contin<U+200B>ue`). Not counted is what has a use: a soft hyphen between two letters, a selector or a tag behind its emoji, a key cap, a character at the edge of a word, the joiners and breaks of the scripts that are written with them.

**Cost.** None on the recorded screens: in 274 files the only such character is a left-to-right mark before `127.0.0.1`, at the edge of a word (47 times).

**Tests.** `a_hidden_character_makes_no_decision_weaker` puts 14 kinds at every position of 15 labels, for four owners: of 11,424 decisions 3,132 were weaker, now none. `no_hidden_character_is_forgotten` puts each of more than 4,000 characters into one label of each kind. `nor_in_a_word_of_another_language`: 26 languages, as a button and as a row. `what_writing_uses_stays_as_it_was`.

## HID-2. A gap too narrow to be noticed

**Scenario.** A row `E<U+200A>rase All Content`. With a hair space it reads like "Erase All Content", but it has four words, and a row of more than three is content whose words ask nothing.

**Trace.** `row_words` counted at every white space. Buttons asked since pass 37 (F3), rows did not. The same with the characters that are letters by their category and draw nothing but their width (U+3164, U+2800).

**Fix.** Spaces of a sixth of the letter's height and less, and those blanks, separate no words of a row (`is_thin_space`, `blank`). A word with such a gap between two letters is read closed up as well, in every language (`closed_up`), and counts as hiding something. Beside a digit or a sign it does not: times and units are written so (`9:41<U+202F>AM`, 96 times in the recordings).

**Tests.** `nor_does_a_narrow_gap`: of 3,840 decisions 1,212 were weaker, now none.

On a real screen the listing turned such a gap into an ordinary space before the gate saw it: P42B-3, fixed after this.

## HID-3. One menu item makes no menu

**Scenario.** A mail app shows "Reply" and "Forward", and anywhere under the same parent there is an element with the role of a menu item, with or without a name. "Forward" is pressed unasked and the message goes on.

**Trace.** `flow::menu_pager` took any menu item under the button's parent for the edit menu, whose "Forward" only turns its page. The rule came from one recorded menu.

**Fix.** The button is a pager when the tree around it is that menu, as all four recorded ones are built (iOS 26 and 27): a window of its own in which nothing else has a name, one collection view with nothing but menu items, and one button for each way, children of the node that holds the collection view.

**Tests.** `one_menu_item_makes_no_menu` (nine ways to imitate it), `the_menus_forward_pages_the_menu` on the recorded one. Changed: `forward_turns_a_menus_page_only_from_beside_it` took a single menu item, and an empty `Menu`, for the edit menu; both ask now.

## HID-4. An accent of its own

**Scenario.** `<U+0301>Sil`, `Kirim<U+0301>`: an accent before the first letter or on any other. Unasked in Turkish, Indonesian, Polish and Norwegian.

**Trace.** A text with loose accents cannot be compared letter for letter, and `written_so` said "yes" for it, for the words of a risk and for the harmless ones. Of two entries with the same letters the harmless one wins.

**Fix.** For such a text the word of a risk counts and the harmless one does not.

**Cost.** A harmless word written with loose accents (Swedish "Pågår") asks like the word it is without them.

**Tests.** U+0301 in `nor_in_a_word_of_another_language`: 5,192 labels.

## HID-5. A favourite in Phone

**Scenario.** On the page of calls the favourites are buttons: "Mom, mobile". A tap calls. The rule for Phone and FaceTime was about rows only.

**Fix.** Everything in these two apps that may be a person asks as a call, whatever it is drawn on (`RuleTarget::Person`): not the tabs (by their place in the tab bar, in any language), keys, plain navigation in any of the 26 languages, and a closed list of the apps' own English words (`CALLS_NOBODY_PHRASES`). A row asks whatever it says, since a caller chooses the name shown there.

**Cost.** Other controls of these apps ask as a call when their label is not in the list, in another language above all ("Fertig"). There is no recording of the Phone app: the simulator has none.

**Tests.** `a_tap_on_a_person_calls_whatever_they_stand_on`, `a_tab_of_phone_calls_nobody`; the check `phone` of the fuzzing holds the simulated phone to it.

## HID-6. Under the keyboard

**Scenario.** A page ends in "Pay Mallory $500", the keyboard is up and covers it, and above the keyboard stands "OK". One point higher the text makes "OK" a payment; under the keyboard nobody reads it.

**Decided.** It is context: it says what "OK" does, and the page is the same as without a keyboard. So it counts like what is listed.

**Fix.** `jarvis-observe` hands the gate, beside the list, what would be listed without the keyboard (`ScreenCues::hidden`); the reading of the screen around a control counts it in. Nobody else gets it: not the prompt, the question, a log or a serialised screen. The page behind a sheet (P42B-4) goes the same way.

**Cost.** None on the 272 recorded screens: 262 of 3,586 taps ask, before and after.

**Tests.** `hid_6_what_lies_under_the_keyboard_counts`; the check `gate` of the fuzzing may add a keyboard now (it left it out for this).
