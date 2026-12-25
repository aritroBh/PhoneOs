# Remote control: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| REM-1 | high | A controller paired by typed address cannot reconnect once Jarvis (or its listener) restarts on the phone: every start takes a new random port, and the stored address cannot be changed | fixed in 7ecc22f (core 6adefb1, app 20d1b5a) |
| REM-2 | medium | A question abandoned because the phone locked is never withdrawn from the devices | fixed in 7ecc22f |
| REM-3 | medium | Removing a device does not stop the task it started after remote control was switched off and on, or when the Keychain write of the removal fails | fixed in 7ecc22f (hub 6adefb1); the second reader is right that no screen of today leads there, the service itself failed the test |
| REM-4 | medium | A device whose "Start and stop tasks" is switched off during a task stays at "Task running" and cannot start tasks after it is switched on again | fixed in 7ecc22f (hub 6adefb1) |
| REM-5 | medium | A default device that connects or reconnects while the phone waits for an unlock is never told, and one told "waiting" before a drop keeps saying it after the task went on | fixed in 6adefb1 (controller 7ecc22f) |
| REM-6 | medium | The controller never notices a phone that stopped answering: it stays "Connected", a Stop has no effect and a typed task is lost | fixed in 7ecc22f (limits 6adefb1) |
| REM-7 | low | A device with "Approve for you" but not "Start and stop tasks" gets a question only if it is connected at the moment the question is asked | fixed in 6adefb1 |
| REM-8 | low | After remote control was off, a device with "See what Jarvis sees" gets the last screen of an earlier task as the current one | fixed in 7ecc22f; the second reader is right that no screen of today leads there, the service itself failed the test |
| REM-9 | low | What was shown under a permission stays on the device after the permission is switched off during a task | fixed in 6adefb1 and 7ecc22f; the second reader is right that no screen of today leads there, the service itself failed the test |
| REM-10 | low | A Keychain failure while pairing is reported as "The phone did not accept the code", and the phone keeps a device that has no key | fixed in 7ecc22f |
| REM-11 | low | "Stop watching" followed at once by "Watch" ends the new stream on the device while the phone keeps streaming to it | fixed in 6adefb1 |
| REM-12 | low | A task of more than 2,000 characters typed on the controller is lost | fixed in 7ecc22f (rule 6adefb1) |
| REM-13 | low | Confirm tapped just after a pending device ran out of time leaves its connection open and untold | fixed in 6adefb1 |
| REM-14 | low | After a rebuilt hub the running task is unknown to remote control, and a failed reload leaves the listener running with no way to switch it off | fixed in 7ecc22f |

## REM-1. A controller paired by typed address cannot reconnect once Jarvis (or its listener) restarts on the phone: every start takes a new random port, and the stored address cannot be changed

`Shell/App/Jarvis/Platform/RemoteAdapters.swift:231`, high

**Scenario.** 1. The phone's Remote control screen shows "Address 192.168.1.20 · port 51234" and says to type it on the other device (RemoteControlView 99-106). 2. The second iPhone types 192.168.1.20, 51234 and the code; the owner confirms it; it works. The controller stores the address .host("192.168.1.20", port: 51234). 3. Jarvis on the phone is relaunched (AppModel 404), or remote control is switched off and on, or the listener failed while Jarvis was suspended and is made again (scheduleRebuild, or ensureListening from AppModel 1240-1241, whose comment says an NWListener often fails while the app is suspended). 4. NWListener(using:) without a port gets another free port, for example 60412. 5. The controller dials 192.168.1.20:51234 again: up to 10 s per try, all tries of the policy, then it gives up. Reconnect dials the same dead port.

**What happens.** The controller ends at "Could not reconnect. Make sure Jarvis is open on the phone, on the same Wi-Fi, with Remote control on.", although all of that is true. No screen lets the owner change the stored address or port: the address fields and the list of found phones are shown only while not paired. The only way out is Forget, then removing the old entry on the phone, then pairing and confirming again, after every restart of the listener. The same dead end follows a new DHCP address, and a changed Bonjour name for a phone paired from the found list.

**What should happen.** A paired device reconnects after a restart of Jarvis on the phone, or its owner can type the phone's new address without pairing again (the handshake proves the phone by the device key, so a changed address costs no security).

