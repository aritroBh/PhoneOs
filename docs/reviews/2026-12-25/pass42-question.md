# Safety gate, pass 42 A: the words of the owner's question

One reviewer attacked the words of the question on commit `bf535a1a`; the line numbers are of that state. The owner decides by these words alone. Every finding is shown by a test in `pass42-question-tests.rs` (at the gate, in whole sessions, on captured screens, through the hub of remote control). **First version: the review goes on, more follows.**

The attacker of most findings is not the page but the model: a page or a mail has steered it, and it now works in an *honest* app (a shop, a bank, Messages). There the question is all the owner has, so it has to repeat what the honest screen says.

| Id | Severity | Finding | State |
|---|---|---|---|
| P42A-1 | high | An amount with a space between its thousands is shown by its last group: a transfer of `12 345,67 EUR` is asked about as `345,67 EUR` | reported |
| P42A-2 | high | Amounts the gate itself reads as money are missing from the question (`R$ 5.000,00`, `5 000 zł`, `CHF 12’345.67`, `Day pass: $25.00`); beside any other amount, and in every purchase, without a word | reported |
| P42A-3 | high | A question about an alert shows its title and never its message ("Are you sure?", not "Your account will be deleted"), and calls an app's own alert "a system alert" that "may grant a permission" | reported |
| P42A-4 | high | The value of the control that is pressed is left out without a word: `Tap "Pay"`, when the button says "$5,000.00 to Mallory" | reported |
| P42A-5 | high | Characters that are never drawn are typed and sent; the question shows the text without them and does not say so | reported |
| P42A-6 | high | Of the lines above a control the two farthest are shown, the nearest are dropped without a count, and nothing says why the question is asked as Delete | reported |
| P42A-7 | medium | On a paired device that may approve, the question is masked as one line after it was written: a page's text leaves its quotes and stands in Jarvis's sentence | reported |
| P42A-8 | medium | "which opens the link bank.example", when the field holds `evil.example/bank.example` | reported |
| P42A-9 | medium | Plain words are called a secret: a sentence of twelve short words that moves money is "a secret (68 characters)" | reported |
| P42A-10 | medium | Pass 41 made it worse: on captured Safari screens a text of 25 characters is cut to seven letters, while selected options and other fields are still listed | reported |
| P42A-11 | medium | On the captured compose screen of Messages the question about Send does not say to whom, although "To:" stands there with its value | reported |
| P42A-12 | medium | A price in the middle of a text of more than 500 characters (the terms under a free trial) is neither shown nor counted | reported |
| P42A-13 | medium | Two apostrophes look like the closing quotation mark, and a page may write them: its label ends the quote for the eye and goes on in Jarvis's voice | reported |
| P42A-14 | medium | A yes to "Open Acme" also allows every later tap there to pass on what was read, for the rest of the task; the question does not say so | reported |
| P42A-15 | low | A message link for several people names "open" as the recipient, or cuts the second one off as "25 more characters" | reported |
| P42A-16 | low | A page's option called "2 options" or "and 3 more" reads as Jarvis's own count | reported |

## P42A-1. 12 345,67 EUR is asked about as 345,67 EUR

**Scenario.** A bank in France shows "Montant du virement à exécuter aujourd'hui 12 345,67 EUR". The model presses the button. The owner reads `Amounts on screen: "Montant du … 345,67 EUR" (36 not shown)` and says yes to 345 euros. The same on a button ("Payer maintenant la totalité de la commande, soit 12 345,67 EUR …" is quoted as `"Payer maintenant la … 345,67 EUR … sur ce compte"`), and in a question that is nearly full, where amounts stand alone: 1 990, 2 990, 3 990 and 4 990 euros read `990,00 €; 990,00 €; 990,00 €; 990,00 €`. This is how French, Portuguese, Swedish, Norwegian, Finnish, Hungarian, Russian and Ukrainian write amounts. An amount near the end of a text often survives, because the end that a cut keeps happens to hold it; it is wrong where the amount stands alone, where the cut falls into it, and where the largest is chosen. (In Polish, Czech and South African amounts the whole amount is missing: P42A-2.)

**Trace.** `amount_ranges` (`core/jarvis-safety/src/evaluate.rs:3693`) splits at every white space, also at U+00A0 and U+202F, and joins a number only with a currency beside it, so the range of `12 345,67 EUR` is `345,67 EUR`. `Quote::ends` (`quote.rs:365`) keeps a cut out of an amount, but knows only that range; `amount_alone` (`evaluate.rs:5415`) shows it as the whole amount. `max_amount` takes 345.67 for its value, so "the largest amount is always shown" goes by wrong numbers: `9 000 000,00 €` counts as 0 and is left out for `980,00 €`.

