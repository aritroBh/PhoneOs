# What is kept, masked and sent: second wave, 2026-12-24

One reviewer attacked what landed on 24 December in this area, across the borders of the single crates and screens; a second reader ran or traced every finding, tried to refute it and added what was missed. The line numbers are of the state of about 21:00 UTC. Where the second reader corrects a fix, the correction counts.

| Id | Severity | Finding | State |
|---|---|---|---|
| PRIV-1 | medium | A password or card number in a task is kept as typed in Jarvis's history, stands in Activity and under "Try one", and the owner cannot delete it | fixed in `385b341c` (`PastTasksTests`, `a_deleted_task_leaves_the_log_and_nothing_else`) |
| PRIV-2 | medium | One-time codes in the form Apple and many banks send them are not masked: the model and watching devices get them | fixed in c69913d6 (`redact_neighbours.rs`, `secrets_beside_names.rs`) |
| PRIV-3 | medium | A device that may only "Watch the screen layout" gets the words on the screen too: names, messages, amounts, and what Jarvis types | fixed in `3df63eb8`: the words come only with "See what Jarvis sees" |
| PRIV-4 | medium | Deleting a Learned skill does not make Jarvis forget it: the same words still run the old routine, without the model | fixed in e5330e5c (`skillsRoutines`, `skillStaysOnAFullDisk`) |
| PRIV-5 | low | iOS's question about the local network says it is "only for Remote control", although the text of every screen goes over it to a model server; a refusal is then explained wrongly | fixed in `13e319ef` (the same as HOUR-1) |
| PRIV-6 | medium | A password that stands in a row beside its name ("Password, hunter22") is not masked: the model and watching devices get it | fixed in c69913d6 (`redact_neighbours.rs`, `secrets_beside_names.rs`) |
| PRIV-7 | low | Switching a Learned skill off changes nothing: the same words still run its routine without the model | fixed in e5330e5c (`skillsRoutines`): what was learned for it is forgotten, and the switch says so |
| PRIV-8 | low | A model server with an http address gets the text of every screen unencrypted over the Wi-Fi, and nothing tells the owner | fixed in 36ba74f6 (`ModelServerTextTests`, `ModelUITests`) |

## PRIV-1. A password or card number in a task is kept as typed in Jarvis's history, stands in Activity and under "Try one", and the owner cannot delete it

`Shell/Sources/JarvisKit/App/TaskHistory.swift:98`, medium

**Scenario.** 1. On Ask the owner types "Connect to CafeNet, the password is hunter22" (or "Add the card 4111 1111 1111 1111 to the shop") and starts it. 2. Before the first action the run is written to running/<id>.json with exactly these words; the file stays until the run ends. 3. The task ends in any way: done, failed, stopped, or refused by the gate. If Jarvis is killed, the next launch turns the run's file into a history entry. 4. Whoever holds the unlocked phone opens Jarvis: Ask offers the sentence as a row under "Try one" (the last 3 different tasks), and Activity shows it as the entry's title. 5. The owner looks for a way to remove it. There is none.

**What happens.** history.json holds the words as typed, for up to 200 tasks, while the core's own log of the same run says "[redacted secret]" and "[redacted card]". TaskHistoryStore can only read, load and append, and no screen offers a delete, so the entry goes only when 200 newer tasks push it out. The files are readable from the first unlock after a restart on, and they are part of the iCloud and Finder backup (only model files are excluded from it).

**What should happen.** README.md:5 and CONTRIBUTING.md:70: Jarvis never stores a password, passcode or payment detail; docs/QA.md:112 (L4) names the history. What the core masks in its own log must not stand in the shell's history either, and the owner can delete an entry.

**Proposed fix.** In TaskRecord.init(task:result:...) (TaskHistory.swift:98) and in TaskRecord.unfinished(_:skill:origin:at:) (TaskLedger.swift:190) store redactScreenText(text: task.text) instead of task.text. The function is already exported (core/jarvis-ffi/src/api.rs:69); if it throws, store a fixed text. Mask entries read from an older file once in the same way. "Run again", "Try one" and promotableFlows[record.task] use the text as task or key, so offer them only where masking changed nothing. Add remove(id:) to TaskHistoryStore and a Delete on Activity's row.

