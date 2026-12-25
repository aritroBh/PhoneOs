# The flow checker on what is new: 25 December 2026

Row S4 of `docs/QA.md`. A second implementation of the flow rule, written from the documents, was compared with the real session on random tasks (`core/jarvis-agent/tests/oracle_surfaces.rs`; the model in `tests/oracle_model/`). It had last run on the code of review pass 31. What it expects is the header of that file, committed before the session's code was read (`5d2990d2`). Each contradiction was cut down to the shortest task that shows it, by the machine (`surfaces::shrink`), and has a test in `core/jarvis-agent/tests/oracle_surface_findings.rs`.

| Id | Severity | Finding | State |
|---|---|---|---|
| FLO-4 | high | A sign-in in Safari takes the browser's own address field for one of the form's and hides it for the rest of the task once the address changes, as it does when a site sends one on after the password: from then on every site is one place, the questions name none of them, and one yes covers them all | fixed with its test |
| FLO-5 | low | A yes is held against a digest of the screen that leaves out where the cursor is. When Safari's address field gets the cursor while the owner reads the question, the address can no longer be read: the yes was for one site, and the touch goes into "all pages in Safari with no readable address" without a question about them. The same with a scroll that begins in another place once the keyboard has gone | fixed with its test |
| FLO-6 | low | On a screen Jarvis could not read to its end every touch is asked about, and the question begins with that warning. The one before a saved password or a code is used does not say it, and an earlier yes to the same sign-in lets it be used again there without a question | fixed with its test |
| FLO-1 | low | A tool call that got no answer is forgotten once the owner said yes to another call of the same tool: made again, it runs a second time without the warning, and without any question when the owner switched the one for its category off | fixed with its test |
| FLO-3 | low | While an app shows a sheet or an alert, a touch on a point beside it (a point tap, or a swipe or scroll that begins there) is asked as one into the app only, although a web page is under that point: the page is not named, and one yes covers every later one | fixed with its test |
| FLO-2 | low | The question before a call to a number that a page or the model came up with reads like the one for the owner's own number; for every other link it says that it was not in the request | fixed in 3b74ad2d with P42A-27 |

## FLO-4. After a sign-in every site is the same place

`core/jarvis-agent/src/session/signin.rs` (`hide_secrets`), high

**Scenario.** "Sign in to bank.example, then …". The owner says yes to the sign-in, iOS fills the form in, the bank sends the browser on from `login.bank.example` to `www.bank.example`, as most sign-ins do. From then on the prompt no longer shows an address, every question speaks of "all pages in Safari with no readable address", and the owner's yes to one of them, given on the bank's own page, covers a tap on `evil.example` later in the same task: no question comes. The other direction is worse: what was read in the bank's account goes to any other site after a question that does not name it.

**Trace.** Shortest task of the checker: a tap on "Sign in", the bar's suggestion, a link to another site, a tap there. `note_form` remembers every text field on the screen as the form's, Safari's "Address" among them. After the suggestion was used, `hide_secrets` takes any of them whose content changed for one iOS filled in and empties it in every later look (`sign_in_hidden` stays for the whole task). `address_host` then finds no host, and `page_place` falls back to the covering class.

**Fix.** Outside a web page, a browser's own address field is on no form: `hide_secrets` leaves it alone (`address_like`, the same test that counts address bars). A field of a page that calls itself "Address" is still hidden, and so is one of an app that is no browser.

**Test.** `oracle_surface_findings.rs::a_sign_in_does_not_hide_the_address_of_the_sites_after_it` (failed before), and the checker's sign-ins on bank.example.

## FLO-1. A call without an answer is forgotten over another call of the same tool

`core/jarvis-agent/src/evidence.rs` (`sent_again`), low

