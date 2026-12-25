# Reading the screen: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. A second reader ran every finding again, corrected some of the proposed fixes and found OBS-14 to OBS-22: see [observe-second-reader.md](observe-second-reader.md), whose corrections count more. The listing of every captured screen is kept as text in `core/jarvis-observe/tests/snapshots/listing/`: each fix shows there what it changed.

| Id | Severity | Finding | State |
|---|---|---|---|
| OBS-1 | high | Compact date picker: no day can be chosen, because the popover's own dismiss region counts as covering the whole calendar | fixed in `a2a1f80e` (the days) and `f252fe78` (another month) |
| OBS-2 | high | Photo picker: Cancel, Photos, Collections, Close and Learn More are refused as covered by the picker's own group and its duplicate | fixed in `a2a1f80e`; the same in Safari in landscape is still open |
| OBS-3 | high | The message of Safari's page dialogs is never listed: OK on "Delete your account?" is tapped without a question | fixed in `32ea579` |
| OBS-4 | medium | Small controls at the right edge of a scrolling page are always refused, because iOS's invisible scroll indicator counts as content drawn over them | fixed in `a2a1f80e` |
| OBS-5 | medium | A text that equals a neighbouring button's label is dropped: a keypad's display or the chosen option is invisible, and the tap reads "nothing changed" | fixed in `6ed77bad` |
| OBS-6 | medium | A control that floats over a list is refused because rows scroll under it: Spotlight's field cannot be cleared, a floating Compose button never works | fixed in `710352f4` |
| OBS-7 | medium | Rows outside their own list's visible area are listed as shown and tapped outside the list | fixed in `d65c32af` |
| OBS-8 | medium | A list row that shows no StaticText, image or control of its own disappears with everything in it | fixed in `6ed77bad` |
| OBS-9 | low | The on/off state of Spotlight's settings rows is lost, and a tap that switched one reads as "nothing changed" | fixed in `6ed77bad` |
| OBS-10 | low | In landscape or full screen, a changed text in the top 54 points is not a change: the model is told nothing happened | reported |
| OBS-11 | low | The label of a wheel date picker is listed after its own wheels, so with two pickers it reads as the heading of the next one | fixed in `6ed77bad` |
| OBS-12 | low | A wheel picker loses its name: two pickers look the same to the model | fixed in `6ed77bad` |
| OBS-13 | low | With German number formatting the scroll position is part of the approval digest, so a standing approval can be voided without a visible change | fixed in `6ed77bad` |

## OBS-1. Compact date picker: no day can be chosen, because the popover's own dismiss region counts as covering the whole calendar

`core/jarvis-observe/src/compact.rs:1007`, high

**Scenario.** Real capture core/jarvis-agent/tests/fixtures/ios26_probes3/p4d-controls-10-compact-date-open-tree.txt (iOS 26.5, 440 x 956 pt). 1. The task needs a date; Jarvis taps the compact date picker and the calendar opens at {{83, 238.7}, {320, 332}}. 2. iOS reports Button "dismiss popup" id=PopoverDismissRegion {{0, 0}, {440, 956}} after the calendar (line 186 of the capture). 3. The model picks "Wednesday, January 20".

**What happens.** "Month" and all 31 days are listed with "(covered)", and every tap on them is refused. tap_point on the day is refused as well. Of the 33 controls only "dismiss popup" can be tapped, and that closes the calendar. The refusal and the prompt tell the model to scroll the control clear, which cannot work here. No date can be set with this control.

**What should happen.** The days and "Month" can be tapped. UIKit's dismiss region lies behind its popover, not over it.

**Proposed fix.** compact.rs 1007: do not push a node with the identifier PopoverDismissRegion into `nodes` (its listing stays as it is). Tried in a scratch copy: all refusals on this capture are gone and every jarvis-observe suite passes, including the 20,000 random screens of tap_landing_property.

