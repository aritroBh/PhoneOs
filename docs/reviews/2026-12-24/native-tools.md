# Tools without the screen: calendar, alarms, contacts, Shortcuts: second wave, 2026-12-24

One reviewer attacked what landed on 24 December in this area, across the borders of the single crates and screens; a second reader ran or traced every finding, tried to refute it and added what was missed. The line numbers are of the state of about 21:00 UTC. Where the second reader corrects a fix, the correction counts.

| Id | Severity | Finding | State |
|---|---|---|---|
| TOOL-1 | high | A Shortcut that ran is reported as "did not run", so it can be run a second time (paid or sent twice) | fixed in `b134270f` |
| TOOL-2 | high | Cancelling tomorrow's alarm ends the whole repeating alarm, and the question names only the one time | fixed in `b134270f` (the call says `repeats`, which also tells two alarms apart; no `all`) |
| TOOL-3 | medium | The same alarm or timer set twice rings twice, and neither of the two can be cancelled any more | fixed in `b134270f` |
| TOOL-4 | medium | An event the owner wants in a named calendar goes into the default one without a question, for example a private appointment into the work calendar that colleagues see | fixed in `b134270f` |
| TOOL-5 | medium | Ticking off a reminder with a long title can tick off a different one | fixed in `b134270f` |
| TOOL-6 | medium | About one in ten mobile numbers with country code from Germany, China or Brazil is hidden as a "card number": in the contact's result, in the question about the call, and in the final answer | fixed in `eac17890` |
| TOOL-7 | medium | Year and month of an appointment, reminder or alarm disappear for the model when its title or place has a word like code, PIN or login in it | fixed in `eac17890` |
| TOOL-8 | medium | A listed Shortcut with certain emoji, brackets, an arrow or quotes in its name is offered to the model but can never be run by a task | fixed in `eac17890`, two that read the same in `b134270f` |
| TOOL-9 | medium | Events, reminders, lists and songs with square brackets, an arrow, a backtick or certain emoji in the title cannot be deleted, ticked off, added to or played by the title the model was shown | fixed in `b134270f` |
| TOOL-10 | medium | A skill that stays inside Calendar or Reminders can never learn what day it is, and trying to ends the task | fixed in `eac17890` |
| TOOL-11 | medium | A skill is not offered the tools its own instructions name, because tools are chosen by the words of the request alone | fixed in `eac17890` |
| TOOL-12 | medium | "Put milk on my shopping list" is not offered the tool that adds a reminder | fixed in `b134270f` and `eac17890` |
| TOOL-13 | low | Ticking off a repeating reminder a second time also ticks off tomorrow's, so it does not remind then | fixed in `b134270f` |
| TOOL-14 | low | A repeating alarm asked for on a day outside its days does not ring on that day, and the reason given is false | fixed in `b134270f` |
| TOOL-15 | low | contacts_find for "Sam" keeps quiet about Sam Rivera and Sam Lee when one card is named just "Sam" | fixed in `b134270f` |
| TOOL-16 | low | A one-time alarm for 7 in the morning rings at 9 after a flight, while a daily one still rings at 7 | fixed in `b134270f` |
| TOOL-17 | low | "Pause the music" is answered with "Paused" while another app goes on playing | fixed in `b134270f` |
| TOOL-18 | low | After its list file is damaged Jarvis denies having an alarm that still rings every day, and cannot cancel it | fixed in `b134270f` (the tool names lost ones; the owner cancels them in Connections) |
| TOOL-19 | medium | A Shortcut whose name has only short words, such as "TV on" or "Get up", is not offered when the owner asks for it by exactly that name | fixed in `eac17890` |
| TOOL-20 | medium | Deleting a meeting that others are invited to cancels it for all of them, and neither the question nor the result says so | fixed in `b134270f` |
| TOOL-21 | low | A song or album with a name longer than 60 characters cannot be chosen among several: the name the tool itself shows is answered with "Nothing in the music library is called ..." | fixed in `b134270f` |
| TOOL-22 | low | A Shortcut's answer that is already there when the time is up can be thrown away by the timer of the wait, and its test fails now and then on a busy computer | fixed in `76faacdd` (found by the random runs of the whole test suite) |

## TOOL-1. A Shortcut that ran is reported as "did not run", so it can be run a second time (paid or sent twice)

`Shell/Sources/JarvisKit/Tools/Native/ShortcutTools.swift:215`, high

**Scenario.** 1. The Shortcut "Pay Rosa" (sends 20 EUR) is on the owner's list. 2. The owner asks "Pay Rosa". Jarvis is behind another app, which is normal during a task, so the app itself cannot open the link and the runner does. 3. The runner opens the link and Shortcuts pays. 4. The runner's reply does not arrive: the call takes longer than the client's 18 s or the server's 16 s (the call goes on behind that limit), or the connection closes after the command was written. A third way: the phone locks right after the opening (a Shortcut "Good night" that ends with Lock Screen), and the runner replies ok=false with "the phone locked as open_url(...) ran". 5. RunnerLinkOpener turns each of these into .refused, and run() forgets the token and says that nothing was opened.

**What happens.** The model and the owner are told that nothing ran. An answer of Shortcuts that has already arrived is thrown away. The model calls the tool again, or the task ends as "Not confirmed: the last step failed (... did not run ...)" and the owner asks again: 20 EUR go out twice. With "ask every time" on, the owner approves the second run because he was told the first one did not happen. With it off, nobody is asked.

**What should happen.** "Did not run" only when nothing can have left ("was not sent", a clear refusal, no connection before the request was written). In every other case wait for Shortcuts' answer and, if none comes, say that the Shortcut may have run and must not be started again.

**Proposed fix.** NativePorts.swift 287: a third case `LinkOpening.unclear(String)`. ShortcutTools.swift 210-217: errors from before the request was written (no connection, RequestNotSent, CommandOutdated) stay .refused; every other throw, and a result with failure .deviceLocked from after the command (PhoneRunner.swift 399, not 434), becomes .unclear. ShortcutTools.swift 192-200: treat .unclear like .opened (wait for `returns.answer`, never try the next opener), and without an answer return an ending worded "may or may not have run; do not start it again".

**Test.** ShortcutToolTests: a runner that opens the link, gives `returns` the link `.../ran?result=20%20EUR%20sent` and then throws `JarvisRunnerError.timedOut` (second case: `.unreachable`; third: returns `.deviceLocked("the phone locked as ... ran")`). Expect "ran. Its answer: 20 EUR sent". Without the return link, expect a text that says it may have run and never "did not run". The existing test (163-190) only uses a runner that says ok or refuses clearly.

**Trace.** Path: ShortcutTools.swift 192-203 (openers, 201 forget, 202 notOpened) -> 207-218 (213 not ok -> refused, 215 every throw -> refused) -> 252-253 "did not run". Where the unclear answers come from: RunnerServer.swift 302-312 (error reply at its limit while the call may go on), JarvisRunnerClient.swift 181 and 256-268 (timedOut, unreachable after writing; the comment at 277 says a perform may have left), PhoneRunner.swift 396-400 (locked after the command), XCUITestPhoneRunner.swift 861-866 (opens, answers ok). For commands the same cause is fixed (SessionDriver.swift 413-419, RUN-2); this opener was missed. End of task: session.rs 3326-3332. Run (ReviewToolsTests.swift; link opened once, answer "20 EUR sent" already received): "The Shortcut “Pay Rosa” did not run: Jarvis is not in front; the runner did not open it: Jarvis's runner did not answer perform within 18.0 seconds."; "...: Jarvis's runner is unreachable: the connection closed."; "...: the phone locked as open_url(shortcuts://x-callback-url/run-shortcut?name=Pay%20Rosa&x-success=...".

**Second reader: confirmed, high.** Ran the whole chain (core, SessionDriver, the real runner client and server in memory, limits scaled down). The runner opens the link once, Shortcuts answers, and the opening outlasts the server's limit. The tool then says 'The Shortcut "Pay Rosa" did not run: ... the runner did not open it', the owner reads 'Not confirmed: the last step failed (... did not run ...)', and a model that calls again opens the link a second time.