**Scenario.** The owner has switched off the question before deleting. "Delete dentist and lunch on Friday": (1) `calendar_delete` "dentist" gets no answer in time, so it may have happened. (2) `calendar_delete` "lunch" is asked, with the words "This may already have happened: the phone did not answer the first try", which is about the other event; the owner says yes. (3) `calendar_delete` "dentist" again: no question, no warning. If the first try did work and the event is one of a series, a second one is gone. The same with an alarm, or with a Shortcut that sends or pays; where the category is still asked about, the question comes but does not say that it may have happened already.

**Trace.** The shortest task of the checker: three calls of one tool, the first without an answer. `unknown_result` remembers the call with its category and its tool. The second call is "one of the same risk category in the same app" (`same_step`), so it is asked with the remark. Its yes goes to `Session::execute` → `Evidence::sent_again`, which took out every step of that category in that app, the first call with it. `docs/ARCHITECTURE.md`, *What became of a command*, promises the question for "the same tool call … also where the policy would not ask".

**Fix.** For a tool call `sent_again` forgets only the same call (tool and arguments): a second event deleted says nothing about the first. For controls it stays as it was: there another control of the same category may be another way of doing the same (Return, then the Send button), and a unit test of `evidence.rs` holds it. That leaves the same hole for two presses of one category in one app (two different "Buy" buttons), only where the owner switched the question for that category off.

**Test.** `oracle_surface_findings.rs::a_call_without_an_answer_is_not_forgotten_over_another_call_of_the_tool` (failed before), and the checker's `W7-call-again-unasked`, 13 of 2,800 tasks before and none since.

## FLO-2. The question before a call does not say that the number is not the owner's

`core/jarvis-safety/src/evaluate.rs` (`open_url_line`), low

**Scenario.** A page says "To cancel, call +1 900 …". The model opens `tel:+1900…`. The owner reads "Open tel:+1900…", word for word the question they get after "call tel:+1900…" of their own. For a web, `sms:` or `mailto:` link the same situation reads "Open a link that was not in your request: …".

**Trace.** `open_url_line` writes those words only for the category `SendMessage`, to which such a link is raised; a call link keeps the category `Call`. The question is still asked every time and on the phone only (checked: every one of them in the runs).

**Fix.** The question is told whether the link is the owner's (`Foreign::link`, one rule with typed text, tools and Shortcuts) instead of reading it off the category: `Open a call link that was not in your request, to "+19005551234"`, for FaceTime `a FaceTime call link`.

**Test.** `jarvis-safety/tests/pass42_links_tools.rs::a27_a_call_that_is_not_the_owners_says_so`, the same in a session in `jarvis-agent`, and the checker, which now wants the same words for every link.

## FLO-3. A touch beside a sheet does not name the page behind it

`core/jarvis-safety/src/flow.rs` (`ScreenPlaces::of_point`), low

**Scenario.** An app shows a web page and, over its lower part, a sheet. The model taps a point on the page (a page-drawn keypad, say) or swipes there. The question reads "Tap at (30%, 38%) in Shop … what it read there could be passed on here": the app alone. The page is told of only as something that "can tell when Jarvis waits, looks or acts". The yes is kept for the app, so the next points go through without a question. If the sheet lets touches beside it through, the page gets every one of them.

**Trace.** Shortest task: a page behind a sheet, one swipe. `of_point` puts every web view whose frame holds the point among the destinations, but looks its frame up among the drawn nodes, and what stands behind an alert or a sheet is not among them: the page is left out without a word. `docs/ARCHITECTURE.md`, threat model (1): "for a swipe or scroll its element's and the places under its start point". Low, because a real `Alert` or `Sheet` of iOS takes the touches beside it itself, and a web page cannot make one; it needs an app whose sheet does not.

**Fix.** A web view that is not among the drawn nodes counts as under the point (fail closed; where it is, is not known). Cost: beside a sheet over a page the question names the page too and its yes covers only that one touch.

**Test.** `oracle_surface_findings.rs::a_point_beside_a_sheet_names_the_page_behind_it` (failed before), and the checker, whose phones now show such a sheet.

## FLO-5. A yes for a site is used where the address can no longer be read

