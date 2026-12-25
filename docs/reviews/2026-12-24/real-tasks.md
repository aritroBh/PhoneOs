# Real tasks on iOS 27.2: what stopped them, 25 December 2026

Qwen3.5-4B (Q4_K_M, on the Mac's processor, 13 tokens per second for reading) did 15 tasks in Apple's own apps on an iPhone simulator with iOS 27.2: run `51685546007` of `real-model.yml`, on `bfe393b`. **2 of 15 finished** (the run counted a third that was right for the wrong reason). Every step of every failed task was read. The model made mistakes of its own, but most of the runs were stopped by Jarvis. The same will happen on the owner's phone, because these are Apple's real screens.

The screens these findings are about are in `core/jarvis-agent/tests/fixtures/ios27_tasks/` (what the core received, without XCTest's own dump).

| Id | Severity | Finding | State |
|---|---|---|---|
| REAL-1 | high | In Contacts the rows vanish from what the model sees as soon as their photos have loaded: "Tove Lindqvist" is then a text and a photo button, no row to open | fixed in `1608b7da` |
| REAL-2 | high | On a contact card "Back" and "Edit" count as covered by the poster behind them and every tap on them is refused: Jarvis cannot change or leave a contact | fixed in `c148a52a` |
| REAL-3 | high | `clear` never works in Safari's address field: the edit menu that the tap opens or closes makes the field look like another one, and the run gives up after four tries | fixed in `ab74b42b` |
| REAL-4 | medium | A task that names a web address is done by typing into Safari's address field instead of `open_url`: 5 to 9 more replies of the model, and two tasks that never got there | fixed in `b49ad51c`, not measured with a model yet |
| REAL-5 | medium | After the owner's yes, a change that means nothing stops the step: a heading "A" that is now "a", a row that appeared above the right one | fixed in `a14df846` |
| REAL-6 | medium | A right answer ends as "failed", when the last step was left out because the page had just arrived | fixed in `e836cbbb` |
| REAL-7 | medium | The owner's no to a permission ends the run: Jarvis may not press "Don't Allow" afterwards either | fixed in `985fe697` |
| REAL-8 | low | The model wants to press "go" on the keyboard and taps something else, three times in one task | fixed in `971c765b`, not measured with a model yet |
| REAL-9 | low | Rows without meaning cost tokens and attention: "chevron" (disabled) after every row of Language & Region, two nameless disabled buttons on the home screen | fixed in `6eee7898` |
| REAL-10 | medium | The tests start on iOS's first-run questions (Calendar wants the contacts, the location, notifications; Reminders' welcome page), which no owner's phone shows any more: 5 of the 12 failures say nothing about Jarvis | fixed in `eefc5898`: every app is opened until it asks nothing any more, before the first task; a task that still finds an alert counts as not started; the owner says yes to reading and going on (`OwnersYes`); not yet seen on a Mac |
| REAL-11 | medium | Once Jarvis has opened Safari from the Home Screen, every link of a page without fields is asked about as "Sends: Address …": Safari's own address bar counts as a filled field of the page's form. Who is asked at every link stops reading the questions | fixed in `73fec56b` |

## REAL-1. Rows vanish once their photos have loaded

`contacts-list-at-first.txt` and `contacts-list.txt` are the same list some seconds apart. In both the raw tree has `Cell "Tove Lindqvist"`. In the second the cell holds `Button "Contact photo for Tove Lindqvist"`, and compaction then lists what is in the cell instead of the cell:

```
[25] Cell "Tove Lindqvist"                  →   [49] Button "Contact photo for Tove Lindqvist"
                                                [50] StaticText "Tove Lindqvist"
```

The model looked for the row, found none, and scrolled five times. **Wanted:** a cell with words of its own stays a row when it holds a button; the button is listed after it. The row's tap must not land on the button (`every_tap_lands_on_what_it_names`).

## REAL-2. "Back" and "Edit" are refused on a contact card

`contact-card.txt`: the navigation bar stands first in the tree, then the page, a scroll view with the words "RB" (the monogram) over the whole screen, `Other "RB" id=ContactCardScrollViewReader {{0, 0}, {440, 956}}`. As a later node with words it covers both buttons. The model asked for "Edit" twice, was refused twice, and gave up. **Wanted:** what lies in a navigation bar at the edge of the screen is on top of a page that fills the whole screen behind it, as everywhere else in iOS. A sheet over the page still covers the page's bar.

## REAL-3. `clear` in the address field

`safari-address-focused-later.txt` (no menu) and `safari-address-edit-menu.txt` (Cut, Copy, AutoFill, Translate) follow each other by one tap. Two checks after the focusing tap take the same field for another one:

- `focus_holds` (`session.rs`) compares the field's place in the raw tree (`target_source`), and the menu adds two nodes before it: "after the tap, the focus was not in that field".
- `same_places` wants exactly the places the step was decided on; when the menu closes there is one place fewer: "the page changed after the tap".

So one refusal followed the other until four had failed. **Wanted:** the field is the same when exactly one input has its fingerprint before and after and it has the focus; and fewer places than the step was allowed for are no reason to stop, only a new one is.

**Done:** both, on the recorded screens and on a simulated Safari whose edit menu opens and closes on the tap. The second refusal had another cause than it looks: when the menu closes, the field's old number names no row any more, and a step without a row counts as going to every place on the screen, so there was one place more, not fewer. Of two fields with one name the place in the tree still decides, and a field that the page swaps between the question and the tap gets nothing.

## REAL-4. Web addresses

The system prompt lists `open_url`, and no run used it. All five tasks with an address in them opened Safari and typed or tapped there. **Wanted:** (a) when the owner's task holds a web address, one line right after it says how to open it; (b) an address typed into a browser's own address field becomes `open_url`, with that action's own checks and question, so that neither the field's old text nor the keyboard matters. Words that are no address are typed as before.

**Done:** (a) behind the task stands `Open it with open_url: http://127.0.0.1:60182/kettles` (16 to 29 estimated tokens), until a link was opened. (b) An address typed into Safari's own field becomes `open_url`, and the result says so. Only in Safari: a link is always opened there, so from Chrome it would have changed the browser; there it stays typed. An address the owner wrote without `https://` now counts as given by them with it; before, the question said "a link that was not in your request".

## REAL-5. What may change between the question and the yes

- `contacts-list-at-first.txt` → `contacts-list.txt`: "the row "A" is now "a"". iOS changes the case of the headings once the list is complete.
- `settings-at-first.txt` → `settings-optimizing-row.txt`: "the button "General" is now "Optimizing Search and Siri"". A row was added above; "General" is still there, once, with the same words.

Both were questions about the first use of an app ("Let Jarvis act in Settings?"). One run ended after three of them. **Wanted:** letter case alone is no change; for a question about the first use of an app, or about what was read elsewhere, the step goes on when its target is still there, once, with the same words and state, in the same app and page, and no alert or sheet came up. A question about a consequence (send, pay, delete, change a setting) stays as strict as it is.

## REAL-6. A right answer that "failed"

"The blue kettle costs 34.90 euros." was right, and the run said "Not confirmed: the last step failed (tap "Address" → not done: the screen changed after the owner approved it…), and nothing worked after it". The step had been left out because the page had arrived, and the model then read the answer on it. **Wanted:** a step that only leads somewhere (a tap on a field, a scroll, a wait, going back) and was set aside because the screen had moved on does not count against a "done" that follows it on the new screen. A step that sends, saves, deletes or changes something counts as before.

## REAL-7. After a no to a permission

"Allow "Reminders" to access your contacts?": the model chose "Continue", the owner said no, the model then chose "Don't Allow", and the run ended with "Blocked: the owner did not allow what Jarvis read in Reminders to reach a system alert". The alert stays up and nothing else can be done. **Wanted:** the refusing button of an alert (the plain dismiss words of R4) can always be pressed after a no, and the model is told that it can.

## REAL-8. The key on the keyboard

The listing says `Keyboard: visible (Return key: "go")`, and the model tried to tap it. **Wanted:** the line says how the key is pressed, in as few tokens as possible, only while a keyboard is up.

**Done:** `Keyboard: visible, "go" = submit:true`, as many tokens as the line had. The rule about `type` in the system prompt says what `submit:true` is.

## REAL-9. Rows without meaning

`settings-language-region.txt`: seven times `Button "chevron" (disabled)`. The home screen: `[1] Button (disabled)`, `[2] Button (disabled)`. **Wanted:** a disabled button without words, or with only the name of a drawn arrow, is not listed. What such a node covers does not change.

## REAL-10. The tests' own start

The simulator is new, so Calendar and Reminders ask for permissions and show their welcome pages, some of them over the home screen before the first step. **Wanted:** the workflow opens each app once and answers these before the measured tasks, and the owner in the tests says yes to reading and going on, no to consequences the task does not ask for.

## REAL-11. The address bar on the page's form

Seen by the builder of learned routines, not in the run. The first look at an app that Jarvis brought up takes what its fields hold for newly entered, Safari's address bar too. From then on every control is asked about whose form holds something, and on a page without fields of its own the form of a link was the whole window, with the bar in it. **Wanted:** the address bar of a browser (its chrome, not the page) is never a form field of the page: a link sends nothing of it. A field that a page draws itself and that only looks like an address bar stays a form field, a filled form on the page still counts, and typing into the address bar plus Return stays what it is.

**Done:** a control of a page sends nothing of the browser's own bar, and what the bar says while nobody edits it was entered by nobody. The bar is a text field outside every web view, in a listed browser, on a tree no page can write.

| Measured | before | after |
|---|---|---|
| Three links in a row on the captured page without its fields (iOS 26.5, iOS 27.2 upright and on its side) | 3 questions | 1 (what was read in Safari goes to the page) |
| The controls of the pages on 27 captured Safari screens, each also without the page's fields, after something was typed: 186, asked about | 104 | 42, each for its own words or for what the page's form holds |
| Questions of the everyday tasks | 116 | 114: the size and "Add to basket" in the shop are not asked about |
| ... that say something is sent | 31 | 26 |
| ... that call it a payment | 10 | 6 |
| Questions of the built-in tasks | 242 | 242, the same |

Where a question said `Sends: Address: "shop.example"` it now says `Fields: Address: "shop.example"`, so the owner still reads which site it is about. The browser's own buttons ask as before.