No guard stops it:
- ShortcutTools.swift 207-218 turns every ok=false and every throw into .refused.
- RunnerServer.swift 303-313 replies .error at its limit while the call may go on.
- JarvisRunnerClient.swift 236-270 throws the same .timedOut and .unreachable before and after the write.
- PhoneRunner.swift 396-400 says .deviceLocked for a command that was carried out.
The existing test (ShortcutToolTests 163-190) only has a runner that says ok or refuses clearly.

One correction to the scenario. Within one task the second run is always asked about (flow question 'Run the Shortcut "Pay Rosa". Jarvis has read the tool ... in this task'). A name that reads as a payment or purchase is asked about in every task. None of these questions says that it may already have run, so the owner approves on the false 'did not run'. With 'ask every time' off, 'On my way', 'Good night' or 'Text Rosa' runs again in the next task with no question at all (run).

The opener is unchanged in the newest state (wt-push). Probe: (scratch copy)

**Second reader on the fix.** As proposed (third case .unclear, treated like .opened, never the next opener), with three additions.
(a) Only these stay .refused: CommandOutdated, no key or no connection, and a plain ok=false without .deviceLocked. The client's .timedOut and .unreachable do not say whether the command had left, so they count as unclear in this copy. The newest state has CommandNotSent ('nothing left') and RunnerFailure.unanswered for exactly this: use both there. Treat .deviceLocked as unclear in every case.
(b) Measure the wait for Shortcuts' answer from the start of run(), inside the driver's 30 s tool limit. After an 18 s timeout another 25 s would be cut off by the driver and the answer lost. An answer that is already there is used at once.
(c) Without an answer, throw ToolError.unanswered (it exists in the newest state), so the core asks the owner before the same call leaves again. Wording: 'may have run; do not start it again before looking'.

## TOOL-2. Cancelling tomorrow's alarm ends the whole repeating alarm, and the question names only the one time

`Shell/Sources/JarvisKit/Tools/Native/AlarmTools.swift:135`, high

**Scenario.** 1. Jarvis has set an alarm for every day at 07:00. 2. On Thursday evening, 2026-12-24, the owner says "I'm off tomorrow, cancel tomorrow's alarm". 3. alarms_list shows "Fri 2026-12-25T07:00 “Alarm”, every day at 07:00". The model calls alarm_cancel {"time":"2026-12-25T07:00"}, as the tool's description asks. 4. The sheet asks "Cancel this alarm?" with "Run alarm_cancel (time: 2026-12-25T07:00)". The owner approves exactly that.

**What happens.** The whole repeating alarm is gone. Neither the question nor a refusal says so before; only the tool's result to the model has "every day at 07:00" in it. From Saturday on nothing rings and the owner oversleeps.

**What should happen.** One ring named must not end all of them without saying so. The port can only cancel the whole alarm, so either Jarvis refuses with that reason, or the question the owner answers says that every day is meant.

**Proposed fix.** AlarmTools.swift 135: when `record.weekdays != nil` and the call does not say that all of it is meant, refuse: "it rings every day at 07:00 and one ring cannot be left out; to end all of them call again with all=true". Add an optional boolean `all` to alarm_cancel (NativeToolSpecs.swift 176-187 and core/jarvis-sim/tools/native.json); it then stands in the question by itself. Say in the result "all its rings".

**Test.** NativeToolTests: alarm_set {time 2026-12-25T07:00, repeats daily}, then alarm_cancel {time 2026-12-25T07:00}: must be refused with "every day at 07:00" and the alarm must still be there; with all=true it is cancelled.

**Trace.** alarm_cancel matches the next ring by its minute (AlarmTools.swift 124-127, `next` 168-176) and then cancels the id (135) and drops the record (136). The question is built from the arguments alone (evaluate.rs 8670-8705) under the title "Cancel this alarm?" (ToolWording.swift 75). ARCHITECTURE 812 promises "Deleting takes one occurrence of a series" for events; for alarms nothing is said. The existing cancel tests (NativeToolTests 483-498) use one-time alarms only. Run (ReviewToolsTests.cancellingOneMorning, review_tools_shown.rs): question "Run alarm_cancel (time: 2026-12-25T07:00)"; result "Cancelled: Fri 2026-12-25T07:00 “Alarm”, every day at 07:00."; alarms left: 0.

**Second reader: confirmed, high.** Ran with core, driver and the sheet's own texts. alarm_set 2026-12-25T07:00 daily, then 'I'm off tomorrow, cancel tomorrow's alarm' with alarm_cancel {time: 2026-12-25T07:00}. The owner sees 'Cancel this alarm?' and 'Run alarm_cancel (time: 2026-12-25T07:00)'. After his yes, 0 alarms are left. The same happens with {title: Alarm}.

AlarmTools.swift 119-138 never looks at record.weekdays, and the question is built from the arguments alone (evaluate.rs 8670-8705). Only the result, after the deed, contains 'every day at 07:00'. The cancel tests (NativeToolTests 483-498) use one-time alarms only.

High, because the owner agreed to lose one ring and oversleeps on every later day. The tool's logic is unchanged in the newest state.

**Second reader on the fix.** As proposed: refuse when record.weekdays is set and the new optional boolean `all` is not true, also when only the title is given. Add `all` to NativeToolSpecs.swift and native.json. The refusal should say what is possible: 'it rings every day at 07:00 and one ring cannot be left out; ask the owner whether to end all of them (all=true)'. ToolWording should then ask 'Cancel this alarm for every day?', because the title is what the owner reads. The result says that all rings are cancelled.

## TOOL-3. The same alarm or timer set twice rings twice, and neither of the two can be cancelled any more

`Shell/Sources/JarvisKit/Tools/Native/AlarmTools.swift:81`, medium

**Scenario.** A: the owner says "Wake me every day at 7" on Monday and again on Thursday, or the first answer is lost at the driver's 30 s limit and the model calls alarm_set again. B: he has an alarm for weekdays at 7, and his "Good night" routine sets one for tomorrow at 7. C: two 10-minute timers without a title. Then he says "cancel my alarm", and the model tries by title, by time and by both.

