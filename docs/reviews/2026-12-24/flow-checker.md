# The flow checker on what is new: 25 December 2026

Row S4 of `docs/QA.md`. A second implementation of the flow rule, written from the documents, was compared with the real session on random tasks (`core/jarvis-agent/tests/oracle_surfaces.rs`; the model in `tests/oracle_model/`). It had last run on the code of review pass 31. What it expects is the header of that file, committed before the session's code was read (`5d2990d2`). Each contradiction was cut down to the shortest task that shows it, by the machine (`surfaces::shrink`), and has a test in `core/jarvis-agent/tests/oracle_surface_findings.rs`.

| Id | Severity | Finding | State |
|---|---|---|---|
| FLO-4 | high | A sign-in in Safari takes the browser's own address field for one of the form's and hides it for the rest of the task once the address changes, as it does when a site sends one on after the password: from then on every site is one place, the questions name none of them, and one yes covers them all | fixed with its test |
| FLO-1 | low | A tool call that got no answer is forgotten once the owner said yes to another call of the same tool: made again, it runs a second time without the warning, and without any question when the owner switched the one for its category off | fixed with its test |
| FLO-3 | low | While an app shows a sheet or an alert, a touch on a point beside it (a point tap, or a swipe or scroll that begins there) is asked as one into the app only, although a web page is under that point: the page is not named, and one yes covers every later one | fixed with its test |
| FLO-2 | low | The question before a call to a number that a page or the model came up with reads like the one for the owner's own number; for every other link it says that it was not in the request | reported |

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

**Proposed fix.** Give `open_url_line` whether the link is the owner's (the gate knows it) instead of reading it off the category, and write "Open a call link that was not in your request, to …" for `tel:` and `facetime:`.

## FLO-3. A touch beside a sheet does not name the page behind it

`core/jarvis-safety/src/flow.rs` (`ScreenPlaces::of_point`), low

**Scenario.** An app shows a web page and, over its lower part, a sheet. The model taps a point on the page (a page-drawn keypad, say) or swipes there. The question reads "Tap at (30%, 38%) in Shop … what it read there could be passed on here": the app alone. The page is told of only as something that "can tell when Jarvis waits, looks or acts". The yes is kept for the app, so the next points go through without a question. If the sheet lets touches beside it through, the page gets every one of them.

**Trace.** Shortest task: a page behind a sheet, one swipe. `of_point` puts every web view whose frame holds the point among the destinations, but looks its frame up among the drawn nodes, and what stands behind an alert or a sheet is not among them: the page is left out without a word. `docs/ARCHITECTURE.md`, threat model (1): "for a swipe or scroll its element's and the places under its start point". Low, because a real `Alert` or `Sheet` of iOS takes the touches beside it itself, and a web page cannot make one; it needs an app whose sheet does not.

**Fix.** A web view that is not among the drawn nodes counts as under the point (fail closed; where it is, is not known). Cost: beside a sheet over a page the question names the page too and its yes covers only that one touch.

**Test.** `oracle_surface_findings.rs::a_point_beside_a_sheet_names_the_page_behind_it` (failed before), and the checker, whose phones now show such a sheet.