**Test.** Run the sweep of core/jarvis-observe/tests/ios26.rs 499-547 (every listed enabled control has an uncontested tap point) over this capture too. It runs only over the ten ios26 fixtures today.

**Trace.** compact.rs 1007-1048 puts the region into `nodes` as a full-screen Button -> core/jarvis-safety/src/hit.rs 555 `control` is true -> 568 it contests every point, in either document order -> tap_spot finds no free point among the centre and the 25 grid points -> cover.rs marks the element "(covered)" -> core/jarvis-agent/src/commands.rs 158-160 PlanError::Covered -> session.rs 4870 ff. "not done: ... is covered by ..."; the owner is not asked and nothing else is tried. Output on unmodified sources: "date popover: 1 tappable, 32 refused"; tap_point on the day: Err(Covered(Covered { target: 22, by: Control(1) })). No test shows the opposite: probe3_fixes.rs f7a tests only the dismiss tap, and ARCHITECTURE 404/425 mention the region only for that tap and for swipes.

## OBS-2. Photo picker: Cancel, Photos, Collections, Close and Learn More are refused as covered by the picker's own group and its duplicate

`core/jarvis-observe/src/compact.rs:1025`, high

**Scenario.** Real captures ios26_probes3/p2-pickers-01-photo-picker-tree.txt and p2-pickers-04-photo-picker-runner-tree.txt. 1. An app opens the system photo picker. 2. The bar NavigationBar id=Photos {{0, 92}, {440, 62}} holds Button "Cancel" {{24, 96}, {36, 36}}, "Photos" and "Collections". After it the tree has a group Other "Photos" {{0, 72}, {440, 884}} that contains the photo grid (line 45). iOS also reports the "Private Access to Photos" group twice (lines 53 and 58), each with its own "Close" {{388, 162}, {30, 22}} and "Learn More...". 3. The model wants to cancel, change the tab or close the notice.

**What happens.** "Cancel", "Photos" and "Collections" are refused as covered by the unlisted group node. "Close" and "Learn More..." are refused as covered by their own second copy, which the listing drops as a duplicate. 5 of the 7 buttons cannot be tapped, by number or by tap_point. Scrolling does not help. Jarvis cannot leave the picker through its button. (The Add button of a multi-photo pick sits in the same bar; that is an inference, no capture shows it.)

**What should happen.** All seven buttons can be tapped. The group is a container around the grid, and a second copy of the same control is not a cover.

**Proposed fix.** compact.rs 1025: `text` is false for a labelled `Other` whose descendants show words of their own (the words inside still contest by their own frames). Also leave the subtree of a control that 1097-1115 drops as an exact duplicate within the same scroller out of `nodes`. Tried in a scratch copy with hit.rs unchanged: together with the fix for the date picker, refusals over all 142 captures fall from 113 to 70 of 1,861, both photo pickers are clear and every jarvis-observe suite passes. Cost: the empty padding of such a group no longer counts as a cover.

**Test.** The sweep of ios26.rs 499-547 over the two photo picker captures.

**Trace.** compact.rs 1025-1027 sets text=true for the group because it has a label -> hit.rs 494-520 `is_container` does not count an `Other` with children as a container -> 574-585 labelled content drawn after the target contests -> Err(Covered { by: Node(32) }) for the three bar buttons. The bar exception does not apply, because the group itself holds no page-sized scroller as its ancestor. For "Close" and "Learn More...": 1109-1114 drops the second copy from the listing, but `nodes` keeps it (raw nodes 47 and 48), so hit.rs 568 refuses the listed one. ARCHITECTURE 399 and probe3_fixes.rs f2 do not mention this; their "Cancel" test uses the contact picker, which works.

## OBS-3. The message of Safari's page dialogs is never listed: OK on "Delete your account?" is tapped without a question

`core/jarvis-observe/src/compact.rs:566`, high