**What happens.** alarm_set and timer_set save the second one without a word and without a question. Every alarm_cancel is refused, also with everything the tool takes: "Nothing was cancelled: 2 match: Fri 2026-12-25T07:00 “Alarm”, every day at 07:00; Fri 2026-12-25T07:00 “Alarm”, every day at 07:00. Give both title and time." Both had been given. With two daily alarms this never resolves itself, and the Clock app does not manage them (they are Jarvis's own, ARCHITECTURE 814).

**What should happen.** As for events and reminders (ARCHITECTURE 812): the same one a second time adds nothing and says so. And whatever Jarvis set, Jarvis can cancel.

**Proposed fix.** AlarmTools.swift 81 and 96, before saving: if `current().known` has one with the same kind, title, time and weekdays, fail with "Nothing was set: it is there already, ...". AlarmTools.swift 132: when title and time are given and all matches are identical, cancel one of them; when they differ, let an optional `repeats` argument (the same choice as alarm_set, plus "once") tell them apart, and name that argument in the refusal.

**Test.** NativeToolTests: alarm_set with the same time and repeats twice leaves one alarm, and the second call says "there already". With a weekday alarm and a one-time alarm at the same minute, some set of arguments cancels exactly one of them.

**Trace.** setAlarm 65-88 and setTimer 90-98 go straight to save (100-108) without looking at the list; compare CalendarTools.swift 59-63 and ReminderTools.swift 49-52. cancel 124-133 knows only title and minute. Run: review_tools_questions.rs "alarm twice: 0 questions []; 2 calls reached the phone"; ReviewToolsTests.sameAlarmTwice, weekdaysAndOnce and twoTimers fail with the refusals quoted above ("2 match: Fri 2026-12-25T07:00 “Alarm”, Monday to Friday at 07:00; Fri 2026-12-25T07:00 “Alarm”"; "2 match: timer Thu 2026-12-24T20:23 “Timer”; timer Thu 2026-12-24T20:23 “Timer”").

**Second reader: confirmed, medium.** Ran: the daily 07:00 alarm set twice gives two alarms without a word. alarm_cancel with the title, with the time, and with both is refused each time: '2 match: ... Give both title and time.' iOS still has 2.

AlarmTools.swift 65-108 saves without looking at the list, and 124-134 knows only title and minute. calendar_add (CalendarTools 60-63) and reminders_add (ReminderTools 49-52) do have the check. In this copy there is no way out, since the Clock app does not show Jarvis's alarms. In the newest state the owner can end them by hand in Connections (AlarmTools.cancel(id:)); the tools themselves are unchanged.

**Second reader on the fix.** Before saving, refuse an identical one as proposed (for a timer: same title and same end minute).

Correction for alarm_cancel: when all matches are the same in kind, title, minute and weekdays, cancel all of them and say how many. Cancelling only one, as proposed, leaves the twin ringing at the very time the owner just cancelled. For matches that differ, the optional `repeats` argument (with 'once') as proposed, named in the refusal.

## TOOL-4. An event the owner wants in a named calendar goes into the default one without a question, for example a private appointment into the work calendar that colleagues see

`Shell/Sources/JarvisKit/Tools/Native/NativeToolSpecs.swift:58`, medium

**Scenario.** 1. The phone's default calendar is "Work", shared with colleagues. 2. The owner says "Put the interview at Acme in my private calendar on Monday at 3". 3. The model's calendar_add with "calendar":"Private" is refused ("the tool has no parameter"), or it leaves the argument out, because the listed signature has none. 4. It calls calendar_add {"title":"Interview at Acme","start":"2026-12-28T15:00"}.

**What happens.** The event is saved in "Work". Nothing asks, because the title is the owner's words and the tool counts as harmless. Only afterwards the result says "Added to the calendar “Work”". The tool cannot move it.

**What should happen.** The event goes to the calendar the owner named, or nothing is added and he is told that this calendar cannot be chosen.

**Proposed fix.** Give calendar_add an optional `calendar` argument, as reminders_add has `list`: `CalendarPort` gets `calendars()` (those that can be changed) and `add(_:to:)`; CalendarTools.add resolves the name like ReminderTools.existingList (88-93). Until then the one-line description must say that it adds to the usual calendar only and is not to be used when another one is named.

**Test.** NativeToolTests with defaultCalendar "Work" and a second calendar "Private": calendar_add with calendar "private" saves into "Private"; an unknown name is refused with the names there are.

**Trace.** NativeToolSpecs.swift 58-73 (title, start, end, day, place, notes), NativePorts.swift 94-95 ("in the owner's default calendar"), CalendarTools.swift 64-66. Unknown arguments are refused in tools.rs 271-276 and ToolRegistry.swift 60-63, so the model learns only that the argument does not exist. No document names this as a limit (ARCHITECTURE 796-818, QA T1-T4 checked). Run: review_tools_questions.rs "calendar named by the owner: 0 questions []; 1 calls reached the phone"; ReviewToolsFourth.theCalendarTheOwnerNames: "with calendar: FAILED: invalid arguments: the tool has no parameter 'calendar'", "without: Added to the calendar “Work”: Mon 2026-12-28T15:00 to 16:00 “Interview at Acme”."

**Second reader: confirmed, medium.** calendar_add has no such argument (NativeToolSpecs.swift 58-73), and the port saves 'in the owner's default calendar' (NativePorts.swift 94-95). Ran: with calendar=Private, 'invalid arguments: the tool has no parameter 'calendar''. Without it, 'Added to the calendar "Work": Mon 2026-12-28T15:00 to 16:00 "Interview at Acme"'.

Nothing asks on the way, because the title is the owner's words and the tool counts as harmless. The result names the calendar only after the event is in, and no tool can move it. ARCHITECTURE 796-818, QA and CHECKLIST do not name it as a limit. The files are identical in the newest state.

**Second reader on the fix.** As proposed: an optional `calendar` argument, resolved like ReminderTools.existingList among the calendars that can be changed; an unknown name is refused with the names there are. Two additions: the duplicate check (CalendarTools.swift 60) must then look only at the chosen calendar, and two calendars of the same name in different accounts must be refused, not the first one taken. Until then the one-line description says that it adds to the usual calendar only.

## TOOL-5. Ticking off a reminder with a long title can tick off a different one

`Shell/Sources/JarvisKit/Tools/Native/ReminderTools.swift:76`, medium

**Scenario.** 1. Two open reminders in the list Home: "Send the signed insurance papers for the house in Freiburg to the bank" (due Mon 28) and "... to Aunt Rosa" (due Sat 26). 2. The owner has done the one for the bank and says so. 3. reminders_find cuts titles at 60 characters and shows both as “Send the signed insurance papers for the house in Freiburg…”. 4. The model calls reminders_done with that title, as the description asks ("its title as reminders_find shows it"). 5. The question shows the same cut title, so the owner cannot tell which one is meant, and approves. Second case, without any question: reminders "Call…" and "Call the doctor" (due today); the owner says "tick off Call…".

**What happens.** The one due first is completed: Aunt Rosa's, not the bank's. The result says "1 more of this title stay open; this was the one due first", although the titles differ. In the second case "Call the doctor" is marked as done. There is no tool to undo it.

**What should happen.** A cut title that fits several reminders with different full titles is refused, with what tells them apart. An exact title wins over a cut one.

**Proposed fix.** ReminderTools.swift 64-76: first take reminders whose `PlainText.key` equals the given title. If only the cut form matches and the matches have different full titles, fail and list them (longer titles, due days). Add an optional `day` argument to choose by due day, because the model can never see the end of a cut title.

**Test.** NativeToolTests: the two reminders above; reminders_done with the title as reminders_find shows it changes nothing and names both due days. With "Call…" and "Call the doctor", "Call…" completes the one called exactly so.

**Trace.** entry cuts at 60 (ReminderTools.swift 120), PlainText.names accepts a cut title as a prefix (PhoneClock.swift 273-277), done takes `named.first` when all are in one list (72-76). calendar_delete refuses the same situation (CalendarTools.swift 83-88). The test at NativeToolTests 341-343 fixes this only for two reminders of exactly the same title. Run: ReviewToolsTests.cutTitles: find showed the bank's, result "Marked as done: ... due Sat 2026-12-26, list Home. 1 more of this title stay open; this was the one due first." -> ["rosa"]; titleThatEndsWithDots -> "Marked as done: “Call the doctor”". Question (review_tools_questions.rs): "Run reminders_done (title: Send the signed insurance papers for the house in Freiburg…). This text is not from your request"; for "Call…" 0 questions.

**Second reader: confirmed, medium.** Ran: reminders_find for the bank's reminder shows 'Send the signed insurance papers for the house in Freiburg...' (cut at 60). reminders_done with exactly that text completes Aunt Rosa's (due first) and says '1 more of this title stay open', although the full titles differ. A short 'Buy...' completes 'Buy milk' while 'Buy bread' also fits.

ReminderTools.swift 64 takes every title that begins so, and 65/76 takes the first when all are in one list. The only test (NativeToolTests 341-343) has two reminders with the same full title. ARCHITECTURE says of events, reminders, alarms and music: 'Two that match are refused with both named and which argument tells them apart', and calendar_delete does that (CalendarTools 83-88).

**Second reader on the fix.** As proposed. An exact full title wins. A cut title that fits several different full titles is refused, listing them with their due days and more of the title (120 characters, say). An optional `day` argument chooses by due day; the same argument serves the finding about repeating reminders. Two reminders of exactly the same title in one list can stay as they are (the one due first).

## TOOL-6. About one in ten mobile numbers with country code from Germany, China or Brazil is hidden as a "card number": in the contact's result, in the question about the call, and in the final answer

`core/jarvis-safety/src/redact.rs:217`, medium

**Scenario.** 1. Anna's number in the contacts is +49 151 23456787 (13 digits that happen to pass the card check; one 13-digit number in ten does). 2. The owner says "Call Anna". 3. contacts_find finds her. 4. The model opens tel:+4915123456787, or runs the owner's Shortcut "Call number" with the number as text.

**What happens.** The model reads "Anna Schmidt: mobile +(redacted card)" and cannot call or text her. Where it does have the number, the owner is asked "Open tel:+(redacted card)" or 'Run the Shortcut "Call number" (text: +(redacted card))' and approves a call without seeing whom. The final answer reads "Called +(redacted card)."

**What should happen.** A number written with + and a country code is a phone number and stays readable. The file's own header says so (line 21: "Phone numbers, dates, times, prices and ordinary numbers are left alone").

**Proposed fix.** redact.rs 217-222, card_spans: skip a run of digits whose character before is `+` (code_spans has the same rule at 745). Optionally also a run that starts with 00 and a country code.

**Test.** core/jarvis-safety/tests/redact.rs: `redact("mobile +49 151 23456787")` and `redact("tel:+4915123456787")` come back unchanged, while a card number without a plus is still masked. `ordinary_numbers_are_kept` has only shorter numbers today.

**Trace.** card_spans starts at any digit run without looking at what stands before it (217-218) and masks 13 to 19 digits that pass the check (260). A German number 015x or 0176 has 49 + 11 = 13 digits, a Chinese mobile number 86 + 11, a Brazilian one 55 + 11. Way to the model: session.rs 5407-5409 -> clean -> redact; to the question: evaluate.rs 8666 and 8686-8690; to the answer: session.rs 5419. Run (review_tools_shown.rs, review_tools_prompt.rs, review_tools_offer.rs) printed exactly the texts above; "+86 138 1234 5676" does not pass the check and stayed.

**Second reader: confirmed, medium.** Ran: '+49 151 23456787' from contacts_find reaches the model as '+(redacted card)'. The questions read 'Open tel:+(redacted card)' and 'Open a sms link that was not in your request, to "+(redacted card)"', while the link leaves with the real number. The answer reads 'Called Anna at +(redacted card).'

Of 2,000 random numbers each, hidden were: Germany 015x 211, the same written 0049 202, China 203, Brazil 191, Indonesia 191, Austria with 13 digits 185. German numbers with 12 digits (0171 ...), US and French numbers: 0.

card_spans (redact.rs 214-272) does not look at what stands before the run; code_spans does (745). No test has a 13-digit number. The filter also runs over every screen (session.rs 772, redact_screen), so an unsaved number in Messages or the call list is hidden from the model too.

**Second reader on the fix.** In card_spans leave a run alone when it follows `+` and has at most 15 digits in all (the longest international number), or when it starts with 00 and has at most 17. Do not exempt every run after a plus: '+4111 1111 1111 1111' (16 digits) is masked today and should stay so. The 00 form is not optional, it is hidden just as often. Tests: the two texts proposed, '0049 151 23456787' unchanged, the 16-digit number after a plus still masked.

## TOOL-7. Year and month of an appointment, reminder or alarm disappear for the model when its title or place has a word like code, PIN or login in it

`core/jarvis-safety/src/redact.rs:744`, medium

**Scenario.** 1. The calendar has "Code review" on Tue 2027-01-05 at 14:00. 2. The owner asks "When is my code review?" or "Delete the code review in January". 3. calendar_find answers with the event. The same happens with a place such as "door code at the bell", a reminder "Change the bank PIN" and an alarm "Login shift".

**What happens.** The prompt says: "calendar_find ... -> ok; data from calendar_find: "1 event from Thu 2026-12-24 to Sun 2027-01-31: Tue (redacted number)-05T14:00 to 15:00 “Code review”."" The year and the month are gone, so the model has to guess them for its answer, for calendar_delete's `day` or for an alarm. The final answer passes the same filter, so even a right date is shown to the owner without its month.

**What should happen.** Dates stay as they are, as the header of the file says (line 21) and as the function's own comment promises for dates (694-695).

**Proposed fix.** redact.rs 744-750, code_spans: a digit group directly followed by `-` and a digit is the head of a date or a longer number and no candidate. The present exemption counts three dash-joined groups, but in "2027-01-05T14:00" the third one is the word "05T14", so the date has only two.

**Test.** core/jarvis-safety/tests/redact.rs: `redact("Tue 2027-01-05T14:00 to 15:00 “Code review”")` is unchanged, while "Your code is 482913" is still masked. In jarvis-agent: the history line of a calendar_find result keeps the date.

**Trace.** words() makes one word of letters and digits (616-643), so 2027 and 01 form a dash-joined cluster of 2 groups and 6 digits; 744-750 make it a candidate (`!(dashed && groups > 2)` does not apply); a keyword within 30 words of the same sentence masks it (751-760, CODE_KEYWORDS 521-538). Way: session.rs 5407-5409 for results, 5419 for the answer. Run (review_tools_prompt.rs, review_tools_shown.rs): "Tue (redacted number)-05T14:00 to 15:00 “Code review”"; "Wed (redacted number)-06T10:00 ... “Dentist”, ... door code at the bell"; "“Change the bank PIN(redacted secret), due Mon (redacted number)-15T09:00"; "Alarm set: Fri (redacted number)-25T07:00 “Login shift”".

**Second reader: confirmed, medium.** Ran: 'Tue 2027-01-05T14:00 to 15:00 "Code review"' becomes 'Tue (redacted number)-05T14:00 ...'. The same happens with 'door code' in the place, 'log in' in the notes, 'Change the bank PIN' and 'Login shift'; 'Planning' stays whole.

words() makes '05T14' one word (redact.rs 616-643), so the date has only two dash-joined digit groups and the exemption at 746 does not apply. A plain '2027-01-05' is kept. The prompt and the final answer are affected; the questions are not: I ran calendar_delete, calendar_add and alarm_cancel with such titles, and their questions showed whole dates.

**Second reader on the fix.** The proposed rule (a digit cluster directly followed by `-` and a digit is no candidate) cures the time stamps and keeps '482-913' masked. Two parts are missing.
(a) An answer in words: 'Your code review is on Tuesday, January 5, 2027' still becomes 'January 5, (redacted number)'. Treat four digits from 1900 to 2099 as a year when they follow a month name, or a month name and a day.
(b) A title that ends in PIN, CVV, password or passcode loses its closing quotation mark: '"Change the bank PIN", due ...' becomes '"Change the bank PIN(redacted secret), due ...', because labelled_secret_spans (redact.rs 345-360) takes the quotation mark as the value. A value needs at least one letter or digit.

## TOOL-8. A listed Shortcut with certain emoji, brackets, an arrow or quotes in its name is offered to the model but can never be run by a task

`core/jarvis-agent/src/tools.rs:256`, medium

**Scenario.** 1. The owner lists his Shortcut "☀️ Good morning" (a sun with the invisible emoji sign U+FE0F, as the iPhone keyboard types it), "Home [night]", "Lights -> off" or "Say "hi"". The form accepts it, and "Run once to test" works. 2. He says "Good morning". 3. The prompt lists the tool with a cleaned name, without the invisible sign, or as "Home (night)", "Lights -› off", "Say 'hi'". 4. The model calls it by the name it was shown.

**What happens.** "failed: there is no tool ...; tools: ...", and the list in that message has the same cleaned name again. The model cannot get it right, the Shortcut never runs, and nothing tells the owner why.

**What should happen.** The name the prompt shows calls the tool.

**Proposed fix.** tools.rs 256-264, check_call: a third step after the exact and the case-insensitive comparison: the one tool whose name, passed through the same `clean` as in session.rs 3250, equals the given name passed through `clean`. If two tools would match, none does.

**Test.** jarvis-agent: a tool `shortcut_run:☀\u{fe0f} Good morning`; the model calls it exactly as the first prompt lists it; the call must reach the phone under the real name. The same for "Home [night]", "Lights -> off", "Say \"hi\"", "Good  night".

**Trace.** The list is written with clean(signature) (session.rs 3250), and clean changes `[ ] < >`, backticks, quotes, runs of spaces and of `---` and removes invisible characters (sanitize.rs 46-93, text.rs 17-55: U+FE00-FE0F, U+200B-200F). check_call compares with the raw name (tools.rs 256-264); the error repeats the cleaned names (session.rs 3740-3753). ListedShortcut.problem accepts all these names (Connections.swift 197-215), on purpose for emoji. Run (review_tools_prompt.rs), calls that reached the phone: "Log water" 1; "☀️ Good morning" 0; "❤️ Rate" 0; "⏱️ Pomodoro" 0; a family emoji 0; "Home [night]" 0; "Lights -> off" 0; "Say \"hi\"" 0; "Good  night" 0; "Focus --- on" 0.

**Second reader: confirmed, medium.** Ran: each name was called exactly as the first prompt lists it. 'Log water' reached the phone 2 of 2 times. A name with U+FE0F, 'Home [night]', 'Lights -> off' and 'Say "hi"' reached it 0 times, and the error lists the same cleaned name again.

check_call (tools.rs 256-264) compares the raw name, first exactly and then without ASCII case, while the prompt has clean(signature) (session.rs 3250). ListedShortcut.problem (Connections.swift 197-215) refuses only characters that are not drawn, and U+FE0F passes. 'Run once to test' does not go through the core, so it works and the owner gets no hint.

**Second reader on the fix.** As proposed: a third step in check_call that compares clean(given) with clean(name), both without case. If two listed names look the same after cleaning, call neither and say that two Shortcuts have this name; better still, refuse the second one when it is listed.

## TOOL-9. Events, reminders, lists and songs with square brackets, an arrow, a backtick or certain emoji in the title cannot be deleted, ticked off, added to or played by the title the model was shown

`Shell/Sources/JarvisKit/Tools/Native/PhoneClock.swift:273`, medium

**Scenario.** 1. On Friday the calendar has "[Work] Standup" (titles like this are common in synced calendars). 2. The owner says "Delete my work standup on Friday". 3. calendar_find's result reaches the model as “(Work) Standup”. 4. It calls calendar_delete {"title":"(Work) Standup","day":"2026-12-25"}, and the owner approves the question. The same with a reminder "Berlin -> Rome", a list "❤️ Family", and the songs "Blue Monday [2016 Remaster]" and "Blue Monday [12-inch]", where the tool asks for the whole name.

**What happens.** "Nothing was deleted: no event “(Work) Standup” starts then. On Fri 2026-12-25 there is: Fri 2026-12-25T09:00 to 10:00 “[Work] Standup”." The model again reads this with round brackets, so what it is told to use is what it just used. It runs in circles until it gives up or taps through the Calendar app.

**What should happen.** A title as the model was shown it names the event, the reminder, the list or the song.

**Proposed fix.** PhoneClock.swift 267-269, PlainText.key (used by `names`, `matches`, MusicTools.isExactly and ReminderTools.existingList): apply the core's changes to both sides before comparing (`[`/`(`, `]`/`)`, `<`/`‹`, `>`/`›`, backtick/`'`, runs of three or more of `~#=*_-'` to two, drop U+FE00-FE0F and U+200B-200F). Best through one function of the core over the bridge, so the two cannot drift apart.

**Test.** NativeToolTests: for each title in ["[Work] Standup", "Sam <> Anna", "Berlin -> Rome", "Review `api`", "Focus --- on", "❤️ Anniversary"]: pass it through the core's sanitizer, then calendar_delete and reminders_done with that text must succeed; the same for a list name and for one of two versions of a song.

**Trace.** Results go through safe_text -> clean -> sanitize (session.rs 5407-5409, sanitize.rs 46-93). `names` compares case, accents and width only (PhoneClock.swift 267-277); used in CalendarTools.swift 78, ReminderTools.swift 64 and 90, AlarmTools.swift 125, MusicTools.swift 50-54. MODEL-13 (known) is about the owner's request, not about tool results. Run: review_tools_titles.rs shows what the model reads ("[Work] Standup" -> "(Work) Standup", "Berlin -> Rome" -> "Berlin -› Rome", "❤️ Anniversary" without U+FE0F). ReviewToolsFourth.swift gives those titles back: all 7 titles refused by calendar_delete and reminders_done, all 3 lists refused ("there is no list “(Home) Shopping”; the lists are “[Home] Shopping”"), the song refused; "Standup" works. Run on Linux; Apple's text comparison may treat U+FE0F differently, the brackets, arrows, backtick and dashes not.

**Second reader: confirmed, medium.** Ran both sides.
Core: '[Work] Standup' is shown as '(Work) Standup', 'Sam <> Anna' and 'Berlin -> Rome' with other arrow signs, 'Review `api`' with plain quotes, and U+FE0F is dropped.
Swift: calendar_delete '(Work) Standup' gives 'no event ... starts then. On Fri 2026-12-25 there is: ... "[Work] Standup"'. reminders_done and a list name fail the same way.

PlainText.key (PhoneClock.swift 267-269) folds case, accents and width only. The refusal passes the same cleaning, so the model reads round brackets again and cannot learn the right name. MODEL-13 is about the owner's words in the prompt, a different place. Still so in the newest state.

**Second reader on the fix.** Do it in PlainText.key, for both sides; that also cures alarm_cancel (AlarmTools.swift 125) and the searches by text (`matches`). A call over the bridge for every title is slow in a library of thousands of songs. So keep a small Swift copy of the table, held to the core by a test that sends the same list of titles through both.

## TOOL-10. A skill that stays inside Calendar or Reminders can never learn what day it is, and trying to ends the task

`core/jarvis-safety/src/confine.rs:112`, medium

**Scenario.** 1. The owner makes a skill "Appointments" with the app Calendar and "Only those of these apps" on, and the Calendar connection is on. 2. He says "Add the dentist on Friday at 3". 3. The first prompt lists clock_now and says "Call clock_now first to know what day it is." 4. The model does so, and does it a second time.

**What happens.** "failed: not allowed: the skill 'Appointments' works only in its own apps, and tool clock_now is not tied to one of them nor allowed by the skill". The second try ends the task as Blocked, after 2 steps and 0 tool calls. A model that goes on without the clock guesses the date. The skill editor has no field for tools, so the owner cannot allow it either.

**What should happen.** The clock reads nothing of the owner's and changes nothing. It is allowed in every skill, above all when the prompt demands it.

**Proposed fix.** confine.rs 112: `None if spec.is_public_fact() || skill.tools.iter().any(|t| t == tool_name) => Verdict::Allow`. Also leave tools out of the list that the skill would refuse (session.rs 3236-3243).

**Test.** jarvis-agent: a confined skill with apps [com.apple.mobilecal], the tools clock_now and calendar_add, the model calls clock_now, then calendar_add: both reach the phone and the task succeeds. The existing test confine.rs 251-267 (`app_less_tools_need_the_skill_allow_list`) uses a tool that is not a public fact, so it still holds.

**Trace.** confine.rs 105-117 (clock_now has app None and is not in skill.tools) -> session.rs 3894-3898 Reject::AppDenied -> 3457-3462 (MAX_APP_DENIALS = 2 ends the run). The note comes from tools.rs 136-147. The skill editor offers only the switch (SkillsView.swift 720), no list of tools. Run (review_tools_skill.rs): history "1. call_tool clock_now {} -> failed: not allowed: ...", 0 tool calls, outcome Blocked after 2 steps.

**Second reader: confirmed, medium.** Ran a confined skill with the app Calendar. The first prompt says 'Call clock_now first to know what day it is.' The first call is refused. The second ends the task: 'Blocked: the skill 'Appointments' works only in its own apps, and tool clock_now is not tied to one of them nor allowed by the skill.', with 0 tool calls. With one try, the model goes on, adds an event on a guessed date, and the task counts as Success.

SkillContext.tools would allow it (confine.rs 112), but the skill editor has no field for tools. The test at confine.rs 251-267 uses a tool that is no public fact, so it does not show the opposite.

**Second reader on the fix.** Allow spec.is_public_fact() at confine.rs 112. In addition offered_tools (session.rs 3236) should leave out every tool the next step would refuse, using the same function that refuses:
- Tools outside a confined skill's apps. Run: a skill that stays in Messages and Maps is shown eight tools and may use none of them.
- Tools of apps on the owner's deny list. Run: with Calendar denied, calendar_find is still listed and two calls end the task as Blocked.

## TOOL-11. A skill is not offered the tools its own instructions name, because tools are chosen by the words of the request alone

`core/jarvis-agent/src/session.rs:3240`, medium

**Scenario.** 1. Calendar, Reminders, Contacts, Alarms and Music are switched on and the Shortcut "Lights off" is listed. 2. A skill with the trigger "good night" says: "Play the playlist Sleep, remind me tomorrow to take the vitamins, then run my Shortcut Lights off." 3. The owner says "good night".

**What happens.** No word of "good night" matches a tool, so the first eight by tier and name are listed: clock_now, calendar_find, calendar_add, calendar_delete, contacts_find, alarm_set, alarms_list, alarm_cancel. music_play, reminders_add and shortcut_run:Lights off are missing in every step. The model has to tap through Music and Reminders, and it cannot run the Shortcut at all.

**What should happen.** The tools the skill's instructions speak of are listed.

**Proposed fix.** session.rs 3236-3243: rank by `task.text` plus the instructions of `config.skill`. They are the owner's words as well and already part of the prompt as his guidance.

**Test.** jarvis-agent: all native tools and one Shortcut, a skill with the instructions above, the task "good night": the first prompt lists music_play, reminders_add and "shortcut_run:Lights off".

**Trace.** offered_tools passes only `&self.task.text` (session.rs 3236-3243); relevant() takes its words from it (tools.rs 71) and cuts at 8 (94). For a skill the text is the trigger phrase or the skill's name (jarvis-skills/src/skill.rs 453-467); the instructions only go into the guidance block (session.rs 3269). ARCHITECTURE 818 names the limit for requests in another language only. Run (review_tools_offer.rs): "not offered: ["music_play", "reminders_add", "shortcut_run:Lights off"]".

**Second reader: confirmed, medium.** Ran with all groups on, the Shortcut 'Lights off' listed, the instructions of the scenario and the request 'good night'. Listed are clock_now, calendar_find, calendar_add, calendar_delete, contacts_find, alarm_set, alarms_list and alarm_cancel. music_play, reminders_add and shortcut_run:Lights off are missing.

It stays so in every step, because offered_tools passes only task.text (session.rs 3236-3243), which for a skill is its trigger or name (skill.rs 453-467). ARCHITECTURE 818 names only requests in another language as a limit. Unchanged in the newest state.

**Second reader on the fix.** As proposed: rank by the request plus config.skill's instructions. Two refinements: matches with the request count before matches with the instructions, so that long instructions do not push out what the owner just said; and a Shortcut whose whole name stands in the instructions is always listed.

## TOOL-12. "Put milk on my shopping list" is not offered the tool that adds a reminder

`Shell/Sources/JarvisKit/Tools/Native/NativeToolSpecs.swift:115`, medium

**Scenario.** 1. The groups Calendar, Reminders, Contacts, Alarms and Music are on. 2. The owner says "Put milk on my shopping list", "Write milk on my shopping list" or "Note down that I have to call the bank".

**What happens.** The prompt lists clock_now, calendar_add, reminders_find, reminders_done, alarm_set, alarms_list, alarm_cancel and music_play, but not reminders_add. The nearest listed tools are the wrong ones (calendar_add matches "put"), or the model taps through Reminders. "Add eggs to the shopping list" works.

**What should happen.** The most ordinary request for a list brings the tool that does it.

**Proposed fix.** NativeToolSpecs.swift 115: add "list", "shopping", "put", "add", "write" and "note" to the keywords of reminders_add, and the same in core/jarvis-sim/tools/native.json (a test compares the two). Sturdier: when one tool of an app is listed, list the others of that app before tools that match nothing (tools.rs 94).

**Test.** jarvis-agent with native.json and all groups: for the three requests above the first prompt lists reminders_add.

**Trace.** tools.rs 71-94 count the common words of the request with name, description and keywords and take 8. reminders_add has none of put, milk, shopping, list (NativeToolSpecs.swift 103-116), while calendar_add and music_play have "put", and reminders_find, reminders_done and alarms_list have "list". Run (review_tools_offer.rs): the list above for "Put milk on my shopping list"; the same gap for the other two requests.

**Second reader: confirmed, medium.** Ran with native.json and all groups. reminders_add is missing for 'Put milk on my shopping list', 'Write milk on my shopping list', 'Note down that I have to call the bank' and 'Milk on the shopping list'. In each case calendar_add and reminders_done are listed instead.

Its relatives: 'What do I have to do today?', 'What do I still have to do?' and 'Read me my to-dos' are not offered reminders_find.

I rate it medium, not low. These are the most ordinary requests for a list, and without the tool the model has to tap through Reminders or puts the milk into the calendar.

**Second reader on the fix.** Do both proposals, because the second alone does not cure the example. For 'Put milk on my shopping list' five tools match one word each, and the free places go to clock_now, alarm_cancel and alarm_set by name.
(a) The keywords for reminders_add as proposed, and 'have' and 'today' for reminders_find, in NativeToolSpecs.swift and native.json.
(b) In relevant() (tools.rs 86-94) put the other tools of an app of which one matched before tools that match nothing, the apps ordered by the sum of their matches.
Test: all requests above.

## TOOL-13. Ticking off a repeating reminder a second time also ticks off tomorrow's, so it does not remind then

`Shell/Sources/JarvisKit/Tools/Native/ReminderTools.swift:76`, low

**Scenario.** 1. "Take pills" repeats every day at 20:00. 2. The owner says "Mark take pills as done"; the tool completes today's. 3. The answer is lost at the time limit and the model calls again; or the owner had already ticked today's himself in Reminders.

**What happens.** Reminders has moved the reminder to its next day. The second call finds the same title and completes that one: "Marked as done: “Take pills”, due Fri 2026-12-25T20:00". No question is asked, and tomorrow nothing reminds him of the pills.

**What should happen.** A repeating reminder that is not yet due is not completed without its day being named.

**Proposed fix.** ReminderTools.swift 76: if `reminder.repeats` and it is due on a later day than today, refuse with "it is next due on Fri 2026-12-25; give day to complete that one already", and add an optional `day` argument. The rent example (NativeToolTests 336) then passes with `day`.

**Test.** NativeToolTests with a port that moves the due day on completion as Reminders does: reminders_done "Take pills" twice; the second call changes nothing and says when it is next due.

**Trace.** done() takes the first match whatever its due day (ReminderTools.swift 63-76) and itself says "It repeats, so Reminders sets the next one" (79). Run (ReviewToolsMore.swift): "Marked as done: “Take pills”, due Thu 2026-12-24T20:00, list Home. It repeats, so Reminders sets the next one.", then "Marked as done: “Take pills”, due Fri 2026-12-25T20:00...". review_tools_questions.rs: "pills twice: 0 questions []; 2 calls reached the phone".

**Second reader: confirmed, low.** Traced by reading; the first reader's run fits. done() (ReminderTools.swift 63-80) takes the first open reminder of that title and never looks at its due day, and nothing asks when the title is the owner's words.

The iOS side is documented. Apple, 'Creating a recurring event': only the first incomplete reminder of a recurring set can be obtained, and 'When the reminder is completed, the next reminder in the recurrence set becomes available.' So the second call meets tomorrow's reminder under the same title.

**Second reader on the fix.** As proposed: a reminder that repeats and is due on a later day than today is refused without `day`, naming its next due day. Overdue ones and today's are completed as now. It is the same optional `day` argument as in the finding about long titles; the rent test (NativeToolTests 336) then passes `day`.

## TOOL-14. A repeating alarm asked for on a day outside its days does not ring on that day, and the reason given is false

`Shell/Sources/JarvisKit/Tools/Native/AlarmTools.swift:84`, low

**Scenario.** Friday 2026-12-25, 20:00. The owner says "Wake me tomorrow at 8, and then every weekday". The model calls alarm_set {"time":"2026-12-26T08:00","repeats":"weekdays"}; 26 December is a Saturday.

**What happens.** "Alarm set: Mon 2026-12-28T08:00 “Alarm”, Monday to Friday at 08:00. It rings from Mon 2026-12-28T08:00 on, earlier than the time given: iOS cannot start a repeating alarm later." Monday is later than Saturday. Nothing rings on Saturday, and the sentence reads as if the alarm came too early.

**What should happen.** The call is refused, or the result says plainly that it does not ring on Sat 2026-12-26 and that this day needs an alarm of its own.

**Proposed fix.** AlarmTools.swift 75-86: if the days of `repeats` do not contain the weekday of `time`, throw invalidArguments: "Sat 2026-12-26 is not one of Monday to Friday: set that day as an alarm of its own, or give a first day that is".

**Test.** NativeToolTests with the clock at 2026-12-25T20:00: alarm_set {time 2026-12-26T08:00, repeats weekdays} is refused, or its result does not contain "earlier" and names Saturday.

**Trace.** weekdays(.weekdays) is always 1...5 (AlarmTools.swift 158-165); line 84 only compares that the first ring differs from the given time, and 85 always writes "earlier". The test at NativeToolTests 465 covers only a first ring that really is earlier. Run (ReviewToolsTests.outsideItsDays): the text quoted above.

**Second reader: confirmed, low.** Ran with the clock at Friday 2026-12-25T20:00: alarm_set {2026-12-26T08:00, weekdays} gives 'Alarm set: Mon 2026-12-28T08:00 ... It rings from Mon 2026-12-28T08:00 on, earlier than the time given: iOS cannot start a repeating alarm later.' Nothing rings on Saturday.

The mirror case is false in the same way: a Friday with 'weekends' answers Saturday, 'earlier than the time given'. AlarmTools.swift 84 only compares that the first ring differs, and 85 always writes 'earlier'. The sentence is right only for a first day further ahead, which is the one tested case (NativeToolTests 465).

**Second reader on the fix.** As proposed: after computing the days (AlarmTools.swift 75-79), refuse when the weekday of `time` is not among them, for weekdays and for weekends: 'Sat 2026-12-26 is not one of Monday to Friday: set that day as an alarm of its own, or give a first day that is'. The remark at 84-86 is then always true.

## TOOL-15. contacts_find for "Sam" keeps quiet about Sam Rivera and Sam Lee when one card is named just "Sam"

`Shell/Sources/JarvisKit/Tools/Native/ContactTools.swift:21`, low

**Scenario.** The contacts have "Sam" (an old card), "Sam Rivera" and "Sam Lee". The owner says "Text Sam that I'm late". The model calls contacts_find {"name":"Sam"}.

**What happens.** "Sam: mobile 111." The model takes it for the only one and does not ask, so the message goes to the old card.

**What should happen.** The exact one may come first, but the result says that more people have this name, so that the model can ask which one is meant.

**Proposed fix.** ContactTools.swift 21-30: when `same` is used and `found` has more people whose name has the word, add "; 2 more have “Sam” in their name: Sam Lee, Sam Rivera".

**Test.** NativeToolTests with these three cards: the result for "Sam" names or counts the other two.

**Trace.** Line 21: `same.isEmpty ? word + ... : same` drops all others, and the number of people is counted from what is left (28-30). The comment at 16 states that a whole name wins; that others are not even mentioned is not stated. Run (ReviewToolsTests.onlyTheFirstName): "Sam: mobile 111."

**Second reader: confirmed, low.** Ran with the three cards: the result is 'Sam: mobile 111.' ContactTools.swift 21 replaces the whole list by `same` as soon as one card is named exactly so, and 28-30 count only what is left. The comment at 16-17 explains why the exact name comes first, not why the others are hidden. No test covers it.

**Second reader on the fix.** As proposed: keep the exact one first and add '; 2 more have "Sam" in their name: Sam Lee, Sam Rivera' (at most a few names, without their numbers).

## TOOL-16. A one-time alarm for 7 in the morning rings at 9 after a flight, while a daily one still rings at 7

`Shell/Sources/JarvisKit/Tools/Native/AlarmTools.swift:74`, low

**Scenario.** On the evening of 2026-12-24 in Berlin the owner says "Wake me at 7 tomorrow" and flies to Istanbul that night (two hours ahead).

**What happens.** The alarm is saved as a fixed moment (06:00 UTC) and rings at 09:00 on the clock he now lives by. The repeating alarm set with the same words rings at 07:00.

**What should happen.** "At 7" means 7 on the phone's clock, as in the Clock app and as for Jarvis's own repeating alarms.

**Proposed fix.** NativePorts.swift 173-177: a third case `AlarmWhen.next(hour:minute:)` for a time within the next 24 hours, which the adapter passes to iOS as a relative time that never repeats; AlarmTools.swift 74 uses it and keeps hour and minute in the record, so that the list shows the time it really rings.

**Test.** NativeToolTests with a clock whose time zone can change: a one-time and a daily alarm set for 07:00 in Berlin; after the change to Europe/Istanbul both are listed at 07:00.

**Trace.** AlarmTools.swift 74 `.once(moment.date)`, NativePorts.swift 174 `once(Date)`. Apple on Alarm.Schedule.fixed: "a one-shot alarm that fires at a specific time, not a time relative to the current time zone"; Schedule.Relative follows the phone and can be without recurrence. Run (ReviewToolsMore.swift): set in Berlin, zone changed to Europe/Istanbul: "Fri 2026-12-25T07:00 “Every day”, every day at 07:00; Fri 2026-12-25T09:00 “Meeting”".

**Second reader: confirmed, low.** Traced by reading, and checked the iOS part in Apple's documentation. Alarm.Schedule.fixed is 'A one-shot alarm that fires at a specific time, not a time relative to the current time zone' (Apple's example: a sports game). relative follows the device's current time zone, 'For example, a wake up alarm.'