**Proposed fix.** Two small parts. (a) RemoteAdapters.swift startListening: remember the port of the last ready listener (readyPort, persisted, for example in UserDefaults) and ask for it again with NWListener(using: parameters, on: saved ?? .any) and parameters.allowLocalEndpointReuse = true; fall back to .any when that port is taken. (b) RemoteControllerModel: a setAddress(_:) that writes record.address to the secret store and reconnects, and the existing Address/Port fields (plus the found phones) in ControllerView also while paired and disconnected.

**Test.** JarvisKit: a RemoteDialer fake that accepts only the transport's current port. Pair at port A, restart the phone's transport on port B, call setAddress(.host(ip, B)), expect phase == .connected with the same device id (today there is no such call, and reconnect() ends in .gaveUp). Mac: start, stop and start NetworkRemoteTransport; localAddresses() must show the same port both times.

**Trace.** By reading; not run on a device (docs/CHECKLIST.md 94 says the listener was not exercised between two devices). RemoteAdapters.swift 81 ("TCP on any free port"), 118-126 and 223-241 (new NWListener without a port at every start), 252-257 and 267-274 (rebuild after a failure goes through the same line), 172-178 (the port shown is the current one). RemoteControlService.swift 234-237, 269-280, 297-307 (start and ensureListening make a new transport). AppModel.swift 404, 1240-1241. Controller: RemoteControllerModel.swift 457 and 846-852 (the address is written only at pairing), 629-630 (connect always dials record.address), 742-749 (gaveUp), 442 (pair refused while paired); no other writer of the address exists (searched). RemoteControllerAdapters.swift 12, 16-19, 65-68 (10 s, then unreachable). ControllerView.swift 38-39 and 58-63 (pairing card and browser only while not paired), 208-211 (the fields), 439-456 (only Disconnect, Reconnect, Forget). No test sees it, because the in-memory dialer ignores the address (RemoteControllerPorts.swift 191-204). ARCHITECTURE.md and its Known gaps do not mention a changing port.

## REM-2. A question abandoned because the phone locked is never withdrawn from the devices

`Shell/Sources/JarvisKit/Remote/RemoteControlService.swift:810`, medium

**Scenario.** 1. An iPad has "Start and stop tasks" and "Approve for you". A task asks "Send message ..."; the iPad shows the question with Approve and Decline. 2. The phone locks while the question is open. The driver abandons it (askToConfirm returns lockDetected(.confirm), an .effectCompleted(.confirm, event: .deviceLocked)). HumanPromptBroker takes the sheet off the phone's own screen at that moment. 3. In taskEvent, `case .effectCompleted(_, .deviceLocked): lastScreen = nil` (810) matches before `case .effectCompleted(.confirm, let decision)` (821), so .confirmResolved is never enqueued. 4. The owner taps Approve on the iPad.

**What happens.** The iPad keeps the question card and says "Waiting for an answer" instead of "Waiting for the phone to be unlocked", for as long as the phone stays locked (default limit 30 minutes). A device that subscribes in that time is sent the dead question too. Approve is accepted and audited by the hub, then dropped by the service ("Ignored a stale decision"); the iPad gets no reply and logs "Approved from this device", while nothing was approved. If the screen changed over the lock (the core then drops the question and decides again), the dead card stays until the next question or the end of the task.

**What should happen.** The devices are told confirm_resolved when the phone withdraws the question, and show that the phone waits for an unlock; after the unlock the question asked again arrives under a new id.

**Proposed fix.** In taskEvent, before line 810: `case .effectCompleted(.confirm, .deviceLocked): lastScreen = nil; enqueue(.confirmResolved(approved: false))`.

**Test.** RemoteHarness with a DemoPhone that locks while a confirmation is open: expect the device to receive confirmResolved, state.question == nil and statusTitle "Waiting for the phone to be unlocked"; after the unlock a confirmPending with another request id.

**Trace.** By reading. SessionDriver.swift 376-384 (lock while the owner decides), 581-584 (.deviceLocked), 223-224 (emitted as effectCompleted(effect, event: next)); HumanPromptBroker.swift 53-56 and 94-103 (the phone's own prompt is withdrawn). RemoteControlService.swift 799-823 (case order), 623-626 (the only way to the hub's ConfirmResolved), 764-777 (stale decision: only a note on the phone). hub.rs 1375-1386, 1364, 1430 (the only places that clear or replace `pending`), 2388-2396 (Subscribe sends it to a late subscriber), 2458-2471 (the decision is accepted and audited). RemoteControllerModel.swift 305 (the question wins over the waiting state), 555-562. JarvisSettings.swift 286 (30 minutes). The existing test replacedAfterLock (RemoteControlTests.swift 431-451) only checks that a late decision does not reach the next question.