**Scenario.** Real captures ios26_probes3/p6a-safari-page-07-js-confirm-tree.txt (lines 36-38), p6a-safari-page-10-js-prompt-tree.txt (36-38) and p6b-safari-inputs-13-basic-auth-tree.txt (from 36). 1. A page calls confirm("Delete your account? This cannot be undone."). 2. Safari shows the dialog. In the tree the message is StaticText id=SFDialogViewMessageText without label or value, which holds a TextView whose value and label are the message. 3. The model sees the dialog and answers it.

**What happens.** The listing is [1] Button "Cancel" [2] Button "OK" and Safari's own controls; the message is missing. The model answers a question that it cannot read. With the real tree and only the message replaced, the gate allows "OK" without asking for "Delete your account? This cannot be undone.", for "Place your order for $49.99?" and for "Send $200.00 to Kate Bell?". The basic-auth dialog lists User Name, Password and Sign In without "Your password will be sent unencrypted.".

**What should happen.** The message is listed as a StaticText. With the text listed, the same gate asks: Delete for the first message, Payment for the other two.

**Proposed fix.** compact.rs 566 (Kind::Text) and 261 (Summaries::build): a StaticText without a label and value of its own takes the first shown, not secure label or value of its descendants. Tried in a scratch copy: exactly three more lines over all 142 captures (the three dialogs) and every jarvis-observe suite passes. Note for the fixer: "Leave this page?" then asks AccountChange.

**Test.** For each of the three captures: a listed StaticText contains the dialog's message ("Probe confirm text", "Probe prompt text", "Your password will be sent unencrypted."). Fails today: "p6a-safari-page-07-js-confirm-tree.txt: Probe confirm text".

**Trace.** compact.rs 565-571: Kind::Text needs a label or value of its own and never descends, so the TextView below it is not visited either -> no element -> render shows nothing -> evaluate_sheeted classifies "OK" from a listing without the message -> Allow. Output on unmodified sources: "OK on 'Delete your account? This cannot be undone.' readable=false" gives Allow, readable=true gives ASKS Delete. probe3_fixes.rs f6_javascript_dialogs_are_the_pages (1277 ff.) uses harmless texts and asserts that OK asks nothing. ARCHITECTURE 403 describes these dialogs but not that their message is unlisted.

## OBS-4. Small controls at the right edge of a scrolling page are always refused, because iOS's invisible scroll indicator counts as content drawn over them

`core/jarvis-observe/src/compact.rs:1025`, medium

**Scenario.** iOS reports a 30-pt-wide node Other "Vertical scroll bar, N pages" for every scroll view, after its content, also when nothing scrolls and no bar is drawn. In the real page ios26_probes3/p6a-safari-page-01-page-tree.txt it is {{407, 62}, {30, 832}} with "1 page". 1. The page has a small icon button near the right edge, for example "More options" 24 x 24 with a right margin of 12 pt (the button is my addition to the real page; no capture has one). 2. The model taps it.

**What happens.** The button is listed as "(covered)" and refused at every scroll position: y 560, 620 and 700 all give Covered by the indicator node. Refused sizes: 20 x 20 with a 16-pt margin, 24 x 24 with 12 or 8, 28 x 28 with 8, 32 x 32 with 4. In general, on any iPhone width: margin + 5/6 of the width <= 33 pt. Scrolling, which the refusal recommends, cannot help, because the indicator spans the whole height. tap_point follows the same rule.

**What should happen.** The button can be tapped. A touch there goes to the page; the indicator is not something the owner would see on that point, which is what the rule's own documentation asks for.

**Proposed fix.** compact.rs 1025: `text` is false when the node is a scroll indicator (digest.rs 211 already has `is_scroll_indicator`; make it pub(crate)). Tried in a scratch copy: all the buttons above are tapped at their centre and every jarvis-observe suite passes.

**Test.** The real Safari page with Button "More options" {{404, 560}, {24, 24}} added to the page's content: tap_spot returns its centre.