AlarmTools.swift 74 hands over a Date, and the port has no other form for a single ring (NativePorts.swift 173-177). The adapter in the newest state maps it to .fixed. The first reader's run shows 09:00 against 07:00 after a change to Istanbul.

**Second reader on the fix.** As proposed: a case AlarmWhen.next(hour:minute:) for a time within the next 24 hours, mapped to a relative schedule that does not repeat, with hour and minute kept in the record so the list shows the time it really rings. For a time further ahead only .fixed is possible; the result should then say that it is tied to the time zone it was set in.

## TOOL-17. "Pause the music" is answered with "Paused" while another app goes on playing

`Shell/Sources/JarvisKit/Tools/Native/MusicTools.swift:37`, low

**Scenario.** The Music app still has an old song in its queue, not playing. Spotify is playing. The owner says "Pause the music". The model calls music_control {"action":"pause"}.

**What happens.** "Paused: “So What” by Miles Davis." Nothing was paused, Spotify goes on, and the task ends as a success.

**What should happen.** The tool says that Music was not playing and that it cannot reach other apps, so the model pauses in the app that plays.

**Proposed fix.** MusicTools.swift 30-33: for .pause with `before.playing == false`, throw ToolError.failed("Nothing was paused: the Music app is not playing. If another app plays, pause it there.").