**Test.** (scratch copy), test "the history does not keep a password or a card number the core masks in its own log": both tasks run through JarvisCoordinator with a scripted model; neither running/*.json nor history.json nor ledger.records() may hold the secret. It fails today with 6 issues.

**Trace.** Paths are relative to . JarvisCoordinator.swift:487-488 (TaskRecord.unfinished, ledger.open) -> TaskLedger.swift:190 (task: task.text) -> running/ (JarvisCoordinator.swift:31), rewritten at every step (:501); at the end :520 ledger.close(TaskRecord(task:result:...)) -> TaskHistory.swift:98 (task: task.text) -> history.json (JarvisCoordinator.swift:17). Shown at ActivityView.swift:196 and AskView.swift:14-22, 97, 144. The core does mask: core/jarvis-agent/src/session.rs:5412-5413 log_text, used at :5482 and :5485. Protection class: Store/FileLayer.swift:48 (until first unlock). Backup exclusion exists only in Model/OnDevice/ModelFile.swift:121. No delete: a search for swipeActions, onDelete, history remove/clear finds only Playground fixtures. Output of the run (kept2.log): "the core's own log says: Connect to CafeNet, the password is [redacted secret]"; "while it runs, in: running/FAA78CB3-....json"; "afterwards, in: demo-memory.json, history.json"; "Activity shows: Connect to CafeNet, the password is hunter22"; the same for the card number. (demo-memory.json is the learned routine, which is the known FLOW-8, rated high. This is a different file with its own writer, and the fix of FLOW-8 leaves it as it is.) What the screens show was read in the SwiftUI code, not run.

**Second reader: confirmed, medium.** True, but by now a duplicate. The main repository has had it since 22:41 UTC today as FLOW-27 (medium), and the missing delete as GAP-12 (medium), in docs/reviews/2026-12-24/memory-replay-second-reader.md and product-gaps.md. The frozen copy does not have these files yet. Merge it with them.

Traced in Shell/Sources/JarvisKit/App/:
- TaskCenter.start only trims the words.
- JarvisCoordinator.swift:487-488 -> TaskLedger.swift:189-194 (task: task.text) -> running/<id>.json, rewritten at every step (:495-502).
- At the end, :520 -> TaskHistory.swift:98 -> history.json.
- A run that was cut off comes in through TaskLedger.recover() (:110-142), also with the raw words.

There is no guard on the way. The other places that keep these words mask them: the core's log (session.rs:5411-5414, 5481), the summary, and the remote audit (hub.rs:2325). TaskHistoryStore has only read, load and append, and no screen deletes. The first reviewer's log (kept2.log) shows the words in running/ and in history.json. Unchanged in the newest commit (b5ac404).

Medium, not high: the text stays on the phone, in the owner's own app, where he typed it himself. Reading it takes the unlocked phone or a backup. FLOW-8 is worse, because a stored code is also typed again by the routine.

**Second reader on the fix.** As proposed (mask in both TaskRecord initialisers, mask older entries once, add a delete), with four corrections.

(1) Masking alone is not enough, because the core's rule misses ordinary forms. Run: "Connect to CafeNet with the password hunter", "pw hunter22", "with the key hunter22", "Wi-Fi passphrase: hunter22" and "Log in as anna / hunter22" come back unchanged. So the delete is what gives the owner a way out: one entry, and "Delete all", both inside StoredFile.exclusively. "Delete all" also removes history.json.corrupt-* and leftovers in running/.

(2) Mask in TaskLedger.recover() too, for a running file left by an older build.

(3) "Try one" and "Save as skill" must leave out entries whose words were masked. Otherwise the mask itself is run as the password, or becomes a skill's name. This also closes this way into FLOW-28, and the way to paired devices: they get skill names without redaction (hub.rs:3007-3018 uses clean_text, not redact_text).

(4) "Run again" needs no change: it takes the words from the run in memory (RunView.swift:120-127), not from the history.

## PRIV-2. One-time codes in the form Apple and many banks send them are not masked: the model and watching devices get them

`core/jarvis-safety/src/redact.rs:680`, medium

**Scenario.** A. During any task the text message "Your Apple Account code is: 482913. Don't share it with anyone.\n@apple.com #482913 %apple.com" (the standard form of codes that iOS fills in by itself) is on the screen in Messages. B. A web page or an app shows "Your verification code" and, as a second text below it, "482913". C. A label reads "Your verification code is:\n482913" while a paired device watches the Live view.

**What happens.** A: the first copy is masked, the second copy "#482913" stays, because a number after "#" never counts as a code. B: nothing is masked, because every element is looked at alone. C: the label in the Live view holds the code, because a new line ends the sentence and the lines are joined only after masking. So the code stands in the request to the model (also when the model is a server), and goes to devices with "See what Jarvis sees"; the Live view label also reaches devices that may only watch the layout.

**What should happen.** docs/ARCHITECTURE.md:290: codes next to "code" are never placed in prompts or logs; docs/QA.md:112 (L4): no code in a prompt or on a paired device. "Order #12345 has shipped" must stay readable (existing test, core/jarvis-safety/tests/redact.rs:109).

**Proposed fix.** Three small changes. (1) redact.rs: a number after "#" is a code when the same digits were already found to be a code in this text, or when it follows "@<domain> ". (2) Join the lines before masking in core/jarvis-viewer/src/privacy.rs:93 (mask one_line(text) instead of one_line(&redacted(text))) and in core/jarvis-agent/src/history.rs:55-56 (clean), as jarvis-observe's compaction already does. (3) redact_screen: mask a text that consists only of 4 to 8 digits when the element right before it holds a code keyword.

**Test.** (scratch copy) (crate jarvis-agent: a_bound_code_in_a_text_message_does_not_reach_the_model, a_code_with_its_own_line_does_not_reach_the_model) and (scratch copy) (crate jarvis-remote: a_bound_one_time_code_is_masked, a_one_time_code_on_the_next_line_is_masked_in_the_live_view_too). All four fail today.

**Trace.** Paths are relative to core/. jarvis-safety/src/redact.rs:647-662 (a newline or ". " ends a sentence), :666-688 standalone_number ("#" in the list at :680 makes the number no candidate), :697 code_spans (the keyword must stand in the same sentence), :98-141 redact_element (element by element). Prompt: jarvis-agent/src/session.rs:772 redact_screen. Text for devices: jarvis-ffi/src/convert.rs:2886-2903 and jarvis-remote/src/text.rs:132-134. Live view: jarvis-viewer/src/privacy.rs:88-101. Output of the runs: codes.log: `[1] Cell "Your Apple Account code is: (redacted number). Don't share it with anyone. @apple.com #482913 %apple.com"` and `[2] StaticText "482913"` in the request to the model; layout2.log: `redact: "Your Apple Account code is: [redacted number]. Don't share it with anyone.\n@apple.com #482913 %apple.com"` and, on the watching device, `"label":"Your verification code is: 482913"`.

**Second reader: confirmed, medium.** The first reviewer's logs (codes.log, layout2.log) hold, and my own runs agree. They are forms.log and rows.log in (scratch copy)
- "#482913" stays in the Apple form, on one line and on two.
- A code in a text of its own is not masked.
- "Your verification code is:\n482913" is not masked before its lines are joined.

Two limits:
- Compaction joins lines before masking (compact.rs:128), so case C concerns the Live view and history.rs, not the prompt.
- The claim about devices is too wide for case B. For devices with "See what Jarvis sees" the hub masks the joined text once more (text.rs:132). B is masked there ("Your verification code · [redacted number] · Copy"), unless the first text ends with a full stop ("Enter the code we sent you."). Layout-only devices get both B and C.

The promise is ARCHITECTURE.md:290. The lines are unchanged in the newest commit (b5ac404). Medium: a code lives only minutes, but it opens an account, and it reaches a model server and devices that were not allowed to see texts.

**Second reader on the fix.** The proposal needs corrections. The code lines are in core/jarvis-safety/src/redact.rs.

(1) Take '#' out of the list at :680. "Order #12345" should stay readable without it, because an identifier word right before the number already excludes it (:748). "Your code is #482913" is then masked too (today it is not, run; the proposal would leave it). Also add the proposed rules for "@<domain> #<code>" and for digits already found to be a code in the same text.

(2) Do not swap "mask, then join" for "join, then mask": that loses codes that are masked today. Run: "Your code is 482913\n10:24" and "Your code is 482913\n120 seconds left" are masked as two lines and stay readable as one. Do both: redacted(&one_line(&redacted(text))) in privacy.rs:93, and the same in history.rs:55. The prompt already has this hole, since compaction joins first (run: StaticText "Your code is 482913 10:24"). So code_spans (:731-742) must not join a time or date to the code. When the total is over 8 digits, it must judge the first group alone if that group follows "code is" or "code:".

(3) Neighbour rule: give the same detector "<neighbour's words without closing punctuation>: <digits>", for the text before and the text after. ZIP codes and order numbers then stay exempt. The Live view needs it as well: reducer.rs:938-967 labels every text on its own and never calls redact_screen. Run: in a row "Verification code, 482913" the row's label is masked, but the text inside it goes out as "482913". Leave out the texts inside a row whose own label was masked.

(4) words() (:616) reads "SMS-code" as one word, so "Your SMS-code is 482913" stays readable (run). Test the parts around the dash.

The word table is mostly English: "Ihre TAN lautet 482913" and "Passwort: geheim123" pass (run). That belongs to the work on other languages.

## PRIV-3. A device that may only "Watch the screen layout" gets the words on the screen too: names, messages, amounts, and what Jarvis types

`core/jarvis-remote/src/hub.rs:2714`, medium

**Scenario.** 1. The owner pairs a device, leaves "See what Jarvis sees" off and switches "Watch the screen layout" on. The note under that switch says: "outlines of the screen, where it taps, and step captions. Never pictures of the screen, passwords or the lock screen." 2. The device presses Watch. 3. Any task passes a chat with Dr. Meyer in Messages.

**What happens.** The device receives the text of every element on the screen: up to 400 labels of up to 40 characters per screen, so messages, names and amounts are readable. The captions also name the field and the words Jarvis typed.

**What should happen.** Without "See what Jarvis sees" no words from the screen reach the device. That is how the hub treats its progress messages (hub.rs:1318-1331 sends such a device only "it is running"), and CONTRIBUTING.md says that nothing about a task's content appears on a paired device without its permission. At the least, the switch must say it.

**Proposed fix.** When a watching device lacks see_screen_text, send it the elements without the labels of texts, cells and fields, and captions without quoted words (in pump and snapshot of hub.rs, per connection). If the words are wanted, change the note instead: Shell/App/Jarvis/Views/RemoteControlView.swift:340 and Shell/App/Jarvis/Views/ControllerView.swift:378, for example "outlines of the screen and the words on it, shortened".

**Test.** (scratch copy) (crate jarvis-remote), a_device_that_may_only_watch_the_layout_does_not_get_the_messages_on_the_screen: a paired device with watch_screen on and see_screen_text off; after one look at Messages its copy may not hold the message texts. Fails today.

**Trace.** Paths are relative to . core/jarvis-viewer/src/reducer.rs:519 ingest_tree -> :938 wireframe -> :909 make_element (label, else placeholder; at most 400 elements); captions :844 -> :1183 type_caption; core/jarvis-viewer/src/privacy.rs:19 and :88-101 only mask secrets and cut at 40 characters -> core/jarvis-ffi/src/live_remote.rs:100 feed_and_stream -> hub.rs:926 viewer_update. Permission checks on this way: hub.rs:2618 watcher_ids, pump, and :2714 handle_viewer look only at watch_allowed, never at see_screen_text. Output of the run (layout2.log): the device holds "app_name":"Messages" and the labels "Dr. Meyer", "The biopsy result is here, call me", "Rent for December: 1,250 EUR is overdue", "Anna: I am leaving him on Friday"; panic: `a device without "See what Jarvis sees" got ["Dr. Meyer", "biopsy", "1,250 EUR", "leaving him"]`. For balance: docs/ARCHITECTURE.md:566 tells developers that the device sees the Run screen's wireframes and captions, so the sending is intended; what the owner is told is something else. Not the same as VIEW-2 (Home Screen widgets), VIEW-3 (Jarvis's own screen) and VIEW-8 (denied apps): this is every ordinary app's screen, and it stays after those three are fixed.

**Second reader: confirmed, medium.** Read through, and it matches the first reviewer's corrected run (layout2.log). Their earlier run had passed only because nothing was delivered.

In core/jarvis-remote/src/hub.rs, viewer_update (:926), watcher_ids (:2618), pump (:2640) and handle_viewer (:2705) ask only watch_allowed, never see_screen_text. make_element (reducer.rs:909-927) sends the label or placeholder of up to 400 elements, and captions quote typed text (:836-847, :1183).

The sending itself is intended: ARCHITECTURE.md:164 and :566 say so, and viewer_stream.rs expects labels on a device without see_screen_text. The defect is what the owner is told: "outlines of the screen, where it taps, and step captions. Never pictures of the screen, passwords or the lock screen" (RemoteControlView.swift, watchScreenRow). That stands beside a separate switch, "See what Jarvis sees", which is off. Everywhere else the hub keeps the words from such a device: progress (:1308-1331), finish (:1442-1454), questions (:2898-2912).

Medium: whole messages reach a device although the owner was told "outlines". Unchanged in the newest commit (b5ac404).

**Second reader on the fix.** Smallest fix: change both notes (RemoteControlView.swift:340 and ControllerView.swift:378). For example: "Shows this device the screen as outlines with the words on it (shortened), where Jarvis taps and what it types. Never pictures or the lock screen." Leave out "passwords" until the masking keeps that promise (see the first entry under missed).

If the words should need "See what Jarvis sees", the proposal "in pump and snapshot, per connection" does not work. The hub has one DeltaEncoder and encodes each delta once for all watchers (:926-964). It needs a second encoder, fed with a copy of the timeline without element labels, typed text and quoted caption words. Each connection takes the stream its permission allows, and gets a new snapshot when that permission changes. The test in viewer_stream.rs and ARCHITECTURE.md:164 and :566 change with it.

## PRIV-4. Deleting a Learned skill does not make Jarvis forget it: the same words still run the old routine, without the model

`Shell/App/Jarvis/AppModel.swift:853`, medium

**Scenario.** 1. "Turn off Wi-Fi" succeeds; in Activity the owner taps "Save as skill". 2. The skill does the wrong thing or is no longer wanted. The owner opens it and taps Delete; the dialog says: "Jarvis forgets its phrases and how to do it. Tasks you ran with it stay in Activity." 3. The owner confirms. 4. Later he says or types "Turn off Wi-Fi" again.

**What happens.** Only the skill's entry is gone. The routine it was made from is still in the memory file, Activity offers it again as "Save as skill", and the same words replay it with 0 calls to the model.

**What should happen.** What the dialog says (SkillsView.swift:386): Jarvis has forgotten how to do it, so the next run finds the way anew.

**Proposed fix.** In deleteSkill (AppModel.swift:850-858) also remove the routines named by the skill's flowKeys from the memory. That needs a remove in FlowStore and its export (jarvis-memory has none today; FLOW-15 proposes the same function). Until then the dialog must say that the learned way stays.

**Test.** (scratch copy), test "a deleted Learned skill is forgotten, as the dialog says": run, save as skill, delete it; the memory may hold no routine, and the same words must call the model again. Fails today with 2 issues.

**Trace.** Paths are relative to . SkillsView.swift:377 -> AppModel.swift:850-858 (only skills.remove(id:)) -> SkillLibrary.swift:331 -> core/jarvis-skills/src/store.rs:177 (the skill store only). The routine stays because promote_flow (store.rs:280-351) only notes its key in flow_keys. At the next task core/jarvis-agent/src/session.rs:1154 finds it with memory.flows.find(&self.task.text). AppModel.swift:882-888 (refreshPromotable) offers it again, because no skill names its key any more. There is no remove in core/jarvis-memory/src for routines (only profile.rs:187 for profile fields). Output of the run (kept2.log): "routines after the delete: disable wifi (2 steps, dev.jarvis.demo.settings)"; "offered again as a skill: Turn off Wi-Fi"; "the same words again: success, model calls 0". It shares its cause with FLOW-15 and RUN-20 (nothing can remove a routine), but breaks an explicit promise on a screen that neither of them names; RUN-17 is about edited skills.

**Second reader: confirmed, medium.** Traced: SkillsView.swift:375-387 -> Shell/App/Jarvis/AppModel.swift:850-858 -> SkillLibrary.swift:331, which changes only the skill store.

No guard:
- The next task finds the routine by its words alone (session.rs:1154, FlowStore.find).
- flow_keys is read only to decide what may be saved as a skill (AppModel.swift:883).
- FlowStore has no remove (jarvis-memory store.rs:77-241).

The first reviewer's log (kept2.log) shows it: after the delete the routine is still there, is offered again, and the same words succeed with 0 model calls. The cause is known (FLOW-15, RUN-20). New is the broken promise in this dialog: "Jarvis forgets its phrases and how to do it." The newest commit (b5ac404) still has the same code and text.

Medium: the owner deletes a skill because it does the wrong thing, reads that it is forgotten, and the same wrong steps run next time.

**Second reader on the fix.** Remove the routines as proposed, with three corrections.

(1) Remove every routine with the skill's key, in all apps, not a single id. When the same words were learned in two apps, find() returns nothing today (FLOW-29). Deleting only one would bring the other to life.

(2) A run saves, at its end, the memory it was given at its start (SessionDriver.swift, persistMemory). A removal during a run is therefore undone. Do it through the coordinator after the run, or refuse while one runs.

(3) Written skills show the same dialog, but their flow_keys are empty. Routines learned under them (RUN-17) stay too, and would then replay without the skill's instructions and app limits. Once RUN-17's fix stores the skill's id with the routine, delete by that id.

Until then the dialog should say: "Jarvis forgets its phrases. What it learned for these words stays, and the same words can still repeat it."

## PRIV-5. iOS's question about the local network says it is "only for Remote control", although the text of every screen goes over it to a model server; a refusal is then explained wrongly

`Shell/project.yml:92`, low

**Scenario.** 1. Control, model, "a server on your network": the owner enters http://192.168.1.20:8080 and taps "Use this server". 2. At the first request iOS asks for the local network and shows Jarvis's text: "Jarvis uses your local network only for Remote control: ...". 3. An owner who does not use Remote control taps Don't Allow.

**What happens.** The text on the permission question is untrue: the prompts with the screens' text go over the local network too. After the refusal every request fails, and Jarvis says "this phone has no network" while the Wi-Fi works, so nothing points the owner to the permission he has to change.

**What should happen.** The question names the model server as well (CONTRIBUTING.md:67: the network use the owner switched on is listed), and the error names the permission.

**Proposed fix.** Add to NSLocalNetworkUsageDescription (project.yml:92): ", and to reach the model server on your network if you use one". In Shell/Sources/JarvisKit/Support/HTTPTransport.swift:212, for a private or .local address, add to the text: "or iOS does not let Jarvis use the local network (Settings, Privacy & Security, Local Network)".

**Test.** A test that reads Shell/project.yml and expects the usage text to name the model server; and #expect(URLSessionTransport.words(for: URLError(.notConnectedToInternet), at: "192.168.1.20:8080").contains("Local Network")). Both would fail today.

**Trace.** Paths are relative to . project.yml:92 (the text) against ModelView.swift:265 ("With a server, the text of every screen Jarvis works on leaves this iPhone and goes there") and :275 (Use this server) -> AppModel+OnDeviceModel.swift:155 chooseModelServer -> the OpenAI-compatible provider over URLSession. HTTPTransport.swift:212 maps notConnectedToInternet to "this phone has no network". Readiness/ModelCheck.swift:24 already knows that iOS asks at the first try to reach the owner's computer. That a refused local network arrives as URLSession error -1009 with "Local network prohibited" comes from Apple's developer forum (https://developer.apple.com/forums/thread/777873) and TN3179. Read in the code only; not run on a phone.

**Second reader: confirmed, low.** The untrue text is certain. Shell/project.yml:92 says "only for Remote control", while ModelView.swift:244-285 offers "a server on your network". The comment a few lines above (:84-85) even names that server. Apple's TN3179 says an app's TCP connection to a local address, URLSession included, needs this permission.

The second half rests on a fact I could not check here: that a refused permission arrives as URLSession error -1009. Search results show two threads in Apple's forum with that error (777873 and 844785); I could not open the pages, and TN3179 does not name the code. If it holds, HTTPTransport.swift:212 says "this phone has no network", both in the connection check and at the end of the failed task.

Not in the newest review tables, and unchanged in the newest commit (b5ac404). Low: the owner chose the server himself and read that the text goes there. A refusal costs him a search for the reason.

**Second reader on the fix.** Change both texts as proposed, but drop "only": "Jarvis uses your local network for Remote control (your paired devices, another iPhone you control) and to reach a model server on your network if you set one." In HTTPTransport.swift:212 name the permission only for private and .local addresses.

Also cover what the proposal misses. TN3179 says iOS may refuse the very first connection at once, before the owner has answered the question. URLSessionTransport does not set waitsForConnectivity (:55-63), and a task sends its two retries without a pause (MODEL-15). So the first task on a new server can end with "no network" although the owner taps Allow. Make the first request when "Use this server" is tapped, with Jarvis in front, and repeat it every 2 seconds for a while before reporting an error. docs/research/iphone/live-activity-free.md:45 also asks for a real first connection in front.

# Found by the second reader

## PRIV-6. A password that stands in a row beside its name ("Password, hunter22") is not masked: the model and watching devices get it

medium

core/jarvis-safety/src/redact.rs:335-357 (label and value in one text) and :127-139 (value of its own).

Scenario: 1. The owner asks for the Wi-Fi password shown in a booking app, or for that of a saved network in Settings, where he answers Face ID himself. 2. The row shows the name on the left and the password on the right. iOS names such a row "Name, Value": the captured Settings page has Cell "Serial Number, ZJLGNW7555" (settings_about.txt:63). For a row without a label of its own, Jarvis joins the texts with ", " itself (compact.rs:327).

What happens (run, rows.log):
- The prompt holds [1] Button "Password, hunter22", [1] Cell "Wi-Fi password, hunter22", [1] Cell "Password" value="hunter22", and also Cell "Verification code" value="482913".
- The Live view, which layout-only devices get, has the labels "Password, hunter22" and "hunter22". A text "Password:\nhunter22" shows as "Password: hunter22". The switch promises "Never ... passwords".
- The joined form sent to devices with "See what Jarvis sees", "Settings · Password, hunter22 · Copy", also passes the redactor unchanged. In "Password · hunter22" it masks the dot and leaves the password.

Why: after the name the rule accepts ':', '=', "is", or a following token that is not a plain word. At a comma it looks at "," alone and gives up. The same words with a blank or a colon are masked and tested (review_fixes.rs:472, tests/redact.rs:150). I found no test with the comma.

Fix: skip ',' and '·' after the name like a blank, then apply the existing rule to the next token (letters only stays, so "Password, Change" is untouched). In redact_element, mask the value of any element whose label names a credential, not only of entry fields; leave switches and values of letters only. In the wireframe (reducer.rs:938-967), leave out the texts inside a row whose own label was masked.

Test that prints all of this: (scratch copy) (crate jarvis-viewer). What the Settings row looks like after Face ID was not checked on a phone.

## PRIV-7. Switching a Learned skill off changes nothing: the same words still run its routine without the model

low

Shell/App/Jarvis/AppModel.swift:840-848 with core/jarvis-agent/src/session.rs:1154.

Scenario: 1. "Turn off Wi-Fi" was saved as a skill and does the wrong thing. 2. The owner opens it and switches "Use this skill" off; "Run now" turns grey. 3. He says or types "Turn off Wi-Fi" again.

What happens: the matcher leaves the skill out (matcher.rs:244), so the words count as a plain task (WorkflowLibrary.swift:234-235, AskDesk.start with skill: nil). The session then finds the routine by the words alone and repeats the same steps. Nothing connects a skill's switch to its routine: flow_keys is read only in refreshPromotable and on the skill's page. By reading; the replay itself is the one shown in kept2.log after a delete.

What should happen: with the skill off, Jarvis finds the way anew.

Fix: together with the delete finding. Do not replay a routine whose key belongs to a switched-off skill (pass these keys in the session's configuration), or say on the page that the learned way stays in use.

## PRIV-8. A model server with an http address gets the text of every screen unencrypted over the Wi-Fi, and nothing tells the owner

low

Shell/App/Jarvis/Views/ModelView.swift:265, with project.yml:84-89 (plain http allowed on the local network) and JarvisCoordinator.swift:68 (http:// accepted).

Scenario: 1. In a shared flat or an office the owner enters http://192.168.1.20:8080, the form in which home model servers usually answer, and taps "Use this server". 2. He has read: "the text of every screen Jarvis works on leaves this iPhone and goes there. Use only a server that is yours." 3. Jarvis works in Messages or Mail.

What happens: every step sends the names, messages and amounts on the screen as readable text across the network. Somebody in the same network who can record its traffic reads them, although the server is the owner's own. Jarvis encrypts its own channel to paired devices, but here neither the screen nor the docs mention it. By reading.

Fix: when the address starts with http://, add one sentence to the note, for example: "This address is not encrypted: others in the same network could read along. Use https:// or a network that is only yours." https already works.

# Suspicions that turned out to be handled

- Log lines: the core prints nothing; the shell has only NSLog with fixed words in the runner.
- Crash texts: Rust panics are caught and not written to a file; the few fatalError and try! in the shell hold no private text.
- XCTest recordings and screenshots of the runner are switched off in three places; logs on the Mac are already reported (INST-1, 2, 6).
- Notifications: workflow notices hold only the workflow's name and the owner's own fixed text; Jarvis's notices and the unlock notice are fixed sentences.
- Live Activity, widgets and controls show only the state and step; an app's name only when the owner switches it on (off by default).
- Lock-screen content is dropped in three places (FFI, hub, Swift) and never reaches a device.
- Paste board, UserDefaults, Spotlight, Handoff and MetricKit hold nothing private.
- URL cache and cookies: none (ephemeral session); download servers see only the address and the file.
- Apple's built-in model and the speech recognition run on the phone only: no Private Cloud Compute, requiresOnDeviceRecognition is set.
- Voice: no audio files, the last 50 spoken lines are in memory only, nothing of it goes to a paired device.
- The model on the phone writes no prompt or cache to disk.
- Screenshots and approval pictures stay in memory, are withheld while the app is not active, are never streamed and never go to a model server.
- Port 47831: Jarvis sends nothing before the runner has proved the key, the runner answers nothing before Jarvis has, and the counters are strict, so another app on the phone gets nothing.
- Keys: Keychain, this device only, not synchronised; printed as <redacted>; removed when a device is removed or a connection forgotten.
- Keychain items may survive deleting the app, but remote control is then off and the devices are listed and can be removed.
- Secure fields never carry a value; fields named like credentials show only a mask.
- Tool errors quote parameter names, never values; the transcript describes texts by their length only.
- Without "See what Jarvis sees" progress messages and results are generic, and a question's text goes only to devices that may read or approve it.
- The Live view's "waiting for your OK" holds only the fixed title of the category.
- Outcome summaries and tool errors are masked before they go to the history and to devices; audit details are masked and cut.
- Devices that are paired but not yet confirmed learn nothing.
- The dialogs for deleting a workflow and removing a device say what really happens.
- The profile has no writer in the app, and the model server's API key is never set.
- The prefilled server address 127.0.0.1:8080 is used only after "Use this server".
- The runner falls back to the text runner only after a downgrade (tested, deliberate); an unknown model setting falls back to the phone's model.
- Files named .corrupt-* are kept by design.
- The app switcher's picture of Jarvis breaks no written promise.
- File sharing is off and no URL scheme is registered in this state; the return links of Shortcuts carry a random token, and their code says openly that another app could claim the scheme.
- "Run Jarvis workflow" may be started by Siri on the locked phone, but no task ends before the unlock, so it only says that it is still running.
- The QA code (form server, Playground, sample data) cannot be reached in the production app.
- Remark, not a finding: approved apps, web sites and tools are kept for good and no screen lists or removes them; an app can be set to Denied and a tool switched off, a site cannot. I found no text that promises more.