**Trace.** compact.rs 1025-1027: the labelled indicator gets text=true -> hit.rs 583: it has text, is no container role and comes after the target, so it contests -> all 25 grid points lie in x 407-437 -> Err(Covered { target: 23, by: Node(67) }), node 67 = Other "Vertical scroll bar, 1 page". On the real captures the indicator moves tap points off the centre in 23 places (for example "Delete from context menu") and refuses one text (alert_dialog.txt, "Free up space to keep syncing."). The existing tests on indicators (pass33_fixes.rs, pass34_fixes.rs 581 ff.) are about swipes only. ARCHITECTURE mentions indicators at 131, 135, 155, 425 and 427, never for taps.

## OBS-5. A text that equals a neighbouring button's label is dropped: a keypad's display or the chosen option is invisible, and the tap reads "nothing changed"

`core/jarvis-observe/src/compact.rs:1100`, medium

**Scenario.** SwiftUI reports the texts and buttons of a stack as children of one node (real capture ios26_probes3/p6c-webview-01-webview-tree.txt: StaticText "Host chrome" and Button "Host button 0"). I replaced those children in that real tree. Case 1: a keypad with the display StaticText "0" and Buttons "0" to "9"; the model taps "5" and the display becomes "5". Case 2: StaticText "Language", StaticText "English" (the current choice) and Buttons "English", "German", "French"; the model taps "German" and the text becomes "German".

**What happens.** The display and the current choice are never listed, before or after the tap. The two screens compare as equal, so the model is told "failed: nothing changed on screen" although the tap worked. A repeated tap enters 55 instead of 5.

**What should happen.** The display and the current choice are listed, and their change is seen.

**Proposed fix.** compact.rs 1100: leave Button and Link out of `control_labels`. They show their own words, so an equal text beside them is separate information. Switches, sliders, pickers and fields keep the rule. Tried in a scratch copy: six more lines over all 142 captures (stepper texts such as "Probe stepper 2") and every jarvis-observe suite passes, including text_repeating_a_neighbouring_controls_label_is_dropped, which uses a switch.

**Test.** compact() of the keypad with display "5" lists a StaticText "5", and diff(display "0", display "5").changed is true. Both fail today.

**Trace.** compact.rs 628-639 gives all children of one parent the same group -> 1098-1108 drops a StaticText whose lower-cased label equals any other element's label in that group, without looking at the distance -> diff.rs finds no difference -> core/jarvis-agent/src/session.rs 4994-5006 -> prompt.rs 144 "failed: nothing changed on screen". Output: "hash equal true, diff changed: false, digest equal false" for both cases. The rule is described nowhere in ARCHITECTURE; the tests cover only a text beside a switch and an unrelated text under another parent.

## OBS-6. A control that floats over a list is refused because rows scroll under it: Spotlight's field cannot be cleared, a floating Compose button never works

`core/jarvis-safety/src/hit.rs:568`, medium

**Scenario.** Case 1, real captures ios26_probes/spotlight_example_com.txt, spotlight_example_com_134.txt, spotlight_settings_134.txt and spotlight_search_key.txt: Spotlight's focused field {{8, 582}, {424, 48}} floats over a full-screen CollectionView whose result cells pass under it (for example Cell "Search Maps" {{0, 571.3}, {440, 56.3}}). The model wants to replace the first search and uses `clear`. Case 2, real list core/jarvis-observe/tests/fixtures/ios26/long_list_scrolled.txt plus one added Button "Compose" {{364, 797}, {56, 56}} drawn after the list (the button is synthetic).

**What happens.** Case 1: the field is listed as "(covered)" and `clear` is refused, so the next `type` appends to the old search. Case 2: "Compose" is refused as covered by the row below it ("Item 22"). In both cases scrolling only brings another row under the control, so the advice in the refusal never helps.

**What should happen.** A control drawn over a page-sized list that comes earlier in the tree is the one that takes the touch, as iOS does it for bars.