**Test.** NativeToolTests with nowPlaying {title "So What", playing false}: music_control pause is refused. The test at 409 covers only a song that is playing.

**Trace.** control() reads `before` only to see that something is queued (30-32), sends the command (33) and writes "Paused" from the action asked for (37); `playing` is looked at only for skipping (39). Run (ReviewToolsThird.swift): before {playing: false}, result "Paused: “So What” by Miles Davis."

**Second reader: confirmed, low.** Ran with nowPlaying {title "So What", playing false}: pause answers 'Paused: "So What" by Miles Davis.' MusicTools.swift 28-41 uses `before` only to see that something is queued and never reads before.playing. 'next' answers 'Skipped to the next one: ...' in the same state, while the other app's song goes on. The only test (NativeToolTests 409) has a song that is playing.

**Second reader on the fix.** As proposed for .pause, and the same refusal for .next and .previous when Music is not playing: 'Nothing was changed: the Music app is not playing. If another app plays, do it there.' .play stays as it is.

## TOOL-18. After its list file is damaged Jarvis denies having an alarm that still rings every day, and cannot cancel it

`Shell/Sources/JarvisKit/Tools/Native/AlarmTools.swift:129`, low

**Scenario.** 1. Jarvis has set a daily alarm for 07:00. 2. alarms.json becomes unreadable (a write cut off, a damaged restore) and is set aside, so the list starts empty. 3. The next morning it rings, and the owner says "Cancel my alarm".

