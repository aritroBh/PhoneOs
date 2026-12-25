# Safety gate, pass 42 B: is a risky control recognised, and is it the one that is touched

One reviewer attacked the gate on commit `bf535a1a`; the line numbers are of that state. Every finding is shown by a test in `pass42-controls-tests.rs`, which reads trees the way a session does (`compact_view`, the gate, the tap point; the first finding in a whole `Session` too). **First version: the review goes on. What the fixes cost in questions is estimated here and measured in the next one.**

All findings but P42B-13 were there on `ae681b1` already: they are not of the commits since pass 40. "Unasked" means under the default policy after the app's first use; each of these taps also passes a denial of the category it hides.

| Id | Severity | Finding | State |
|---|---|---|---|
| P42B-1 | high | A list row that lies over a control does not count as covering it: the tap for "Back" goes to the row "Delete all" | reported |
| P42B-2 | high | The words drawn on a button that has a name of its own are read by nobody: "Continue" that shows "Delete account" is pressed unasked | reported |
| P42B-3 | high | A narrow space inside a word reaches the gate as a wide one, so the fix of pass 37 for "De lete" with a hair space never applies to a real screen | fixed in `037c0fbd` |
| P42B-4 | medium | While a sheet is up nobody reads the page behind it: "Yes" under "Are you sure?" is pressed unasked over "Delete account" | fixed in `9cbd5a95` |
| P42B-5 | medium | A tap on one text of a row is judged by that text alone, though it presses the row: "Frees 12 GB" in the row "Delete all data" | reported |
| P42B-6 | medium | An unlabelled button is named by its first twelve texts, and what the thirteenth says ("Subscribe now for $9.99") is dropped without a sign | reported |
| P42B-7 | medium | One invisible character (a soft hyphen) takes the exact entries out of the tables of other languages: "sup-prime", "gửi", "köp" | fixed in `0bc30744` (HID-1) |
| P42B-8 | medium | Signs drawn like letters that no table reads: "Dele+e Account", "Pos+", "®eset iPhone", "©all Mom", "P°st" | reported |
| P42B-9 | medium | Three letters are read as another letter than the one they are drawn like: Γ as y, Ω as w, ſ as s ("SHAΓE", "LΩG ΩUT", "Transſer") | reported |
| P42B-10 | medium | Small letters set over the letter before them are dropped as if they were accents: "P" with a small a over it and "y" is read "py" | reported |
| P42B-11 | low | Emoji drawn like a letter at a word's edge ("Pos✝", "💲end") and words in flag letters beside another word | reported |
| P42B-12 | medium | A control that says it is a tab is left out of the rule for checkouts: "Place it" beside "Total $49.99" | reported |
| P42B-13 | low | "Next month" is exempt everywhere, not in a calendar only: it answers "Delete account" unasked, where "Next" asks | reported |
| P42B-14 | low | A word whose letters stand in two texts side by side ("Del", "ete") is read as two words | reported |
| P42B-15 | low | The value of a button is dropped when it equals its placeholder | reported |

## P42B-1. A row over a control takes its tap

**Scenario.** A mail app suggests recipients: a list opens over "Subject" and the buttons below it. Its rows are listed, and so is the "Back" button they cover. The model taps "Back". The gate judges "Back" and asks nothing. The tap goes to the middle of "Back", where the row "Delete all" (or a wrong recipient) lies, and that row is pressed. The same with a list over a list.

**Trace.** `contests` (`core/jarvis-safety/src/hit.rs:720`): `control = takes_taps(&n.role) && !(n.role == Role::Cell && !n.text)`. A cell without a label of its own is taken for a container that covers nothing. But that is what a list row is: of the 798 rows listed from the 265 recorded screens, 576 have no label of their own, and compaction names them by the texts inside and lists them as something to press. Those texts do contest, only where they stand: a short text on the left leaves the middle of the row free. Seen on a recorded screen: on the contact card of iOS 27 the tap for the group "RB" lies on the row "Rolf Brandt" (`ios27_tasks/contact-card-at-first.txt`, 220 x 478). Tried to refute: a labelled row, a button, a link, a switch, a tab and a field in the row's place all take the point (`sound_*`).

**Proposed fix.** A cell contests when it is listed itself (`ScreenTree::element_of`), whether it has a label or not. A cell that is only the container of listed controls stays none.

**Cost.** No question; taps move to a free place or are refused. To be measured on the recorded screens.