**Proposed fix.** In hit.rs `contests` (568) or `blocker_among`: for a target outside every system bar, ignore a node that is page content of a page-sized scroller which ends before the target and does not hold it (the test that `scrolled_under` already makes for bottom bars). Tried in a scratch copy: it frees the field and Compose. It deliberately changes three existing checks, so the owner of the rule has to decide: ninth_fixes.rs 165 (a mid-screen toolbar's Compose over a row is refused), ios26.rs 802, and the either-order oracle in tap_landing_property.rs.

**Test.** `clear` on Spotlight's field in spotlight_settings_134.txt gives a point inside the field; Compose over the real list gives a point inside the button.

**Trace.** hit.rs 555 and 568: a control contests in either document order; the exception in 450-489 (`scrolled_under`) is used only for targets inside a system bar (blocker_among, `home`). Output: clear -> example_com Err(Covered { target: 11, by: Control(10) }), settings_134 Err(Covered { target: 10, by: Control(11) }), search_key Err(Covered { target: 11, by: Control(12) }), but spotlight_settings.txt Ok((424, 606)), where no cell lies below. Compose: Err(Covered { target: 20, by: Control(19) }). The module docs and ARCHITECTURE 190/286 state "either document order" as a deliberate choice, but the cost for floating controls is written nowhere, also not in Known gaps.

## OBS-7. Rows outside their own list's visible area are listed as shown and tapped outside the list

`core/jarvis-observe/src/layout.rs:546`, medium

**Scenario.** 16 real captures, for example ios26_probes3/p13h-uikit-01-table-trailing-rest-tree.txt: Table id=uikit.table {{0, 148.3}, {440, 320}} ends at y 468.3. Its cell "Table row 7" is {{0, 466.3}, {440, 53}}: 2 of 53 points are visible. "Table row 8" {{0, 519.3}, {440, 53}} is wholly outside. The model taps "Table row 7".

**What happens.** The tap goes to (220, 492.8), 24 points below the end of the table, on whatever lies there. With a second table below the first (a copy of the real one, 320 points lower), the tap named and checked as "Table row 7" lands on "Second row 1" {{0, 468.3}, {440, 53}}. "Collection row 6" is tapped at y 797.3, although its collection ends at 796.3. "Table row 8" is listed although nobody can see it.

**What should happen.** A row counts as shown only where its scroller shows it: row 7 (2 points) and row 8 are not listed, and a partly visible row is tapped in its visible part.

**Proposed fix.** Clip an element's frame to the frames of its ScrollView, Table, CollectionView and WebView ancestors before the 30 % / 24 pt test (compact.rs 1094, where shown_frame is called). Tried in a scratch copy: rows 7 and 8 are gone, row 6 keeps its visible 25 points, and every jarvis-observe suite passes. Clipping the covers in `nodes` (1007-1048) as well would contradict ninth_fixes.rs 101 and the oracle of tap_landing_property.rs, whose rows are wider than their scroller.

**Test.** On this capture every listed row of uikit.table has its tap point inside {{0, 148.3}, {440, 320}}, and "Table row 8" is not listed.

**Trace.** layout.rs 546-566 clips only to the screen and the keyboard -> compact.rs 1091-1095 keeps the row with its full frame -> hit.rs tap_spot returns the centre of that frame -> commands.rs 163 sends it. The runner's `visible` flag does not help: it is computed from the node's own frame and the screen (compact.rs 3-8). Output: "Table row 7" -> Ok(Point { x: 220.0, y: 492.8 }). Survey: 48 of 2,180 listed elements, all on this screen, the only captured one with lists that do not fill the screen.

**Fixed in another way than proposed.** What a list does not show stays listed, with a mark, and is refused. The safety gate judges by the words of the listing, so a price below the fold of a page that ends above its "Continue" button has to stay (`obs7_a_text_below_the_fold_is_still_read_by_the_gate`). Rows 7 and 8 now end in "(under the edge of its list: scroll)", and what a list does not show covers nothing beside it (OBS-17).

## OBS-8. A list row that shows no StaticText, image or control of its own disappears with everything in it

`core/jarvis-observe/src/compact.rs:592`, medium

**Scenario.** Synthetic trees; no capture holds this shape. Case 1, a music or shop shelf in UIKit: a table row (unlabelled Cell) that holds a horizontal CollectionView with three labelled cells "Blue", "Kind of Blue" and "Thriller". Case 2, a SwiftUI list row whose content is combined into one labelled element (.accessibilityElement(children: .ignore) with a label): an unlabelled Cell that holds only Other "Steps, 8,432".

**What happens.** Case 1: nothing of the shelf is listed, although the same three cards without the outer row are. Case 2: "Steps, 8,432" is not listed. If the cell has an identifier, only that is listed (Cell "row.sleep") and "Sleep, 7 hr 12 min" is lost. Jarvis tells the owner that the item is not there.

**What should happen.** The three cards and the row's text are listed.

**Proposed fix.** compact.rs 592: `if label.is_empty() { self.descend(node, id, st) } else { self.push(node, label, st, None) }`, whatever the role. Tried in a scratch copy: both cases are listed, all 27 jarvis-observe suites pass, and the listings of the 142 captures do not change. For a cell with an identifier, also look for labelled descendants before the identifier is used (587).

**Test.** compact() of a Table row that holds a CollectionView with three labelled cells lists the three cells.

**Trace.** compact.rs 583 counts no interactive descendant, because labelled cells and `Other` nodes are not interactive -> 586 merged_text is empty, because Summaries::build (261-266) collects words only from StaticText and Image -> 587 no identifier -> 592 the branch that descends excludes cells, 594 pushes nothing -> 597 returns without visiting the children. No other pass lists them. Pinned tests cover cells with texts or controls (cell_in_cell_is_not_refined_and_still_merges_child_text), not this case.

## OBS-9. The on/off state of Spotlight's settings rows is lost, and a tap that switched one reads as "nothing changed"

`core/jarvis-observe/src/compact.rs:586`, low

**Scenario.** Real capture ios26_probes/spotlight_settings_134.txt, about lines 94-120: Cell "Silent Mode" holds Other "Silent Mode" value="0"; "Always On Display" has value="1", "Low Power Mode" value="0". 1. The owner asks to turn Low Power Mode on. 2. The model finds the row in Spotlight and taps it (after approval). 3. The value goes from 0 to 1.

**What happens.** The rows are listed without any state. After the tap the screens compare as equal, so the model is told "failed: nothing changed on screen" and may tap again, which turns it off.

**What should happen.** The row carries its state (value "0" or "1"), and the change is seen.

**Proposed fix.** compact.rs 585-597: when a cell without controls is pushed, take the value of a nested shown node that has the same label. The same loss exists at 658, where a StaticText's value is always dropped: `Balance` with value `$42.00` is listed as "Balance" only (synthetic; in all captures a text's value equals its label). There, keep the value when it differs from the label.