## REM-3. Removing a device does not stop the task it started after remote control was switched off and on, or when the Keychain write of the removal fails

`Shell/Sources/JarvisKit/Remote/RemoteControlService.swift:422`, medium

**Scenario.** Variant 1: 1. A paired device starts a task on the phone. 2. The owner sees something he does not want and switches Remote control off; the task goes on. 3. The device list is shown only while remote control is on, so he switches it on again to remove the device. start() loads a new hub and announces the running session with its task id; the new hub has no `requested` entry, so running.origin is None. 4. He taps Remove; the dialog says "It is disconnected at once, its key is forgotten and a task it started stops." Variant 2: remote control stays on, but the Keychain write at the removal fails: the hub's effects are [StoreChanged, Audit, Send, Close, Audit, CancelTask], and carryOut runs only `close` effects after a failed write.

**What happens.** Variant 1: the removal gives no CancelTask, and the removed device's task keeps acting on the phone. Variant 2: CancelTask is skipped and nothing asks for it again (only the write is retried); the device is no longer listed, so Remove cannot be repeated.

**What should happen.** The task the removed device started stops in both cases, as the dialog, the doc comment of revoke (419-421) and lib.rs 18-20 say.

**Proposed fix.** In revoke(deviceId:), after ownerAction, cancel in the shell, which knows the origin: if center.workflow?.origin is .remote with this deviceId, runner.cancel(); else if center.session?.origin is .remote with this deviceId, center.cancelSession(). It does not depend on the hub's memory or on the store.

**Test.** Two JarvisKit tests: (1) the device starts a task, setEnabled(false), setEnabled(true), revoke -> the session ends cancelled; (2) the device starts a task, RecordingSecretStore.failWrites = true, revoke -> the session ends cancelled.

**Trace.** Hub part run in a scratch copy: revoke on the hub that started the task gives [store_changed, audit, send, close, audit, cancel_task]; revoke on a hub reloaded from to_json after session_started with the same task id gives no action at all. hub.rs 1405-1413 (origin only from `requested`), 723 (None after a load), 1503-1518 (StoreChanged first, CancelTask last, only for a matching origin). RemoteControlService.swift 260-264 (announcement at start), 329-367 (stop drops the hub, not the task), 641-645 and 655-657 (after a failed write only close), 687-688 (the only caller of cancel), 715-730 (nothing re-issues it). RemoteControlView.swift 50-55 (list only while on), 314 (the promise). The existing test revokeKeepsOwnersTask (RemoteControlTests.swift 251-268) covers neither a restart nor a failed write.

## REM-4. A device whose "Start and stop tasks" is switched off during a task stays at "Task running" and cannot start tasks after it is switched on again

`Shell/Sources/JarvisKit/Remote/RemoteControllerModel.swift:981`, medium

**Scenario.** 1. A default device (start tasks + see progress) is connected; a task of the owner runs; the device shows "Task running". 2. The owner switches "Start and stop tasks" off for it, which clears startTasks and seeProgress (RemoteControlView 271-274). The hub unsubscribes the device and sends only PermissionsChanged. 3. The task ends; the device is not subscribed, so nothing is sent. 4. The owner switches the toggle on again. The device gets PermissionsChanged and subscribes; Subscribe answers with a pending question only, never with the busy state.

**What happens.** The controller keeps activity == .running: the composer is disabled, startTask throws "A task is already running on the phone.", and Stop gives "The phone refused: no task is running." It ends only with Disconnect + Reconnect after the switch, another task on the phone, or a relaunch. The same root the other way: a device allowed again while a task runs is told nothing and shows no Stop until the task's next message; devices with only "Approve for you" or "See what Jarvis sees" are told busy: true at connect but never the end.

**What should happen.** After a permission change the device shows the phone's real state and can start a task when the phone is free.

**Proposed fix.** In handle(_:), `.permissionsChanged`: after apply(permissions), `try? send(.hello)` (the Welcome carries `busy` for the new permissions). In `.welcome`: when `busy == nil`, set state.activity = .unknown. Optionally treat .denied(.notRunning) as .idle.