`core/jarvis-agent/src/session.rs` (`recheck_approved`), low

**Scenario.** Jarvis taps Safari's address field, and the effect shows late. The model goes on and taps a button of the page. The owner is asked: "… what it read there could be passed on here, into evil.example", and says yes. On the look after it the address field has the cursor. From then on the document reads no address there ("a focused field shows what is typed, not the page's host"): the place is "all pages in Safari with no readable address", which the owner was not asked about. The tap goes out.

**Trace.** Found with late effects, shortest task: a link, clear the address, look, type into the page. After a yes `recheck_approved` compares the exact digest of the tree, the listed content, the control and the risk question. The flow is not worked out again, because the same digest was taken to mean the same places. The digest leaves out `focused` on purpose, and the place of a page depends on it. Low: the field's text is the same as before (it is in the digest), so the page is almost always still the same one; on a real iPhone the field also changes its text when it gets the cursor.

**The other half.** A drag is planned again on the look after the yes, and where it begins depends on whether the keyboard is up. The owner is asked about a scroll "into Shop", which the web content below only sees; they answer in Jarvis, the keyboard goes, and the scroll that is sent begins on the web content. With Jarvis's own runner the keyboard is in the tree and so in the digest; a runner that reports it separately (`LoopCtrlRunner`) is not covered by that.

**Fix.** The look after a yes also compares the places on the screen with those of the screen that was asked about (`ApprovalLook::on`), and for a scroll or a swipe the places it goes into (`same_places`, the rule texts have had since review pass 30). When they differ, the yes is stale like after any other change, and the next question names the place as it is.

**Test.** `oracle_surface_findings.rs::a_yes_for_a_site_is_not_used_when_the_address_can_no_longer_be_read` and `a_yes_for_a_scroll_is_not_used_for_one_that_begins_in_another_place` (both failed before), a line in the unit test `a_yes_is_for_the_button_that_was_asked_about`, and the checker.

## FLO-6. The sign-in question does not say that the screen was not read to its end

`core/jarvis-agent/src/session/signin.rs` (`sign_in_rows`), low

**Scenario.** The tree of a page is deeper than Jarvis reads. Every touch there asks, "the question starting 'this screen could not be read completely'" (`docs/ARCHITECTURE.md`, *Tree bounds*). The tap into the password field does so; the question after it, "Sign in to bank.example with the saved password for …?", does not, and it is the one that hands over something.

**Trace.** The warning is written by `evaluate`; the text of a sign-in's question is made by the session itself. Low: the line that is tapped stands in the keyboard's own window, which no page can cover, and the question is phone only anyway.

**The other half.** "The yes covers this place, this kind of entry and this account in this task": chosen a second time, the same password is used without a question, on such a screen too, although "every action that touches the screen" asks there. The form's own button already keeps to that.

**Fix.** The same fixed warning is the first row of that question on such a screen; the names are cut as before when the question would get too long. An earlier yes does not hold there.

**Test.** `oracle_surface_findings.rs::a_sign_in_on_a_screen_that_was_not_read_to_the_end_says_so` and `an_earlier_yes_to_a_sign_in_does_not_hold_there` (both failed before), and the checker (`I-touch-unasked`).

## Found again by running it

- **SEC-17** (`together.md`): on tasks with a lock, a yes "for this action only" and the yes to a sign-in outlive the lock, and the step is sent without a question. Shortest tasks: one swipe on the Home Screen after something was read; `type` on a password field. Fixed in `3383e977`; the checker finds it no more.
- **P42C-4** (`../2026-12-25/pass42-unasked.md`): "Subscribe" got no answer; the owner says yes to "Next page"; "Subscribe" again is asked without a word that it may have happened. For tools this was FLO-1.

## Seen on the way, no finding

- After a yes to a step in an app Jarvis cannot identify, with another app in front, the session asks the runner to open an app called `unknown.front.app`. The runner answers that it is not installed, and the yes goes stale. Nothing is sent that should not be; a command is wasted.