**Test.** compact() of this capture lists "Low Power Mode" with value "0"; changing the nested value to "1" gives diff(...).changed = true.

**Trace.** compact.rs 583 finds no interactive descendant -> 586 the cell's own label is used -> 595 push without a target, so 658-664 reads only the cell's own (absent) value -> the nested node is never visited. Output for 0 -> 1: "hash equal true, diff changed false, digest equal false". Then session.rs 4994-5006 and prompt.rs 144.

## OBS-10. In landscape or full screen, a changed text in the top 54 points is not a change: the model is told nothing happened

`core/jarvis-observe/src/diff.rs:29`, low

**Scenario.** Real landscape capture ios26_probes3/p7-landscape-02-landscape-tree.txt (956 x 440): the page starts at the top of the screen, and the counter StaticText "taps:0" is centred at y 57. 1. The page is scrolled 4 more points (counter centred at y 53). 2. The model taps "Probe tap target". 3. The counter becomes "taps:1".

**What happens.** diff(...).changed is false, so the model is told "failed: nothing changed on screen" after a tap that worked. The same holds for every text, image or Other in the top 54 points of any app: navigation titles in landscape, score or page counters in full-screen content.

**What should happen.** A changed text of the app counts, wherever it is. The clock and battery are not in an app's tree on iOS 26: all 17 captures that contain a status bar are SpringBoard's own trees.