**Test.** RemoteControllerModel test: an owner's task runs, setPermissions(none), finish the task, setPermissions(start tasks + see progress) -> state.canStartTask becomes true and startTask is accepted.

**Trace.** Hub part run in a scratch copy: [TaskStarted]; permission off -> [PermissionsChanged none]; the end while off -> []; hello while off -> Welcome{busy: None}; permission on -> [PermissionsChanged default], subscribe -> []. hub.rs 1457-1490 (permissions_changed), 1442-1444 (Finished only to subscribers and the origin), 1626-1634 (busy None without permissions), 2388-2396 (Subscribe). RemoteControllerModel.swift 981-983, 999-1013 (apply never touches activity), 937-944 (`if let busy`), 265 and 535 (start blocked while busy), 984-987 (a denial changes nothing). ControllerView.swift 310, 320. The existing test seeProgressOff (RemoteControllerModelTests.swift 170-186) covers only the device's own task, whose end is still sent to its origin.

## REM-5. A default device that connects or reconnects while the phone waits for an unlock is never told, and one told "waiting" before a drop keeps saying it after the task went on

`core/jarvis-remote/src/hub.rs:2388`, medium

**Scenario.** Case A: 1. A task runs, the phone locks, the task waits for an unlock; the coarse "waiting" progress goes out once (coarse_sent = Some(true)). 2. A device with the default permissions connects now, or its connection dropped and comes back. Hello answers Welcome{busy: true}; Subscribe answers nothing; later progress events do not change `waiting`, so nothing is sent. Case B: 1. A connected device was told "waiting". 2. Its connection drops; the owner unlocks the phone meanwhile, coarse_sent becomes Some(false). 3. The device reconnects: Welcome{busy: true}, nothing else.

**What happens.** Case A: the device shows "Task running" for as long as the phone waits (up to 30 minutes by default), so nobody is told that an unlock is needed. Case B: the controller keeps its old progress and shows "Waiting for the phone to be unlocked" until the task ends, although it runs.

**What should happen.** ARCHITECTURE.md 164(4) and 651: a device with see progress is told that a task runs, that it waits for an unlock, and when that changes; after a reconnect it shows the current state.

**Proposed fix.** hub.rs, in the Subscribe arm after set_subscribed: when a task runs and coarse_sent is Some(waiting), send this connection the coarse Progress with that value (nothing while idle: an existing test expects an empty reply then). RemoteControllerModel `.welcome`: state.progress = nil, so that an old state never outlives its connection.

**Test.** Rust: task started, progress with waiting_for_unlock = true, drop the connection, connect again, hello, subscribe -> the reply must hold Progress{phase: WaitingForUnlock, waiting_for_unlock: true}; the same with `false` after the unlock. Swift: told waiting, dropConnectionForTesting(), unlock while away, reconnect -> statusTitle == "Task running".

**Trace.** Run in a scratch copy. Waiting: the first connection got Progress{step 0, WaitingForUnlock, waiting_for_unlock: true}; after the reconnect hello = Welcome{busy: Some(true)}, subscribe = [], the next waiting progress = []. After the unlock: hello busy true, subscribe = [], the next progress = []. hub.rs 1312-1330 (coarse_sent is one value for the whole hub, sent only on a change), 1414 and 1431 (its only resets), 2388-2396 (Subscribe sends only a pending question), 1626-1634 (Welcome carries only busy). RemoteControllerModel.swift 309 (the title reads state.progress), 687-760 (ended), 763-775 (drop) and 915-950 (.welcome): none clears state.progress.

## REM-6. The controller never notices a phone that stopped answering: it stays "Connected", a Stop has no effect and a typed task is lost

`Shell/Sources/JarvisKit/Remote/RemoteControllerModel.swift:992`, medium

**Scenario.** 1. The controller is connected and shows "Task running". 2. The phone leaves the Wi-Fi, or its Jarvis is suspended in the background: no FIN or RST reaches the controller. 3. The controller sends a ping every 30 s; the pongs stop coming, but `.pong` does nothing and no time of the last received bytes is kept. 4. The user taps Stop, or types a task and sends it.

**What happens.** "Asked the phone to stop the task" or "Asked the phone to start a task" is logged and the composer is emptied, but nothing reaches Jarvis. No error and no reconnect follow until TCP itself gives up, which takes minutes, and never happens while the suspended phone's kernel still acknowledges. When the phone comes back, its hub closes connections idle for 120 s before it reads what arrived late (by design), so the task is gone without a word.