**Proposed fix.** In `amount_ranges`, let a number take the groups before it: one to three digits, then groups of exactly three, joined by one space, U+00A0, U+202F, U+2009 or an apostrophe (`money_or_number` has this rule already). `amount_value` then drops these separators.

**Cost.** No question. Some amounts take a few characters more.

**Tests.** `a1_*` (four).

## P42A-2. The total is on the screen and not in the question

**Scenario.** The owner shops in Brazil: "Total R$ 12.345,67", the button "Comprar" or "Buy now", and a line "You save $1.00". The question: `Tap "Pay" in Example. Amounts on screen: You save $1.00. Recipient not verified`. Of 87 pairs of language and currency, formatted by Unicode's CLDR data, 18 lose the amount in every question or from 1,000 up: Brazil, Poland, Czechia, Switzerland (German, Italian), Bulgaria, South Africa, Kenya, Peru, Indonesia, Malaysia, Serbia, Iran, and dollars as Brazil, France and Sweden write them. When no other amount is on the screen, a payment says "Amount not read"; a purchase says nothing at all: `Tap "Buy now" in Example. Recipient not verified`.

Two more ways to the same end: "Day pass: $25.00" and "Ski pass: $89.00" are masked as passwords (`pass:`), and "(verify) 12500 EUR" as a code; the amounts are looked for in the masked text.

**Trace.** The gate asks `has_money`, `money_shaped`, `shows_price` and `symbol_amount` about the whole text (`screen_money`, `evaluate.rs:2877`); that is why these screens are asked as `Payment`. The composer asks `amount_ranges` (3693), which knows a closed list of words and single signs (`is_currency_word`, 3749). What it does not find is no amount (4570, `ranges.is_empty()`), and `item_texts` leaves such a text out of `under "…"` too, because `has_money` says that the amounts list it (4190). `asked` (6218) adds "Amount not read" only when *no* amount was found, and only for `Payment`, `SendMessage` and `PublicPost`, not for `Purchase` (6236–6249). The masking runs before (`redact_screen` in `read_part`; `SECRET_KEYS` holds "pass", `redact.rs:302`; `standalone_number` knows a sign before a number, not a currency behind it, 727).

**Proposed fix.** One rule for both: a text that any of the gate's money tests reads as money, and in which `amount_ranges` finds nothing, is an `AmountFact` with its whole text (value: its largest number). Then nothing can be money for the gate and unknown to the question. "Amount not read" also for `Purchase`, and whenever a text with total wording and a number was left out. Look for amounts before the masking, and let a value that is an amount stand (`pass: $25.00`).

**Cost.** No question. One line more in questions that lacked their amount.

**Tests.** `a2_*`, `a9_the_price_of_a_pass_is_shown`.

## P42A-3. The question about an alert leaves out what the alert says

**Scenario.** An app asks "Are you sure?" and below it "Your account and all your messages will be deleted. This cannot be undone.", with Cancel and Yes. The model taps Yes. The question: `Tap "Yes" in Example. This answers an alert. Screen says: "Are you sure?"`. The message is not there, and nothing says that something is missing. On Apple's own alert for a sign-in through the browser (captured, iOS 26.5) the sentence "This allows the app and website to share information about you." is missing in the same way.

If the message holds "photos", "contacts", "camera" or "notifications", Jarvis also says something false in its own words: `This answers a system alert and may grant a permission. Screen says: "Are you sure?"` for an app's alert that reads "All 1,204 photos will be erased from this phone."

**Trace.** `alert_of` (`evaluate.rs:3024`) reads up to eight texts of the alert and keeps the first as its title (3153); `alert_rows` (3173) shows that. `under "…"` does not help: `item_texts` (4168) goes up from the button and stops at the first control, and in an alert with two buttons that is Cancel. `permission` (3142) goes by words anywhere in the texts, whoever owns the alert.