**Proposed fix.** diff.rs 29-32 and the copy in core/jarvis-agent/src/changes.rs 46-49: ignore the band only when app_bundle_id is SpringBoard's. Tried in a scratch copy for diff.rs: only status_bar_chrome_is_ignored_by_hash_and_diff fails, because it puts a clock into an ordinary app; it needs SpringBoard's bundle id.

**Test.** The real landscape page moved up by 4 points: changing "taps:0" to "taps:1" gives changed = true.

**Trace.** diff.rs 29-32 `is_volatile` -> skipped in screen_hash (filter over elements) and in diff -> session.rs 4994-5006 -> prompt.rs 144. Output: "scrolled 0 further: centre y 57.0; changed true / scrolled 4 further: centre y 53.0; changed false / scrolled 10 further: centre y 47.0; changed false". ARCHITECTURE does not state this limit.

## OBS-11. The label of a wheel date picker is listed after its own wheels, so with two pickers it reads as the heading of the next one

`core/jarvis-observe/src/compact.rs:160`, low

**Scenario.** Real capture ios26_probes3/p4d-controls-09-controls-values-tree.txt, lines 124-135 (also p4d-controls-12 and ios26_probes/controls.txt 45-56): the picker's container is 216 pt high at y 440.7, but iOS reports its wheels as 291 pt high from y 403.2; the label "Probe wheel time" is at y 416.5. Put the same real cell on the screen twice, labelled "Start" and "End" (my copy).

**What happens.** The listing is: "8 o'clock", "00 minutes", "AM", StaticText "Start", "9 o'clock", "00 minutes", "AM", StaticText "End". "Start" stands directly above the wheels of "End". Asked to change the start time, the model sets the end time.

**What should happen.** "Start", its three wheels, "End", its three wheels.

**Proposed fix.** compact.rs, in `push` (652-655): clip the frame of a Picker to its nearest picker or date picker container before reading_order uses it.

**Test.** compact() of the real capture lists "Probe wheel time" before its wheels.

**Trace.** compact.rs 165-181: reading_order sorts by the top edge of the reported frame; the wheels (403.2) come before the label (416.5) and are more than ROW_TOLERANCE away -> elements are numbered in that order. ARCHITECTURE 392 records only that wheels report frames larger than their container, not the wrong order. A scroll on a wheel sets its value (ARCHITECTURE 163), so the mix-up acts on the wrong picker.

## OBS-12. A wheel picker loses its name: two pickers look the same to the model

`core/jarvis-observe/src/compact.rs:535`, low

**Scenario.** Real capture ios26_probes/controls.txt, lines 40-41: Other(Picker) "Probe choice" holds one unlabelled Picker value="Two". A form with two such pickers, for example "Size" and "Quantity", both at "Two".

**What happens.** Both are listed as Picker value="Two". The names are never shown, so the model cannot tell which one to change. In the same way a group's own text is never listed even when nothing below repeats it: in the photo picker, "Private Access to Photos, Your photo library is shown here, but Jarvis can only access the items you select.".

**What should happen.** Picker "Probe choice" value="Two".

**Proposed fix.** compact.rs 532-539: when a picker container holds exactly one wheel without a label, pass the container's label (or identifier) on as `inherit`.

**Test.** compact() of controls.txt lists a Picker with the label "Probe choice".