**What should happen.** After two or three unanswered pings the controller treats the connection as lost: it says so, reconnects by its policy, and does not accept commands meanwhile. The phone's side already does this (IDLE_TIMEOUT_MS).

**Proposed fix.** Keep `lastReceived` (set in receive(_:)); in startPinging, before sending the next ping, close link?.connection when nothing arrived for more than two intervals. The close is reported and reconnected like any loss. Nothing in the protocol changes.

**Test.** RemoteControllerModel test with a RemoteConnection fake that passes the handshake and then swallows everything, keepAlive 20 ms: state.phase must leave .connected within a few intervals.

**Trace.** By reading. RemoteControllerModel.swift 799-811 (the pinger only sends), 992-993 (`case .pong: break`), 820-883 (receive keeps no time), 529-541 and 544-550 (a command counts as sent once written). RemoteControllerAdapters.swift 45-48 (NWParameters.tcp without keepalive), 71-103 (after `ready` only .failed and .cancelled end it; .waiting and viability are ignored), 105-114. ControllerView.swift 353-354 (composer emptied). hub.rs 1778-1782 (the phone's own idle close). ARCHITECTURE.md 649-650 describes keep-alive and reconnect for a reported loss only; no test covers a silent peer.

## REM-7. A device with "Approve for you" but not "Start and stop tasks" gets a question only if it is connected at the moment the question is asked

`core/jarvis-remote/src/hub.rs:2304`, low

**Scenario.** 1. The owner gives an iPad only "Approve for you" (start tasks and see progress off). 2. A task on the phone asks a question the iPad may approve. 3. The iPad connects a second later, or its connection drops and comes back while the question is open. 4. Hello answers Welcome{busy: true}; the controller does not subscribe without see progress, and Subscribe would be refused (NotPermitted).

**What happens.** The iPad is never sent the open question and cannot answer it, although it is allowed to and a question that arrives one second after the connection does reach it. Every reconnect loses the question (the controller drops it with the connection and relies on the phone sending it again).

**What should happen.** As for other devices (ARCHITECTURE.md 650: the phone sends a pending question again after a reconnect): a device that may approve the pending question gets it when it connects.

**Proposed fix.** hub.rs, Hello arm: after the Welcome, when !perms.see_progress and pending_message(perms) has can_approve == true, call send_pending(conn_id, device_id, &msg, fx).

**Test.** Rust: device with approve only, ConfirmRequested{SendMessage}, then connect and hello -> the replies must hold ConfirmPending{can_approve: true}, and its Decision is accepted.

**Trace.** Run in a scratch copy: late approver: hello = Welcome{approve only, busy true}, subscribe = [Denied NotPermitted], no ConfirmPending; the same device connected when the question is asked: ConfirmPending{can_approve: true}. hub.rs 2914-2933 (the broadcast includes approvers who are not subscribed, 2927), 2304-2307 (Hello), 2388-2391 (Subscribe refused). RemoteControllerModel.swift 694-696 and 771-773 (the question goes with its connection), 1002-1012 (no subscribe without see progress).

## REM-8. After remote control was off, a device with "See what Jarvis sees" gets the last screen of an earlier task as the current one

`Shell/Sources/JarvisKit/Remote/RemoteControlService.swift:329`, low

**Scenario.** 1. Remote control is on; task A ends on a Mail screen; lastScreen keeps it (.sessionFinished does not clear it). 2. The owner switches remote control off. 3. He starts task B in Notes. taskEvent returns at once while the hub is nil, so the reset in .sessionStarted and B's new screens are missed. 4. He switches remote control on while the model thinks; an iPad with "See what Jarvis sees" reconnects within seconds. 5. The next .progress event is sent with lastScreen, which is still A's.

**What happens.** The iPad receives B's step and app together with the (redacted) text of A's Mail screen, until B's next observation. This also reaches a device that was given the permission only after task A.

**What should happen.** Screen text belongs to the running task's latest observation; nothing is sent until there is one.

**Proposed fix.** `lastScreen = nil` in stop() (beside inbox = [] and ready = []); start() then never begins with an old screen.

**Test.** RemoteHarness with a gated scripted model: task A ends on a screen with the text "MAIL-A"; setEnabled(false); start task B up to the model call; setEnabled(true); connect a device with see_screen_text; release a progress -> no progress may contain "MAIL-A".

**Trace.** By reading. RemoteControlService.swift 792 (guard hub != nil), 794-795 (the only reset at a task's start), 806-809 (screens kept), 812-818 (sent with the next progress), 829-833 (not cleared at the end), 329-367 (stop does not clear it), 234-265 (nor does start). hub.rs 1303-1307 and 1337-1343 (the hub trusts the screen it is handed; only the lock and hidden flags of the current progress filter it).

## REM-9. What was shown under a permission stays on the device after the permission is switched off during a task

`Shell/Sources/JarvisKit/Remote/RemoteControllerModel.swift:1007`, low

**Scenario.** 1. An iPad has "Start and stop tasks" and "See what Jarvis sees"; a task runs; the iPad shows step, app and the redacted screen text. 2. The owner switches "See what Jarvis sees" off. The hub sends PermissionsChanged only; coarse_sent is already set, so no coarse progress follows either. Second form: "Approve for you" is switched off while a question is open on the iPad.

**What happens.** The last screen text, app and step stay on the iPad's screen until the task ends (or waits for an unlock). In the second form the question keeps its Approve button; tapping it gives "The phone refused: this device is not allowed to do that."

**What should happen.** After the switch the iPad shows only what its permissions allow: "Working", and the question without Approve.

**Proposed fix.** RemoteControllerModel.apply: `if !permissions.seeScreenText { state.progress = nil }` and `if !permissions.approve { state.question?.canApprove = false }`. Better still, hub.rs permissions_changed also sends the coarse progress and the pending question again for the new permissions.

**Test.** Controller test: a device with screen text gets a progress with screenText; setPermissions without seeScreenText -> state.progress?.screenText == nil and app == nil. A second one: an open question, approve off -> state.canAnswer == false.

**Trace.** By reading. hub.rs 1457-1490 (permissions_changed sends only PermissionsChanged), 1313-1330 (the coarse state goes out only when it changes). RemoteControllerModel.swift 981-983 and 999-1013: progress is cleared only when see progress goes, and the question's canApprove is not touched. ControllerView.swift 149-150 and 471-480 show the kept text. Approve itself is refused by the hub (hub.rs 2434-2436), so nothing is approved.

## REM-10. A Keychain failure while pairing is reported as "The phone did not accept the code", and the phone keeps a device that has no key

`Shell/Sources/JarvisKit/Remote/RemoteControllerModel.swift:855`, low

**Scenario.** 1. The user types the right code. 2. The phone accepts; the client returns Paired, Connected and Send(hello) in one batch. 3. receive() writes every Send first (831), so the hello that confirms the pairing leaves, and only then stores the credentials (852). 4. The Keychain write fails (for example the device locked before its first unlock, or no space).

**What happens.** The phone now lists a device waiting for confirmation (the code is used up), while this device holds no key. The controller sets lastError to the store error and closes; ended() then overwrites it with "The phone did not accept the code. Check it on the phone and try again; after 5 wrong codes the phone pauses pairing for a while.", and pair() throws that text. The user retypes a used code and may confirm a device on the phone that can never connect.

**What should happen.** The pairing is confirmed to the phone only after the key is stored (the phone then keeps nothing), and the error names the real cause.

**Proposed fix.** In receive(_:): handle `.paired` (store the key) before the loop at 831 writes the frames, and return without writing them when the store fails. In ended(): keep an existing state.lastError for a failed pairing.

**Test.** RecordingSecretStore.failWrites = true on the controller, pair with a right code -> the thrown error names the store, and the phone's pendingDevices stays empty.

**Trace.** By reading. client.rs 421-430 (the three events in one batch). RemoteControllerModel.swift 831 (sends first), 844-860 (store after), 697-705 (ended overwrites lastError), 462 (pair throws lastError). hub.rs 2144-2181 (the first data frame turns the provisional device into a pending one and pushes StoreChanged), 1954 (the offer is used up).

## REM-11. "Stop watching" followed at once by "Watch" ends the new stream on the device while the phone keeps streaming to it

`core/jarvis-remote/src/client.rs:469`, low

**Scenario.** 1. The controller watches the Live view. 2. The user taps "Stop watching" and, within one round trip, "Watch the screen layout" (the button is offered at once). 3. The phone answers the stop with ViewerEnded{Stopped} and the start with a snapshot. 4. The client gets the Ended of the earlier stop after it already sent the new start.

**What happens.** The late Ended sets watching = false and the snapshot after it is ignored. The controller says "Stopped" and gives up the wish to watch, while the phone goes on streaming and shows "Watching now" for this device. A further tap recovers it.

**What should happen.** The answer to an older stop does not end a newer watch.

**Proposed fix.** client.rs: count the stops sent in send_viewer(StopWatching); in on_viewer, for ViewerEnded{Stopped} with that count above 0, lower it and, when a start was sent after that stop, return without touching `watching` or pushing the event (the phone answers every stop with exactly one Ended, on one ordered connection).

**Test.** Rust: start_watching, stop_watching and start_watching sent before any reply is read, then deliver all replies -> client.is_watching() is true and a Snapshot event is returned.

**Trace.** Run in a scratch copy: after stop + start the viewer events were only ["ended Stopped"]; client watching = false, hub watching = true. client.rs 469-472 (Ended ends any stream), 481-484 (the snapshot is ignored), 538-548. hub.rs 2734-2752 (always answers Ended), 2726-2732 (the new watch with its snapshot). RemoteLiveView.swift 106-110 and RemoteControllerModel.swift 270-277 (Watch is offered at once after Stop), 834-838 (watchWanted = false). RemoteControlView.swift 341-344 ("Watching now").

## REM-12. A task of more than 2,000 characters typed on the controller is lost

`Shell/Sources/JarvisKit/Remote/RemoteControllerModel.swift:529`, low

**Scenario.** 1. The user pastes a text of 2,001 characters into "Ask that phone to do something" and taps send. 2. startTask checks only that it is not empty and sends it. 3. The view empties the composer because no error was thrown. 4. The phone refuses it (InvalidRequest).

**What happens.** "The phone refused a request that was empty or too long." appears, and the text is gone.

**What should happen.** The limit is checked before sending, and the text stays in the composer.

**Proposed fix.** startTask: `guard task.count <= limit else { throw RemoteControllerError.notAllowed("That is too long to send (at most 2,000 characters).") }`, with the limit exported by the core (MAX_TASK_TEXT_CHARS), counted in unicode scalars as the hub does.

**Test.** `#expect(throws: RemoteControllerError.self) { try c.startTask(String(repeating: "a", count: 2_001)) }`, and nothing is sent.

**Trace.** By reading. RemoteControllerModel.swift 529-541 (no length check), 1088 (the refusal text). ControllerView.swift 349-355 (`if error == nil { task = "" }`). hub.rs 121 (MAX_TASK_TEXT_CHARS), 2313-2323 (refused as InvalidRequest).

## REM-13. Confirm tapped just after a pending device ran out of time leaves its connection open and untold

`core/jarvis-remote/src/hub.rs:855`, low

**Scenario.** 1. A device waits for confirmation and is connected. 2. Its 10 minutes run out; before the next tick (one per second) the owner taps Confirm. 3. confirm_device calls expire first, which removes the pending device and its connection from the hub and produces Send(Removed), Close and audit entries. 4. The device is unknown now, so the call returns Err(UnknownDevice), and those effects are dropped with it; only the store write is asked for again.

**What happens.** The hub has forgotten the connection, but the shell never closes it. The device stays at "Waiting for confirmation on the phone", its pings get no answer, and the open socket keeps one of its peer's places in the transport until one side goes away. The audit log has no entry for the expiry.

**What should happen.** The device is told that it was removed and its connection is closed, as when the tick notices the expiry.

**Proposed fix.** confirm_device: look the device up first and treat one whose expires_at_ms has passed as UnknownDevice without calling expire, so that the next tick does the expiry with all its effects. (Or keep the dropped effects for the next call, as is done for the write.)

**Test.** Rust: pair, move the clock 10 minutes on without a tick, confirm_device -> Err; then the next tick's effects must hold a Close for that connection.

**Trace.** Run in a scratch copy: before: pending = 1, connections = 1; confirm: Err(UnknownDevice), pending = 0, connections = 0; next tick: [StoreChanged] only (no Close, no Removed, no audit entry); the device's next ping: []. hub.rs 844-861 (effects dropped with the error), 1754-1768 (expire runs expire_pending), 1638-1684 (it closes the removed device's connections). RemoteControlService.swift 433-435 and its ownerAction (510-521): an error carries no effects to the shell.

## REM-14. After a rebuilt hub the running task is unknown to remote control, and a failed reload leaves the listener running with no way to switch it off

`Shell/Sources/JarvisKit/Remote/RemoteControlService.swift:873`, low

**Scenario.** Needs a panic in the core (the case rebuild() exists for). 1. A task runs; a hub call returns "poisoned"; rebuild() loads a new hub from the store. 2. Unlike start() (260-264), it does not announce the running session or workflow. 3. A device reconnects. Second form: the secret store cannot be read at that moment (loadHub returns false) and rebuild() calls stop(), which returns at its first guard because the hub is already nil. 4. The owner switches remote control off, later on again.

**What happens.** First form: Welcome says not busy, the device shows Idle, and its Stop is not offered or is refused ("no task is running") although the task runs. Second form: the listener, its consumer and the ticker keep running, also after the owner switched remote control off; a later start() opens a second transport beside the old one, whose connection ids start at 1 again and collide with it.

**What should happen.** After a rebuild the devices see and can stop the running task; when the state cannot be loaded, the listener stops.

**Proposed fix.** Move lines 260-264 into a helper that rebuild() calls after loadHub() too. In rebuild(), when loading fails, stop the transport, consumer and ticker (split the clean-up part of stop() from its `guard let hub`).

**Test.** HubProbe.poisonNext during a running task, let the device reconnect -> state.canStop is true and stop() ends the task. A second one with a secret store whose reads fail during the rebuild -> the transport was stopped.

**Trace.** By reading. RemoteControlService.swift 861-864 (a poisoned hub leads to rebuild), 873-891 (no announcement; stop() on failure), 330-333 (stop returns early when the hub is nil), 260-264 (what start() does), 269-280 (a new transport replaces the references without stopping the old one, whose consumer task keeps it alive). hub.rs 1002-1004 (busy only from running/requested), 2373-2380 (Cancel is denied with NotRunning).

## Suspicions that turned out to be handled

- "Approve for you" switched off while a question is open: the hub checks the permission at each decision, so a late approval is refused (only the button stays, see the finding on shown state)
- Two controllers answer one question: `decided` in the hub and the binding to one prompt id let exactly one through (test twoDevicesRace)
- A decline from a device that was never shown the question is refused
- Phone-only questions and never-remote categories are refused in the hub, in the service and in the controller
- An answer that arrives before the phone's prompt is installed is bound to its prompt when the decision comes
- Ordering of Live view frames and other messages: `ready` is carried out before `inbox`, so the frame counters stay in order
- Connection ids reused after a transport restart: the hub is told about the closed ones first
- A start while a task runs is refused, not queued; a refused remote start cannot race the owner's own start (everything is synchronous on the main actor)
- An oversized skills reply is trimmed until it fits one frame
- A stalled Live view device gets a bounded amount; a snapshot clears the queue and the held-back screen
- A replayed connect request is refused; request ids and nonces are leased ahead and never reused after a restart
- A flood of handshakes never evicts authenticated connections; a device's cap replaces only its own oldest connection
- A provisional device whose first frame never comes is dropped
- Reconnect storms are bounded: the attempt counts start again only after a connection stayed up
- Commands sent before a long suspension are not run on resume: idle connections are expired before the bytes are read
- A device with approve only loses the question card when the task is stopped
- The controller cannot stay stuck in the pairing phase: the timeout ends it and pair() returns
- The per-peer connection limiter is released on both the drop and the close path
- Stop from any paired device ends the owner's own task or workflow: by design (documented)
- A failed store write closes every connection, keeps the question on the phone and is retried at each tick
- A forged or truncated store never loads a pending device as confirmed
- No lock-screen text and no secrets reach a device, also when the shell passes a locked screen by mistake
- The controller's buffer of 256 chunks fails closed when a peer floods it
- Events left in the inbox after a hub rebuild name unknown connections and are ignored
- open_pairing does not run the expiry, so it drops no effects
- A new Live view model per run restarts its counters; the encoder notices (other task id, fewer steps, earlier screen id) and starts again with a snapshot
- The delta decoder is bounded, and non-finite coordinates survive the round trip without a crash
- ask_user questions not reaching devices is stated in the threat model
- Steps of a workflow started remotely are not flagged remote, but their text is the owner's own (no arguments cross); remote tasks and skills are flagged
- Remote task ids start at 1 again after a hub reload: no collision, since a start while busy is refused and unknown finished ids are ignored
- Remote control after a restart of the locked phone: it is started once the settings can be read after the first unlock (reloadSettings)