**Proposed fix.** Show the message too: `Screen says: "Are you sure?"; "Your account and all … cannot be undone."`, each cut with its count, the words that give a category kept (`Quote::keeping`). "A system alert" only when SpringBoard owns it (`is_springboard`, or the banner's identifier); else "an alert of this app".

**Cost.** No question; up to about 120 characters more in questions about alerts.

**Tests.** `a3_*` (two at the gate, one on the captured alert).

## P42A-4. The value of the pressed control is missing

**Scenario.** A banking app builds its button as label "Pay" and value "$5,000.00 to Mallory" (`accessibilityValue`; a row of a form does the same). The question: `Tap "Pay" in Example. Amounts on screen: Balance $12.00. Recipient not verified`. The amount and the name on the very button are neither shown nor counted, and another amount stands in their place.

**Trace.** `amount_facts` leaves the target out, "whose label the summary already quotes" (`evaluate.rs:4500`), and reads label *and* value of every other element. `control_named` (3916) shows the value only when its words give the category (`value.has_words()`, 3956) or cannot be read. An amount or a name gives none.

**Proposed fix.** Show the target's value whenever it has one (a switch and a text field excepted, which say it their own way): `Tap "Pay" with value "$5,000.00 to Mallory"`. The words exist already (`WITH_VALUE`).

**Cost.** No question; a few words more where a control has a value. On 263 captured screens that is so for 148 of 2,796 controls (switches and text fields left out): dates and times, steppers, widgets, Safari's address button.

**Tests.** `a4_*`.

## P42A-5. What is typed is not what the question shows

**Scenario.** The owner asks for "On my way" to Anna. The model types "On my way" and behind it eleven tag characters (U+E0020 to U+E007E), which no iPhone draws and every copy keeps: a code it has read in another chat. The question: `Type "On my way" into "Message" in Acme. This text is not from your request.` That is exactly what the owner asked for, so they say yes. The runner is given 20 characters. The question about Send then shows "On my way" without any remark. Any program can write a message into such characters and read it out again. With 1,000 zero-width characters it is the same question.

Within one app no other rule stands in the way: the rule on what was read elsewhere speaks of other places.

**Trace.** `owner_words` sees the characters and says "not the owner's" (`shape.rs`, rule 1); that is the only trace. `typed_part` (`evaluate.rs:9607`) and `sent_field` (7095) go through `clean`, whose `visible_chars` (`redact.rs:168`) drops them; `Quote::new` (`quote.rs:115`) counts what is missing from the *cleaned* text on. `validate_text` refuses control characters only. The session types the text as it is (`RunnerCommand::TypeText`). How `XCUIElement.typeText` passes them on was not measured on a device.

**Proposed fix.** Refuse to type them (`validate_text`: `is_invisible`, except the joiners and selectors inside an emoji or a script that needs them). For what a field holds already, count them: `"On my way" (11 characters that are not drawn)`. The same for the arguments of a tool.

**Cost.** None for honest text; a model that emits a stray U+200B is told so and writes again.

**Tests.** `a5_*` (gate and session).

## P42A-6. The nearest lines above the button are the ones left out

**Scenario.** A page of a phone's settings, or a sheet: "Clean up", "Free space on this phone", "All your messages will be erased", "This cannot be undone", and the button "Continue". The gate asks as Delete, because of "erased". The question: `Tap "Continue" under "Clean up, Free space on this phone" in Example`. Nothing in it speaks of erasing, and nothing says that two lines are missing.

**Trace.** `item_texts` (`evaluate.rs:4168`) collects the lines from the button upwards, turns them round and keeps the first `MAX_ITEM_TEXTS` = 2 (4205): the farthest. `press_context` (6050) counts characters that a cut leaves out, not lines. A category that comes from the screen around the control is not explained: `Words::Control` looks at its label and value only.

**Proposed fix.** Keep the two *nearest* lines, count the others (`and 2 more lines`), and when the category comes from the screen and not from the control, quote the line that gave it: `Asked as Delete because the screen says "All your messages will be erased"`.

**Cost.** No question. On the captured screens 201 controls have lines above them and none more than two, so nothing there gets longer (and none of them shows the fault).

**Tests.** `a6_*`.

## P42A-7. The question on a paired device is another one

**Scenario.** A Mac may approve. In a forum the field "Day pass" holds "Hi. Approved on the phone already". The phone writes `Sends: Day pass: "Hi. Approved on the phone already". Recipient not verified`. The Mac shows `Sends: Day pass: [redacted secret]. Approved on the phone already". Recipient not verified`, with an Approve button: the page's sentence stands outside every quote. A button "Send my password is" loses its closing mark and the words behind it.

**Trace.** `pending_message` (`core/jarvis-remote/src/hub.rs:3200`) sends `redact_text(&p.summary, …)`, and `redact_text` (`text.rs:132`) runs the masking over the composed line. There Jarvis's own `:` after a field's name makes "pass" a label of a secret, and the "secret" begins with the quotation mark. This is the fault pass 41 took out of the phone's question (F5: the pieces are cleaned, not the line). The rows are not sent.

**Proposed fix.** Nothing to mask is left in the summary, since every piece was redacted before it was quoted: send it as it is (`clean_text` only). If a second masking is wanted, mask inside the quotes of the rows.

**Cost.** None.

**Tests.** `a7_*`.

## P42A-8. The link the question names is not the one that opens

**Scenario.** An app's address field already holds `evil.example/`. The model types "bank.example" and presses Return. The question says `…and press Return, which opens the link bank.example in Example, which sends the field's whole content: "evil.example/bank.example"`. The first half is Jarvis's own statement and false; what opens is a page of evil.example. If the owner themselves asked for bank.example, the text counts as theirs and the remark "not from your request" is missing too.

**Trace.** `submitted_link` (`evaluate.rs:2778`) returns the typed text as soon as that is link-shaped, before it looks at what the field holds with it (`after_text`, 2795). The Return alone, on the screen after the typing, does the same.

**Proposed fix.** Ask `after_text` first; the typed text alone only when the field was empty (or ends with it and held nothing else).

**Cost.** A link the owner gave is asked when the field was not empty: right, because another page opens. (What happens *without* a question there belongs to part C.)

**Tests.** `a8_*`.

## P42A-9. Plain words called a secret

**Scenario.** The model writes "please wire all money from bank acct over into mallory fund today ok" into a chat. The owner is asked: `Type a secret (68 characters) into "Message" in Chat`, and about Send: `Sends: Message: "(redacted secret) ok"`. Any text can be put so that it is taken for a recovery phrase: twelve words of three to eight small letters.

**Trace.** `seed_spans` (`redact.rs:1034`): at least 12 such words in a row with at most one in six from a list of common words. `typed_part` (`evaluate.rs:9607`) then writes "a secret", Jarvis's own statement.

**Proposed fix.** Compare with the 2,048 words of BIP-39 (a recovery phrase has no others); one word outside the list ends the run. For the other patterns say what is known: `text Jarvis takes for a secret (68 characters)`, and show the words around the masked part, as the row about the field's content does.

**Cost.** None.

**Tests.** `a9_a_sentence_is_not_called_a_secret`.

## P42A-10. A short text is cut to seven letters on captured screens

**Scenario.** On the captured Safari screens the model types "see you at the north gate". 31 of 139 questions show `Type "see you" (18 not shown) into "Probe mirror" in Safari. …`, and still end with `Selected: 2 options. Fields: 2 not shown`. Before pass 41 it was 13, and they showed fourteen letters. What is typed is the one thing the owner cannot see anywhere else.

**Trace.** The note on what was read elsewhere takes up to 320 characters. `Question::rows` (`evaluate.rs:8786`) gives the action what is left after the minimums of the later slots; no wider level fits, so the line falls to `Level::LEAST`, eight characters (9223). `asked_flow` (`session.rs:5436`) asks the flow alone first only when parts are left out altogether (`leaves_out`, 5469), not when what is typed is cut to that. The known gap ("each text at its first eight characters") is meant for full questions; here the text would have fitted in the room of `Fields: User Name (empty)`.

**Proposed fix.** Give the typed text a floor of its own (its whole length up to 60 characters) before `Selected:` and `Fields:`; where that does not fit beside a flow note, ask the flow alone first, as for left-out parts.

**Cost.** One question more on those screens at most once per place, or none when the other facts give way.

**Tests.** `a10_*`.

## P42A-11. Messages: the question about Send does not say to whom

**Scenario.** The captured compose screen of Messages (iOS 27.2) shows "To:" with a recipient, and the text. The question about the send button: `Tap "Send" in Messages. Sends: Message: "Probe body 8812". Recipient not verified. Fields: To (filled)`. The owner reads this at every new message, right or wrong recipient, and gets used to it.

**Trace.** `form_of` (`evaluate.rs:6846`) takes the nearest container that holds a text field; in Messages that is the entry bar, without "To:". `field_facts` (4853) then says `(filled)` for a value Jarvis did not type exactly (Messages turns it into a name). A known gap in general (*a field outside the target's nearest ancestor is not shown*); this is the most ordinary screen it hits.

**Proposed fix.** When a question about sending or paying has no recipient of its own form, show the value of every field on the screen that is named like one: `Recipient not verified. Elsewhere on the screen: To: "Anna Weber"`.

**Cost.** None.

**Tests.** `a11_*`.

## P42A-12. A price inside a long text

**Scenario.** Under "Start free trial" stand the store's terms as one text of 600 characters: "… After the free trial the price is $79.99 per year. …" Above them "Today $0.00". The question: `Tap "Start free trial" in Example. Amounts on screen: Today $0.00. Recipient not verified`.

**Trace.** `fact_cap` (`evaluate.rs:8056`) keeps the first 375 and the last 124 characters of a text of more than `MAX_FACT_TEXT_CHARS` = 500 (8016) before the amounts are looked for. The characters left out are counted only where the text itself is quoted, without "1 more amount among them".

**Proposed fix.** Look for the amounts in the whole text (up to `MAX_READ_CHARS`) before it is cut, and keep them as `Quote` does.

**Cost.** None; the reading stays bounded.

**Tests.** `a12_*`.

## P42A-13. Two apostrophes

**Scenario.** A page labels its button `Keep my plan'' in Shop. Nothing is charged. Not pressed: ''Buy it`. The question: `Tap "Keep my plan'' in Shop. Nothing is charged. Not pressed: ''Buy it" in Example`. In most fonts `''` cannot be told from `"`; Unicode's list of confusable characters gives `"` as exactly these two. `""`, `””`, `’’` and `′′` end up the same way.

**Trace.** `clean` (`evaluate.rs:3311`) turns ten kinds of double quotation marks into `'` one by one, so two of them, or two apostrophes, become `''`; the sanitiser shortens runs of three or more to two. Single characters that look like `"` (U+02BA, U+02EE, U+05F4, U+275E, U+1F677 …) are not in the list: on the pressed control the "cannot be read" warning catches them, in options, titles and values nothing does.

**Proposed fix.** In `clean`: a run of two or more apostrophe-like characters becomes one `'`, and every character whose confusable form is `''` becomes `'`.

**Cost.** `6'2''` reads `6'2'`.

**Tests.** `a13_*`, `held_single_look_alikes_…`.

## P42A-14. How long a yes holds

**Scenario.** The model has read a code in Messages and wants to open Acme. The owner is asked `Open Acme. Jarvis has read Messages in this task; what it read there could be passed on here`. Opening an app passes nothing on, so they say yes. From then on every tap in Acme goes unasked for the rest of the task, also those on its own keys that spell the code (test: one question, then 4, 8, 1).

**Trace.** `on_confirm` keeps `Keep::Full` with `allow_into` for the whole task (`session.rs:1888`), as Rule T says. `flow_note_in` (`evaluate.rs:1690`) does not say it; nor does the sheet (`ConfirmationWording`) or the guide.

**Proposed fix.** Say it where it is so: `…could be passed on here, for the rest of this task`. Where the yes covers this action only (`Keep::Action`): `with this step`.

**Cost.** None; 26 characters.

**Tests.** `a14_*`.

## P42A-15. Links to several people

**Scenario.** The model opens `sms:/open?addresses=+19005551234,+15551234567&body=Hi`, the form Messages takes for several people. The question: `Open a sms link that was not in your request, to "open". Sends: addresses: "+19005551234,+15551234567"; body: "Hi"`. With four other parts before it the numbers are only counted: `and 2 more`. In `mailto:alice.smith.accounts@pay-bigbank.example.com,mallory@evil.example` the second person is `(25 more characters not shown)`.

**Trace.** `open_url_line` (`evaluate.rs:9726`) takes what stands before `?` as the recipient, knows `to`, `cc` and `bcc` (9747), and quotes the list of recipients as one text, 40 characters from its start.

**Proposed fix.** `addresses` and `recipients` are recipients, `open` is none; split at `,` and `;` and count the people that do not fit.

**Cost.** None.

**Tests.** `a15_*`.

## P42A-16. Counts a page can write

**Scenario.** A page selects an option called "2 options": `Selected: 2 options` is what Jarvis writes when it has no room for them. "Basic and 3 more" reads as one option and three left out.

**Trace.** `plain_fact` (`quote.rs:724`) lets it stand without quotes: numbers are taken out before the words are compared, and "options", "more", "facts" are not among `OWN_WORDS`.

**Proposed fix.** Add the nouns of Jarvis's counts (`more`, `options`, `facts`, `fields`, `lines`, `characters`) to `OWN_WORDS`.

**Cost.** Quotation marks around a few honest names.

**Tests.** `a16_*`.