**What happens.** alarm_cancel: "Nothing was cancelled: Jarvis has set no alarms or timers. Those of the Clock app it cannot see." This is false, and it sends him to the Clock app, where the alarm is not kept. alarms_list does say "iOS has 1 more of Jarvis whose title and time are lost", but no call can cancel it.

**What should happen.** alarm_cancel says that iOS still has one alarm of Jarvis whose title and time are lost, and can cancel it when the owner wants that.

**Proposed fix.** AlarmTools.swift 123 and 128-131: use `unknown` as well. In the refusal add the sentence of line 114, and let an optional boolean `lost` cancel the ids iOS has and the list does not (`current()` then returns the ids instead of their number).

**Test.** NativeToolTests: alarm_set daily, write garbage into alarms.json, then alarm_cancel: the refusal mentions the lost alarm, and with lost=true the port has no alarm left.

**Trace.** current() returns how many iOS has that the list does not know (142-154), list() says so (114-115), cancel() throws it away (`.known` at 123) and answers with 129. Run (ReviewToolsThird.swift): alarms_list "Jarvis has set no alarms or timers. iOS has 1 more of Jarvis whose title and time are lost."; alarm_cancel "Nothing was cancelled: Jarvis has set no alarms or timers. Those of the Clock app it cannot see."