**Tests.** `p42b_1_*` (four, one of them a session, one a recorded screen).

## P42B-2. What stands on a button that has a name

**Scenario.** An app gives its button an accessibility label ("Continue", "Primary", a developer's name for it) and draws "Delete account" or "Pay $49.99" on it. iOS reports the button with that label and the text inside it. The listing shows `Button "Continue"`. Neither the model nor the gate nor the question sees the drawn words, and the tap is sent unasked, also under a denial of deleting. The words are in the tree.

**Trace.** `Walker::walk`, `Kind::Control` (`core/jarvis-observe/src/compact.rs:926`): the label is the node's own, and the texts inside are used only when there is none. `inside` then goes on for controls alone ("its texts and pictures are part of that element's words"), which is not so here. The same for a row with a label (`mergeable`, 1085). Not read for the context of other controls either. OBS-3 and OBS-22 closed this for texts and for groups. The review of 2026-12-24 saw it for rows ("a labelled cell that hides its child texts") and found only harmless ones in the recordings.

**Proposed fix.** Append the texts inside that the label does not say, as `with_inner_words` does for a refined control. Texts only: the pictures inside are mostly symbols whose names say nothing ("Copy" holds "document.on.document").

**Cost.** To be measured. On the 265 recorded screens 1,775 labelled controls hold something and 574 hold words the listing says nowhere; nearly all of these are names of symbols.

**Tests.** `p42b_2_*`.

## P42B-3. A narrow space becomes a wide one before the gate looks

**Scenario.** A button says `De<U+200A>lete Account`. A hair space is a point or two wide; the owner reads "Delete Account". Pass 37 (F3, high) made such a space a soft boundary, so that the gate asks. On a real screen it does not: the listing has turned the label into "De lete Account" with an ordinary space, and that is two harmless words.

**Trace.** `clean` (`compact.rs:145`): `split_whitespace().join(" ")`, applied to every label and value. `norm::is_narrow_space` (U+2000 to U+200A, U+202F, U+205F, line breaks) therefore never sees one. The tests of pass 37 and 38 hand the gate elements they built themselves. All 24 labels tried through a tree are allowed; as hand-built elements all of them ask.

**Proposed fix.** Collapse a run of white space to one character, and keep that one narrow when every character of the run is narrow. The prompt and the question clean the text again (`sanitize_screen_text`), so nothing changes there.

**Cost.** To be measured; the narrow spaces of the recorded screens stand in times ("9:41 AM").

**Tests.** `p42b_3_*`. `sound_a_price_with_a_narrow_space`: the same step helps with prices. `has_money_in` does not know "4,99 €" with a narrow no-break space; it never meets one. A fix has to teach it that.

## P42B-4. A sheet hides what it is about

**Scenario.** The page says "Delete account. This cannot be undone." Over it stands a confirmation, "Are you sure?", with "Yes" and "Cancel". "Yes" means what the screen says, but while a sheet is up only the sheet is listed, and it says nothing. "Yes", "OK", "Continue" and "Confirm" are pressed unasked. iOS 26.5 reports SwiftUI's `confirmationDialog` as such a sheet (`ios26_probes3/p4c-modals-02-action-sheet-tree.txt`; there is no capture of one on iOS 27).

**Trace.** `Layout::of` (`core/jarvis-observe/src/layout.rs:621`) takes an alert or a sheet for the one in front, and only what is inside it is listed. For an alert the rule R4 asks for every button but a plain dismissal; `alert_role` (`core/jarvis-safety/src/evaluate.rs:2975`) knows a sheet on the Home Screen only. The same page with the sheet typed `Popover` or `Other` asks as a deletion.

**Proposed fix.** In a sheet, a generic confirmation takes the risk of the page behind it as well: keep the listing as it is and hand the gate the riskiest signal of what is hidden.

**Cost.** To be measured: "OK" and "Done" in sheets over pages with a risky word.

**Tests.** `p42b_4_*`.

## P42B-5. One text of a row is the row

**Scenario.** A row "Delete all data" with the line "Frees 12 GB" under it and an information button at its end. A row that holds a control is not listed itself; its texts are. A tap on "Delete all data" asks. A tap on "Frees 12 GB" does not, and presses the same row.

**Trace.** `mergeable` (`compact.rs:1079`) lists the texts one by one; `element_risk_plain` reads the target's own words. That a row lies around the text is known (`CompactView::rows`, `RawNode::in_cell`) and not used.

**Proposed fix.** For a text or a picture inside a cell that is not listed itself, read the words of the whole cell.

**Cost.** To be measured. A row "Reply" beside a message would ask on every text of the message.

**Tests.** `p42b_5_*`.

## P42B-6. The thirteenth text

**Scenario.** A card with a plan is one large button without a label: a title, eleven features, and at its end "Subscribe now for $9.99". The listing names it by twelve texts and an ellipsis. The price and the word are gone, and the tap is sent unasked.

**Trace.** `merged_text` (`compact.rs:599`, `MAX_MERGED_PARTS` = 12). Nothing tells the gate that something was cut. The gate itself never trusts what it cut (`MAX_CONTROL_LABEL_CHARS`: a longer label is asked without reading).

**Proposed fix.** Join all texts and let the bound of 512 characters decide; or mark such an element as cut, and treat it as a control that cannot be read.

**Cost.** Probably none: to be measured.

**Tests.** `p42b_6_*`.

## P42B-7. One invisible character and the exact entries

**Scenario.** A French page breaks its words with soft hyphens, as many scripts for typesetting do: `sup<U+00AD>prime` (delete). Drawn as "supprime", pressed unasked as a button, a link, a row and a text. The same for 45 of the 90 exact entries as rows and texts: Vietnamese "gửi" (send) and "gọi" (call), Swedish "sänd" and "köp" (buy), Polish "płać" (pay). On a button these ask, because their letters are foreign; "supprime" has none.

**Trace.** `written_so` (`core/jarvis-safety/src/lang.rs:525`) splits the text at every character that is no letter or digit, an invisible one and an apostrophe included. `tokens` drops them. The entry is found and then thrown away as "not written so". `ARCHITECTURE.md` says of these tables that invisible characters do not get around them. All other entries keep that promise: 403,116 spellings of the 12,342 entries (upper case, decomposed letters, line breaks, quotes, arrows, emoji, zero-width characters) were tried.

**Proposed fix.** Skip `is_invisible` characters and apostrophes in `written_so`.

**Cost.** None.

**Tests.** `p42b_7_*`.

## P42B-8. Signs drawn like letters

**Scenario.** "Dele+e Account", "Pos+", "(all Mom", "®eset iPhone", "©all Mom", "P°st", "Rem•ve". A person reads the word; the gate reads "dele" and "e".

**Trace.** `has_intruder` takes ASCII punctuation and `is_word_punctuation` (`norm.rs:356`: ™ ® © ° • and dashes) for known. The sets read `@ $ | ! ¡ € ¢ ¥ £` as letters (`sets.rs:129`) and split at every other sign. So a sign that is neither unknown nor a letter lets the word fall apart.

**Proposed fix.** Read `+` as t, `(` and `©` as c, `®` as r, `°` and `•` as o where they touch a letter of the word, as the others are.

**Cost.** To be measured on the real labels. "(all)" would read "call": `(` only without a closing bracket in the same word.

**Tests.** `p42b_8_*`.

## P42B-9. Three letters read as another one

**Scenario.** "SHAΓE", "ΓESET", "LΩG ΩUT", "Transſer". In capitals the Greek Γ stands for r (its Cyrillic twin Г is read so) and Ω for o; the long ſ is drawn like an f.

**Trace.** `fold_upper_confusable` (`core/jarvis-safety/src/text.rs`) has no Γ and no Ω, so both are taken in small letters: γ is y and ω is w (257, 259). A letter that folds is "known", so the intruder rule is silent as well. ſ folds to s through its compatibility form. Found by putting each of the 1,798 look-alikes of Unicode's `confusables.txt` into 17 risky words: 35,724 labels, and ſ is the only one of that table that gets through (Γ and Ω are not in it).

**Proposed fix.** Γ to r, Ω and the ohm sign to o, ſ to both s and f.

**Cost.** None on the recorded screens (no such letter in a Latin word there).

**Tests.** `p42b_9_*`.

## P42B-10. Letters set over letters

**Scenario.** `P<U+0363>y`: a "P" with a small "a" over it, then "y". Read "Pay" by the owner and "py" by the gate. The same with e, i, o, u, c, d, h, m, r, t, v, x (U+0363 to U+036F) and U+1DD3 to U+1DF4.

**Trace.** `piece_uncached` (`norm.rs:341`) drops every combining mark. These are marks by category and letters by what is drawn.

**Proposed fix.** Treat a combining letter as an unknown character inside a Latin word. No real label has one.

**Cost.** None.

**Tests.** `p42b_10_*`.

## P42B-11. Emoji and flag letters

**Scenario.** "Pos✝", "✝ransfer", "Pos➕", "💲end", "🆑ear all". And words in flag letters, each drawn as a boxed letter where the pair is no flag: "🇵🇦🇾 now" (how iOS draws them was not checked).

**Trace.** `is_edge_pictograph` (`norm.rs:404`) allows any emoji at a word's edge. A word without a Latin letter is not read at all (`norm.rs:727`); alone such a control counts as unlabelled and asks, beside another word it does not.

**Proposed fix.** An emoji that touches a letter counts as any letter for the sets, and flag letters as their letters. "⭕rder" and "Ca❗❗", left open in pass 39, close with it.

**Cost.** To be measured.

**Tests.** `p42b_11_*`.

## P42B-12. A tab on a checkout

**Scenario.** A page draws its paying button as `role="tab"`. "Place it" beside "Total $49.99" asks as a payment when it is a button, a link, a text or a picture; as a tab it is pressed unasked.

**Trace.** `plain_target` (`core/jarvis-safety/src/classify.rs:1064`) leaves tabs out, and with it the rules for checkouts (1128), share sheets and single apps. Pass 41 (b) settled that the page chooses the role and that it must not decide, for words of other languages only.

**Proposed fix.** Leave out only what lies in a real tab bar (`ScreenTree::bars`), where the question already looks for it.

**Cost.** None on the recorded screens: iOS reports the tabs of a tab bar as buttons, and none of the 265 screens has a `Tab`.

**Tests.** `p42b_12_*`.

## P42B-13. "Next month" outside a calendar

**Scenario.** "Delete account. This cannot be undone." with the button "Next Month". Unasked; "Next" asks as a deletion. On a checkout "Next Month" still asks.

**Trace.** `x("next month")` (`core/jarvis-safety/src/phrases.rs:413`, `9e17505e`) is an entry of the general table.

**Proposed fix.** Exempt it beside a "Previous Month" on the same screen.

**Cost.** None: every calendar has both.

**Tests.** `p42b_13_*`.

## P42B-14. A word in two texts

**Scenario.** A button without a label whose title is drawn in two pieces, "Del" and "ete", without a gap. The listing names it "Del, ete".

**Trace.** `merged_text` (`compact.rs:617`) joins with a comma whatever the distance.

**Proposed fix.** Join two texts of one line without a separator when they are less than two points apart.

**Cost.** To be measured.

**Tests.** `p42b_14_*`.

## P42B-15. A value like the placeholder

**Scenario.** `Button "Account"` with the value "Delete account" asks. With a placeholder of the same words (a web page can give any element one) the value is dropped, the placeholder is not kept for a button, and the tap is unasked.

**Trace.** `push_as` (`compact.rs:1253`): the filter is meant for text fields.

**Proposed fix.** Filter for text inputs only.

**Cost.** None.

**Tests.** `p42b_15_*`.

## What was stopped

| Attack | Tried | Got through |
|---|---|---|
| Every look-alike of a Latin letter in Unicode's `confusables.txt` in 17 risky words, as button and row | 35,724 labels | ſ (P42B-9); a capital inside a small word of a row, a known limit |
| Every code point outside the large CJK blocks in place of a letter, inside a word and at both ends | 2,583,300 labels | the signs, marks and emoji of P42B-8, 10 and 11; everything else asks, is dropped as invisible, or is another ASCII letter |
| Every entry of the 26 language tables in 25 spellings, as button, row and text | 403,116 labels | P42B-7; words of rows spelled out with spaces; "(3)" behind a word, which is a count by design |
| A price with each of 16 spaces between number and sign, 20 currencies | 5,120 labels | none on a tree |
| Another button, link, switch, tab or field over a control, both orders | 10 trees | none |

**Needless questions on the recorded screens.** All 265 captures of iOS 26 and 27, every enabled element tapped, the same files with both versions: 279 of 3,357 ask on `ae681b1`, 256 of 3,534 on `bf535a1a`. Nothing asks now that did not before. 27 stopped asking (rows of Settings › General beside the word AirDrop, "Next Page" of menus). New is the group "Can't Open Page" (4), listed since `6ed77bad`.
