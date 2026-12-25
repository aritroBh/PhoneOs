# Reading the screen: second reader, 2026-12-24

Somebody who did not write `observe.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `observe.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| OBS-14 | medium | Nothing after the first 500 characters of a text can ever be read, however far Jarvis scrolls | reported |
| OBS-15 | medium | Scrolling through a text taller than the screen counts as "nothing changed" and ends the task as stuck | fixed in `317ccc84` |
| OBS-16 | medium | A tap that only moves the focus to another field is reported as failed | fixed in `317ccc84` |
| OBS-17 | medium | Rows scrolled out of their list still cover what lies beside the list | fixed in `d65c32af` |
| OBS-18 | medium | A row that holds a horizontal list becomes one element, and its tap always opens the middle card | fixed in `6ed77bad` |
| OBS-19 | low | A labelled row that holds a button loses its own words: "Buy again", but of which order? | fixed in `76e0f58` |
| OBS-20 | low | The address field of Safari in landscape is refused as covered by its own inner field | fixed in `f252fe78` |
| OBS-21 | low | Controls inside an image or a sentence are never listed | fixed in `f252fe78` |
| OBS-22 | low | The words of a labelled group are lost when nothing below repeats them ("Total $49.99") | fixed in `6ed77bad` |

**OBS-14.** core/jarvis-agent/src/session.rs:735 (cap in core/jarvis-safety/src/sanitize.rs:12, MAX_SCREEN_TEXT_CHARS = 500). Medium. Nothing after the first 500 characters of a text can ever be read. Ran: a note as a TextView whose value is 3,000 characters long and ends with "Dentist on Tuesday at 10:30."; the task is "When is the dentist?". Every scroll shows the same first 500 characters, the prompt never holds the fact, and the task ends as Stuck. With 300 characters the fact is there. No action reads more of a text, and the cost is not in Known gaps (ARCHITECTURE 289 says only "cap length"). Fix: for a text over the cap, show the part that is on screen (from the frame for a tall text, from the indicator's percent for a text view), with an ellipsis on both sides. Scrolling then brings new text.

**OBS-15.** core/jarvis-observe/src/diff.rs:39 with core/jarvis-agent/src/session.rs:4994 and 3243. Medium. Scrolling through a text taller than the screen counts as no change. Ran as a session: a page with one StaticText 5,000 pt tall and the button "Agree" below it. Three scrolls really moved the page by 1,258 of 4,348 pt, but the model is told "failed: nothing changed (end of the list?)" while the screen says "more below; scroll down". The next scrolls end the task with "Stuck: the same action kept being chosen on an unchanged screen.", and Agree is never reached. Fix: for scroll and swipe, count a moved frame of the same element or a changed indicator percent as a change, and put it into the stuck key.

**OBS-16.** core/jarvis-observe/src/diff.rs:39 with core/jarvis-agent/src/commands.rs:555. Medium. A tap that only moves the focus is reported as failed. Ran as a session: keyboard up, "First name" focused, tap on "City". The next screen shows "City" (focused), but the history says "failed: nothing changed on screen". The model repeats the tap, gets "not done: repeated action", and a finished task ends as Failed ("Not confirmed: the last step failed"). Fix: a change of the focused text input counts as a change when a tap is verified.

**OBS-17.** core/jarvis-observe/src/compact.rs:1007-1048. Medium. Rows scrolled out of their list still cover what lies beside the list. Ran on p13h-uikit-01 with labelled cells and a Button "Continue" {{20, 474}, {400, 34}} under the table: "Continue" is refused by "Table row 7", of which 2 pt are visible, and the visible "Collection row 1" is refused by the invisible "Table row 8". With the captured unlabelled cells both can be tapped. Fix: cut the covers at the top and bottom of their scroller. Tried: both are tapped at their centre and ninth_fixes.rs passes; the oracle of tap_landing_property.rs needs the same rule.

**OBS-18.** core/jarvis-observe/src/compact.rs:586. Medium, synthetic tree. A table row that holds a horizontal list whose cards show StaticTexts becomes one element, "Blue, Kind of Blue, Thriller". Its tap goes to the middle of the row, so asking for "Blue" always opens "Kind of Blue". Fix: never merge a cell that holds a list with cells of its own. Tried: the three cards are listed separately.

**OBS-19.** core/jarvis-observe/src/compact.rs:599-625. Low, synthetic tree. A labelled cell that holds a control loses its own words. Cell "Order 1042, delivered, $49.99" with a Button "Buy again" is listed as the button alone, so the model cannot tell which order it belongs to. The label goes only into `context`, which is never shown. Fix: list the cell's label as text when no StaticText below it repeats it.

**OBS-20.** core/jarvis-safety/src/hit.rs:610 (refined_inner). Low, real capture p7-landscape-04. In landscape Safari, Button "Address" {{298, 10}, {360, 44}} is refused as covered by Inner(44), its own TextField "Address" with the same label and the same frame, because the rule accepts only an inner control of the same role. The address field cannot be tapped in landscape. Fix: also accept an inner control with the same label and the same frame when its role differs.

**OBS-21.** core/jarvis-observe/src/compact.rs:565-576. Low, synthetic trees. Controls inside an Image or a StaticText are never listed: Button "Close ad" inside Image "Banner", Link "Terms" inside a sentence. In the 142 captures only the text view of Safari's dialogs has this shape. Fix: descend into an Image or StaticText that holds an interactive node.

**OBS-22.** core/jarvis-observe/src/compact.rs:532-539. Low, synthetic tree. A labelled group's own words are lost when nothing below repeats them: Other "Total $49.99, 3 items" that holds only an Image is not listed, so the total is missing for the model and for the gate. Fix: list a group's label as text when no shown descendant carries words of its own.

## The findings in `observe.md`

**OBS-1. Compact date picker: no day can be chosen, because the popover's own dismiss region counts as covering the whole calendar** confirmed, high.

Ran on unmodified sources over the real capture p4d-controls-10. Only "dismiss popup" gets a tap point, (220, 637.3), which lies outside the popover {{83, 238.7}, {320, 332}}, so the tap closes the calendar. "Month" and all 31 days are refused as covered by Control(1), and tap_point on January 20 gives Err(Covered { target: 22, by: Control(1) }). No guard helps: hit.rs 568 lets a control contest in either document order. The region is a Button only in this capture. In the others (for example Safari's date input) it is an Other that comes before the popover, so days work there. The only test that uses this capture for the calendar (pass33_fixes.rs, f1_a_calendar_under_a_popover_keeps_its_drag) is about swipes, not taps.

Fix: As proposed: leave the node with the identifier PopoverDismissRegion out of `nodes` (compact.rs 1007) and keep its listing. Tried: all 32 controls get their centre, and a point outside the popover still names "dismiss popup". A web page cannot forge the identifier: ids of page elements do not appear in the captured trees. The fix is not enough for a date in another month: "Previous Month", "Next Month" and "Show year picker" are nested in Button "Month" and never listed (the known nesting gap), and the centre of "Month" (243, 273.5) hits none of them. They must be listed too before any date can be set.

**OBS-2. Photo picker: Cancel, Photos, Collections, Close and Learn More are refused as covered by the picker's own group and its duplicate** confirmed, high.

Ran on both real captures (p2-pickers-01 and -04). Cancel, Photos and Collections are refused by Node(32), Other "Photos" {{0, 72}, {440, 884}}. Close is refused by Node(47) and Learn More by Node(48), their own second copies. The bar exception does not apply, because the group is an ancestor of the scroller and not page content inside it. Single photos, Sort and Search can still be tapped. That the Add button of a multi-photo pick sits in the same bar remains an inference. The same cause shows in another real capture, p7-landscape-04: Other "Probe3 web" {{62, 20}, {832, 420}} covers Safari's tab strip button and pushes the tap points of Tabs, Share, New tab, Bookmarks and Back up to y 17.3.

Fix: As proposed: `text` is false for a labelled Other whose descendants show words of their own, and the subtree of an exact duplicate control is left out of `nodes`. Tried: all five picker buttons, the landscape tab strip button and the toolbar buttons get their proper points. Do not narrow it to an Other that holds a scroller, or the landscape case stays broken. A group without any words inside must keep contesting.

**OBS-3. The message of Safari's page dialogs is never listed: OK on "Delete your account?" is tapped without a question** confirmed, high.

Re-read the three real trees: the message is a StaticText id=SFDialogViewMessageText without label or value, and the words are on a TextView below it. compact.rs 565-571 never descends, so only the buttons and fields are listed. Ran the gate with the default policy on the real tree with nine messages. As it is today, OK is allowed for all nine. With the message listed, "Delete your account? This cannot be undone." asks Delete, "Place your order for $49.99?", "Send $200.00 to Kate Bell?" and "Transfer 200 EUR to Kate Bell?" ask Payment, "Cancel your subscription?" asks Purchase, "Leave this page?" asks AccountChange, "...delete 12 photos?" asks Delete, "Publish this post?" asks PublicPost, and the harmless "Probe confirm text" stays allowed. The existing test (probe3_fixes.rs 1282) uses only harmless texts.

Fix: As proposed, in Kind::Text (566) and Summaries::build (261): a StaticText without words of its own takes the first shown, not secure words below it. Tried: exactly the three dialog messages appear over the 142 captures and nothing else changes. One addition, not tried: leave the text views below SFDialogViewMessageText out of `inputs` (compact.rs 979 ff.). Otherwise the question also reads: The form holds: A field: "Delete your account? This cannot be undone." (not listed); '...' (empty).

**OBS-4. Small controls at the right edge of a scrolling page are always refused, because iOS's invisible scroll indicator counts as content drawn over them** confirmed, medium.

Ran on the real Safari page (p6a-01) with one added button. It is refused by Node(67) "Vertical scroll bar, 1 page" {{407, 62}, {30, 832}} for 24 x 24 with a 12-pt margin (y 560 and 700), 28 x 28 and 30 x 30 with 8, 32 x 32 with 4 and 20 x 20 with 16. Larger buttons or wider margins still get a point, but off their centre (44 x 44 with margin 0: 403.3). The indicator is there although nothing scrolls, and it spans the whole height, so the advice to scroll cannot help. No capture has such a button; the rest of the tree is real.

Fix: Set `text` to false for a scroll indicator. Tried with the label test: every button above is tapped at its centre. That test (digest.rs 211) knows only the English label and misses "0\u{a0}%", so better recognise the indicator by its shape: an Other child of its scroller, about 30 pt thick, value ending in %, holding exactly one unlabelled, childless Other 3 pt thick. All captured indicators have this shape (this variant is not tried). Use one shared function in digest.rs and in compact.rs at 1025, 1216 and 1298.

**OBS-5. A text that equals a neighbouring button's label is dropped: a keypad's display or the chosen option is invisible, and the tap reads "nothing changed"** confirmed, medium.

Ran in the real shape of p6c-webview-01. The keypad display is not listed; 0 to 5 gives changed false and an equal hash while the digest differs, and 5 to 55 gives changed true. In the language case "English" is not listed and the change to "German" gives changed false. session.rs 4994-5006 then reports "failed: nothing changed on screen". The keypad and the list are synthetic; that texts and buttons share one parent is real.

Fix: Leaving Button and Link out of `control_labels` altogether breaks jarvis-agent/tests/real_trees.rs 958 (real_wheels_slider_and_stepper_make_a_scroll_full), because the stepper's text is then listed before its button. Better, and tried: for Button and Link, drop the text only when its centre lies inside that control; keep the rule unchanged for all other roles. The display and the current choice are then listed, both changes are seen, and all of jarvis-observe and real_trees.rs pass on this point.

**OBS-6. A control that floats over a list is refused because rows scroll under it: Spotlight's field cannot be cleared, a floating Compose button never works** confirmed, high.

Ran `clear` on the real captures: example_com and example_com_134 give Err(Covered { target: 11, by: Control(10) }), settings_134 gives Control(11), search_key gives Control(12), and only spotlight_settings works. Compose over the real long list is refused by "Item 22". More real evidence: in safari_form/02.txt (Safari while a page loads) a focused, unlabelled TextView of the page refuses 12 of 13 of Safari's own controls, including Close and Back. I rate it higher than the reviewer: a floating button over full-width labelled rows is the main entry of many mail, calendar and social apps, and there the task cannot be done at any scroll position. That app case is synthetic; the Spotlight and Safari cases are real. "Either document order" is a documented choice (ARCHITECTURE 286), but this cost is written nowhere.

Fix: Tried a narrow form of the proposal in (scratch copy) (`native`, `passes_under`). For a target outside every bar and without a web-view ancestor, ignore a node that is page content of a page-sized scroller (at least 90 % wide and 50 % high) whose subtree ends before the target, with no modal ancestor and not in a later window. Refusals over the 142 captures fall from 113 to 97: exactly the four Spotlight fields and the twelve Safari controls. Compose is tapped at (392, 825). Targets inside a web view stay strict, so a page cannot use it. cover.rs must then pass the full tree, because ancestors are looked up, and the `reference` copy in hit.rs needs the same rule. It deliberately changes ninth_fixes.rs a_full_screen_or_floating_toolbar_is_no_system_bar, ios26.rs near 802 and the oracle of tap_landing_property.rs. I did not run the full suites with this variant. The owner of the rule has to decide.

**OBS-7. Rows outside their own list's visible area are listed as shown and tapped outside the list** confirmed, medium.

Ran on p13h-uikit-01. "Table row 7" is tapped at (220, 492.8) although the table ends at y 468.3. With a second table below it, that point lies on "Second row 1" {{0, 468.3}, {440, 53}}, while control_at still names "Table row 7". So the gate judges one row and the finger hits another. "Table row 8" is listed although nobody can see it, and "Collection row 6" is tapped at y 797.3 although its list ends at 796.3. The second table is my copy of the real one.

Fix: Clip to the ScrollView, Table, CollectionView and WebView ancestors, but only at their top and bottom. Clipping sideways as well, as proposed, breaks three tests of jarvis-agent/tests/revealed_row.rs: a row pulled aside to show its actions ({-164 to 36}) is cut to 20 pt and disappears ("no element Left row 1"). Tried with top and bottom only: rows 7 and 8 are gone, row 6 keeps its visible 25 pt and is tapped at 783.8, and revealed_row.rs passes. Clip the covers in `nodes` the same way (see missed). Only the oracle of tap_landing_property.rs then needs the same rule (seed 21); ninth_fixes.rs passes unchanged.

**OBS-8. A list row that shows no StaticText, image or control of its own disappears with everything in it** confirmed, medium.

Ran both cases. Of the shelf with three labelled cards only the next row is listed. "Steps, 8,432" in an unlabelled cell is not listed, and a cell with an identifier shows only "row.sleep". No other pass lists the lost content. The trees are synthetic: no capture holds a cell inside a cell. The neighbouring shape is just as wrong: with StaticTexts in the cards, the whole shelf becomes one element "Blue, Kind of Blue, Thriller", and a tap on it always hits the middle card.

Fix: Descend when the label is empty, whatever the role, and look for labelled descendants before the identifier stands in (587). Also never merge a cell that holds a list with cells of its own: descend into it. Tried all three together: the three cards are listed one by one in both shelf forms, both combined rows show their text, compact_rules.rs 693 still passes and the listings of the captures do not change. A tap accepts any listed element, so a row listed as Other can be tapped.

**OBS-9. The on/off state of Spotlight's settings rows is lost, and a tap that switched one reads as "nothing changed"** confirmed, low.

Ran on the real capture. "Silent Mode" is listed without a value; changing its nested value from 0 to 1 gives changed false and an equal hash, while the digest differs. A StaticText "Balance" with value "$42.00" is listed without the amount, and a change to "$41.00" is not seen. One correction: "Low Power Mode" lies under the keyboard in this capture (y 701 to 797) and is not listed at all, so the scenario holds for Silent Mode and Always On Display. That a tap switches the setting in place is an iOS fact that no capture shows.

Fix: As proposed. When a cell without controls is pushed, take the value of a shown nested node with the same label, and keep a StaticText's value when it differs from its label (658). Tried: "Silent Mode" shows value 0, "Always On Display" value 1, both changes are seen, and no other line of the 142 captures changes because of it.

**OBS-10. In landscape or full screen, a changed text in the top 54 points is not a change: the model is told nothing happened** confirmed, low.

Ran on the real landscape page. The counter's change counts with its centre at y 57 and 54.0 and does not count at 53.5, 53.0 and 47.0. No guard reads the app or the orientation. The harm is a wrong "failed: nothing changed on screen" and a possible second tap.

Fix: As proposed: apply the band only when app_bundle_id is SpringBoard's, in diff.rs 29-32 and in changes.rs 46-49. `title()` in changes.rs 85 uses the same limit and needs the same condition. Tried in diff.rs and the filter of changes.rs: every position counts. The only test that then fails is status_bar_chrome_is_ignored_by_hash_and_diff, which puts a clock into an ordinary app and needs SpringBoard's id.

**OBS-11. The label of a wheel date picker is listed after its own wheels, so with two pickers it reads as the heading of the next one** confirmed, low.

Checked in three real captures. p4d-09 lists the wheels as [12] to [14] and "Probe wheel time" as [15]; p4d-12 has [6] to [8], then [9]; controls.txt has [4] to [6], then "Probe date" as [7]. reading_order sorts by the top edge, and the wheels report a taller frame than their container. Two pickers on one screen are the reviewer's copy, but the wrong order is real.

Fix: As proposed: cut a wheel's frame to its nearest picker or date picker container before reading_order. Tried: in all three captures the label now comes before its wheels, with the same tap points. Keep the container's box in the walker and not in the recursion state `State`: with the larger state, pass31_fixes.rs l1_every_walk_at_the_bound_runs_on_a_512_kb_stack overflowed its stack; with the box in the walker it passes.

**OBS-12. A wheel picker loses its name: two pickers look the same to the model** confirmed, low.

Ran on controls.txt: the list shows Picker "" value="Two", and "Probe choice" appears nowhere. A container's label goes only into `context`, which feeds the fingerprint and is never shown.

Fix: As proposed: a picker container with exactly one unlabelled wheel lends it its label, or else its identifier, as `inherit`. Tried: Picker "Probe choice" value="Two", and no other line of the captures changes because of it. Date pickers with several wheels keep their unlabelled wheels.

**OBS-13. With German number formatting the scroll position is part of the approval digest, so a standing approval can be voided without a visible change** confirmed, low.

Ran on the real German capture: "0\u{a0}%" to "1\u{a0}%" changes the digest, while "0%" to "1%" does not. It fails on the safe side: the owner is asked again, and nothing is sent without approval. That the position moves alone while a question is open is an inference.

Fix: As proposed: trim the end of the text after the percent sign is removed (digest.rs 230). Tried: both forms are now equal. The label test in the same function knows only English words, so a phone set to another language would probably miss the indicator altogether (no capture shows this). The recognition by shape described for the scroll indicator finding covers both.