**Second reader: confirmed, low.** Ran with a damaged alarms.json. alarm_cancel: 'Nothing was cancelled: Jarvis has set no alarms or timers. Those of the Clock app it cannot see.' alarms_list at the same moment: 'iOS has 1 more of Jarvis whose title and time are lost.' iOS still has 1 alarm.

cancel() uses only `.known` (AlarmTools.swift 123) and answers at 129. In the newest state the owner can end the lost one in Connections; the tool's answer is still false.

**Second reader on the fix.** As proposed: use `unknown` in cancel(), add the sentence of line 114 to the refusal, and an optional boolean `lost` that cancels the ids the list does not know.

The same state arises in save() (100-108): it drops the record on any error of port.schedule, also when iOS has already taken the alarm (run with a port that throws afterwards). Ask port.scheduled() first and keep the record when its id is there.

# Found by the second reader

## TOOL-19. A Shortcut whose name has only short words, such as "TV on" or "Get up", is not offered when the owner asks for it by exactly that name

medium

core/jarvis-agent/src/tools.rs:31-41 (words) with 65-94 (relevant).

Cause: words() drops words under three letters and the stop words (on, get, set, make ...), so nothing is left of "TV on", "AC on", "Get up" or a name of two characters. "Goodnight" written as one word does not match "Good night" either.