**Trace.** compact.rs 534-537: a container's label goes only into `context`, which is used for the fingerprint (645-650) and never listed -> 552-561: the wheel has no label, no inherited one and no identifier, so its label stays empty. In the survey of all shown labels that no listed element carries, this is the only control's name among the captures of ordinary app screens.

## OBS-13. With German number formatting the scroll position is part of the approval digest, so a standing approval can be voided without a visible change

`core/jarvis-observe/src/digest.rs:231`, low

**Scenario.** Real capture ios26_probes3/p10-german-01-symbols-tree.txt: the indicator is Other "Vertical scroll bar, 1 page" value="0\u{a0}%" (a no-break space before the percent sign; English captures have "0%"). 1. An approval question is open. 2. Only the indicator's position changes, for example because a list corrects its estimated height, and frames and page count stay. 3. The owner says yes.

**What happens.** The digest differs, the approval is void and the owner is asked again. With "0%" to "1%" the digest stays equal.

**What should happen.** The position is left out in both forms, as the module documentation and ARCHITECTURE 135 say.

**Proposed fix.** digest.rs 230: trim the end of the text after the percent sign is removed (`.map(str::trim_end)`; Rust's trim covers the no-break space). Tried in a scratch copy: both forms are equal and the digest suite passes.

**Test.** scroll_indicator_positions_are_left_out with "10\u{a0}%" and "90\u{a0}%".

**Trace.** digest.rs 226-231: after strip_suffix('%') the rest is "0\u{a0}", which is not all digits -> is_scroll_indicator is false -> 262 hashes the value. Output: German capture "digest equal: false; compact equal: true", English capture "digest equal: true; compact equal: true". The parser for the "more below" cue (compact.rs 1307-1312) trims and is not affected. That the position alone changes while a question is open is an inference; the wrong digest is measured.

## Suspicions that turned out to be handled

- Checkmark rows and a page's <select> list: the button carries [selected] and is listed "(selected)".
- Contact picker, document picker and Safari's date input popover: every control can be tapped (there the dismiss region is an Other at the start of the tree).
- The document picker's two "Cancel" entries are one place reported twice; either tap works.
- Action sheet and popover dismiss regions of role Other are left out of the listing on purpose.
- A swiped UIKit row listed as uikit.table.row.1: its text really is off screen.
- Settings' disabled "chevron" buttons are noise only.
- "... more below" on alerts comes from iOS's own "2 pages" and is documented (ARCHITECTURE 131).
- Landscape Safari's tab titles, steppers, Dictate, Clear text and the date picker's month arrows: the documented nested-control gap.
- Landscape keyboard hiding Safari's Previous/Next/Done bar: the rotated keyboard frame is documented.
- Refusals under the tab bar, toolbar and navigation bar are genuine.
- A cut tree reaches the approval as cues.truncated.
- The digest covers every raw label, value, identifier and frame: no change of the listed content left it equal; the order-free rule is property-tested.
- The "(covered)" marker always equals the tap refusal (perf_equivalence.rs).
- Secure values are neither listed nor hashed; keyboard text is left out while its geometry is hashed.
- SpringBoard widgets, Today view, App Library and share-sheet rows without a position are documented limits.
- Banner and lock-screen notification text is listed through the inner button.
- Equal labels on symbol-only buttons are what iOS reports.
- A labelled cell that hides its child texts: over all captures only share-sheet subtitles and Contacts' ringtone rows, whose value the cell itself shows.
- Prompt budget: all 142 real screens render in at most 367 tokens (minimum budget 600), so no label is cut and no element is dropped.
- A row title lost when only its unlabelled switch is cut off at the bottom edge: a few points of scroll position, and the "more below" cue is there.
- A single unlabelled button takes its row's text; more than 12 texts end in "..."; hash and diff ignore layout, focus and pure scroll: all documented or pinned by tests.
- English-only cues and return-key labels are documented.
- Runner text is documented as unverified and always asks; reading runner_text.rs twice gave no new defect.