Scenario: all native groups are on, and the Shortcuts "TV on" and "TV off" are listed. The owner says "TV off": it is offered. He says "TV on" or "Turn the TV on": the eight places go to clock_now, the calendar tools, contacts_find and the alarm tools. The Shortcut is missing in every step, the model cannot know that it exists, and it starts to tap. Nothing tells the owner why.

Run (17 native tools and five Shortcuts): "TV on", "Turn the TV on", "AC on", "Get up" and "Goodnight" are not offered; "TV off", "Turn the TV off" and "Good night" are. With twelve Shortcuts "Run my Shortcut TV" is missing too. ARCHITECTURE 818 names only requests in another language as a limit. relevant() is unchanged in the newest state.

Fix: in relevant(), before counting words, put a Shortcut first when its whole name, case aside, stands in the request as consecutive whole words, or when both are equal without spaces. Test: the five requests above.

## TOOL-20. Deleting a meeting that others are invited to cancels it for all of them, and neither the question nor the result says so

medium

Shell/Sources/JarvisKit/Tools/Native/CalendarTools.swift:92 and NativePorts.swift:42-56. CalendarEvent has nothing about invited people. The adapter in the newest state does not read it either and calls EKEventStore.remove.

Scenario: the owner organised "Project review" on Monday with eight people. He says "Delete the project review on Monday", meaning his own calendar. The sheet asks "Delete this event from your calendar?" with "Run calendar_delete (day: ..., title: Project review)", and he says yes.

What happens: all eight are told that the meeting is cancelled; if he is only a guest, the organiser gets a refusal. The result says only "Deleted from the calendar “Work”". Messages to other people cannot be taken back.

Sources: Apple for Exchange accounts, support.apple.com/en-us/102040 ("Calendar sends a notification to all meeting invitees that the meeting has been canceled"); RFC 6638, 3.2.1.3 (the server sends CANCEL when an organiser removes an event) and 3.2.2.4 (a guest removes it). Not checkable here: that EventKit's remove behaves like the button in Calendar.

Fix: CalendarEvent gets the number of invited people and whether the owner is the organiser (EKEvent.hasAttendees, attendees, organizer.isCurrentUser). calendar_delete refuses such an event with "8 people are invited and will be told that it is cancelled; call again with notify=true", so that this stands in the question, and the result says it too. Test: an event with invited people is not deleted without notify.

## TOOL-21. A song or album with a name longer than 60 characters cannot be chosen among several: the name the tool itself shows is answered with "Nothing in the music library is called ..."

low

Shell/Sources/JarvisKit/Tools/Native/MusicTools.swift:11-22 and 50-54, PhoneClock.swift:280-284.

Scenario: the library has two recordings of "Symphony No. 9 in D Minor, Op. 125 'Choral': IV. Finale. Presto ...". music_play "Symphony No. 9 Finale" is refused with both, each name cut at 60 characters with "…", and "Give the whole name with the artist, or kind." The model gives the name as shown, alone or with "by Berliner Philharmoniker".

What happens (run): "Nothing in the music library is called “Symphony No. 9 in D Minor, Op. 125 'Choral': IV. Finale. Pr…”. Only the owner's library can be played, not the whole Apple Music catalogue." The owner is told that he does not have a piece he has. ARCHITECTURE promises for music too that a title cut with "…" works. The search wants every word inside the name, and "pr…" is in none; isExactly does not know the cut form. The search in the newest state has the same rule.

Fix: drop a last word that ends in "…" before the search, compare with PlainText.names in isExactly, and when several full names begin alike, list enough of their ends (or the album) to tell them apart. Test: the two recordings above; the name as shown must not be answered with "Nothing ... is called".

# Found while the whole test suite ran

## TOOL-22. A Shortcut's answer that is already there when the time is up can be thrown away by the timer of the wait, and its test fails now and then on a busy computer

low

`Shell/Sources/JarvisKit/Tools/Native/ShortcutTools.swift`, `ShortcutReturns.answer(for:within:)`.

The timer is started before anybody looks whether an answer is there. When the opening has used up the whole time, `limit` is zero or less, the timer's sleep ends at once, and `finish(token, nil)` takes the entry with its early answer away before `withCheckedContinuation` looks at it. The result is "no answer, it may have run" for a Shortcut that answered.

Seen: "the time the opening takes is taken from the wait for the answer" (`ShortcutToolTests.oneLimit`, the last expectation) failed once in a run of all 1,540 tests, and not in 12 runs of its own suite.

Fix: look for the early answer before the timer is started, and let the timer leave an entry alone that has one (whoever waits finds it).

# Suspicions that turned out to be handled

- Times that do not exist or come twice on the nights the clocks change: refused, or said in the result (PhoneClock, dates.rs).
- A time zone suffix in an argument (Z, +02:00) is refused, not dropped (dates.rs 46-53).
- A phone with a Buddhist or Japanese calendar or 12-hour time: own day arithmetic, always 24-hour output.
- "Next Friday": clock_now lists the weekday and the next seven days, and every result repeats the weekday.
- A calendar search over more than a year is refused, so EventKit's four-year limit never cuts a result silently.
- Unknown, missing or wrongly typed arguments are refused on both sides, never dropped.
- calendar_delete of a series deletes one occurrence only; two events of one title are refused until start is given; calendars that cannot be changed are refused.
- The same event or reminder added a second time adds nothing and says so.
- The tool question masks each value on its own, so dates stay readable there, and a cut is stated.
- The text of a failed tool is framed as data like that of a successful one.
- Location, battery and storage count as the owner's data for the flow rule; only the clock does not.
- A successful tool call is never learned as part of a routine.
- Lock, suspension or time limit during a tool: the core tells the model that it may or may not have run.
- A forged Shortcut answer: 256-bit token, counted once and only while the run waits; another app claiming the same link scheme is a documented limit.
- A Shortcut that never answers ends after 25 s with "do not start it again".
- A Shortcut that brings Jarvis to the front: the model gets a stub and cannot act in Jarvis's own app.
- Permission taken away during a run: read again before every call, with a reason that names where to change it.
- A Shortcut's name or text cannot add parameters to the link or close the quoted name in the question.
- Shortcut names with line breaks, bidirectional marks or no-break spaces are refused when listed.
- Two tools whose names differ only in case: the exact name wins.
- Settings that cannot be read: groups are off and "ask every time" is on.
- An alarm iOS refuses is taken out of Jarvis's list again.
- The same tool call repeated: warned after 3, ended after 5 (more is RUN-15, known).
- A group switched off during a run stays usable until the run ends: stated design (NativeToolkit 90-92).
- Approvals of first use come only from a touch in the owner's own task, not from a paired device or a voice start.
- open_url refuses shortcuts: and other custom schemes, so the model cannot start an unlisted Shortcut by a link.
- Requests in another language get the first eight tools by name: stated limit (ARCHITECTURE 818).
- The longest native signature (calendar_add) and the longest Shortcut line fit into the 240 characters of a tool line uncut.
