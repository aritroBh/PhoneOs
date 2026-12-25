# Live view: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| VIEW-1 | medium | The Live view names and outlines a different control than the one Jarvis tapped (tab bars, menus and headers over a page) | fixed in 94131b6 |
| VIEW-2 | medium | Text of Home Screen widgets reaches the Live view and every watching device | fixed in 94131b6 (screen text 6adefb1) |
| VIEW-3 | medium | Jarvis's own screen (the task's exact words, full links) is streamed to devices that may only watch the layout | fixed in 94131b6 (app 7ecc22f, 20d1b5a) |
| VIEW-4 | medium | A run the owner has dismissed stays in the remote hub and is sent to a device that starts watching later | fixed in 7ecc22f (app 20d1b5a) |
| VIEW-5 | low | Stop, then Watch again within one round trip: the controller says "Stopped." while the phone keeps streaming | fixed in 6adefb1 |
| VIEW-6 | low | The picture beside a question never outlines a notification banner on the Home Screen | fixed in 94131b6 |
| VIEW-7 | low | The approval sheet can print the line of a control the question is not about | fixed in 7ecc22f |

## VIEW-1. The Live view names and outlines a different control than the one Jarvis tapped (tab bars, menus and headers over a page)

`core/jarvis-viewer/src/reducer.rs:1058`, medium

**Scenario.** 1. The screen is the real iOS Contacts edit form (core/jarvis-agent/tests/fixtures/ios26_probes3/p5c-contacts-01-no-delete-tree.txt). 2. The model replies {"action":"tap","element":5}. Element 5 is Button "close", frame (24, 66, 36 x 36). 3. The core sends Tap (42, 78). 4. The reducer looks for the DEEPEST node that contains this point. It finds Image "add", frame (39, 77, 26 x 26), depth 16, which lies outside the button in the tree.

The same happens on every tab bar over a scrolled list. In p13g-revealed-tap-01-rows-tap-row-tree.txt, Button "Control" (325, 877, 90 x 54) is tapped at (370, 904), and the reducer finds the row "Tap row 14" (20, 902, 400 x 52), depth 20.

Other real trees: Safari's "Done" above the keyboard becomes "Jarvis QA form" (a 440 x 796 box, the whole page). The contact picker's "Close" becomes "Private Access to Contacts". "Cut" in the edit menu becomes "Hold for the context menu".

**What happens.** The caption says Tap “add” and the outline is drawn around that icon, while Jarvis closed the form. VoiceOver reads the same caption. A watching device gets the same caption and target, and without the screen-text permission it has nothing to compare them with. On the phone, the step list below the Live view says Tap "close", so the two contradict each other.

I measured this on all real app trees with the tap a session really sends for each listed element (1,746 taps):
- 832 name the right control
- 118 name another element
- 494 outline another element without a name
- 302 outline only an inner part (55 of them under the part's own label)

**What should happen.** The caption and the outline show the control the core tapped. The approval picture already refuses to guess an element from a point (approval.rs, comment on point_mark).

**Proposed fix.** In Reducer::add_step (reducer.rs 634-688, for tap, long press and swipe start), take the target from the core's own hit test on the list the model got. Set shown = home_view(screen), or the screen itself, and view = compact_view(&shown). Then call jarvis_safety::control_at(point, &view.screen, Some(&ScreenTree { … })), else take the smallest listed element that contains the point. That is what action_target does at jarvis-agent/src/session.rs:5481-5495. Use target_node only when neither finds anything, and keep target_field as it is.

I tried this for taps in a scratch copy: all 1,804 taps (Home Screen included) are then named right, against 883 before. In jarvis-viewer's own tests one expectation changes: tests/timeline.rs:141 expects the StaticText inside the button and gets the Button. The same expectation stands in jarvis-ffi/tests/viewer.rs:58 and LiveViewModelTests.swift:140 (not run).

**Test.** Small: a page whose row is nested three levels deep, with a shallower tab-bar Button "Control" drawn over it. Feed the look and the tap on the button, then assert the caption is Tap “Control” and the target frame is the button's. Broad: for every tree in jarvis-agent/tests/fixtures/ios26_probes*, tap each listed element through a session, feed the look and the command to a Reducer, and assert that the step's target label is the listed label.

**Trace.** Path: session.rs plans the tap at a point the core has checked is uncontested (commands.rs, Action::Tap → tap_spot) → driver update Effect(Act(Tap)) → reducer.rs:642 target_node (also 660 and 683) → reducer.rs:1058 `let deeper = best.as_ref().is_none_or(|(_, _, d)| depth >= *d)`, so tree depth beats what is drawn on top → pointer_caption (reducer.rs:1172) → live.rs:80 → LiveScreenView.swift:359 draws the outline. delta.rs sends caption and target to watching devices.

The module comment calls the target a display aid (no decision reads it), but nothing says it may name another control. The Known gaps do not mention it, and no viewer test has overlapping controls.

Run, original code: `ALL: 1804 taps, 883 right, 784 without a name, 137 name something else`. With the fix: `ALL: 1804 taps, 1804 right, 0 without a name, 0 name something else`. On the 1,746 app taps, control_at answered with the tapped control 1,483 times, with none 263 times, and never with another control.

## VIEW-2. Text of Home Screen widgets reaches the Live view and every watching device

`core/jarvis-viewer/src/reducer.rs:533`, medium

**Scenario.** 1. The first Home Screen page has the Calendar widget showing "Oncology, Dr. Meyer 15:00". 2. Remote control is on. A paired Mac may "Watch the screen layout" but may not see screen text, and it is watching. 3. A task looks at the Home Screen. The Today view does the same with news headlines and battery names.

**What happens.** The device receives the labels "THURSDAY, NOVEMBER 26", "THURSDAY", "26", "Oncology, Dr. Meyer 15:00", "Calendar", … and keeps them as its last picture. The model itself never sees the widget's text.

**What should happen.** docs/ARCHITECTURE.md:272 says that on a SpringBoard screen the tree used for the prompt, the history, the Live view and the remote text is home_view(raw), and that a widget becomes a box without a label. The comment at jarvis-agent/src/session.rs:2683 says the same: "what a widget shows never reaches the model, a prompt, a history line, a note or the Live view".

**Proposed fix.** In ingest_tree (reducer.rs:533) and ingest_text (reducer.rs:571), set `let shown = jarvis_safety::home_view(&screen);` and draw the wireframe from `&shown.as_ref().unwrap_or(&screen).root`. Take the step targets in add_step from the same tree. Keep the raw screen in remember_screen, because the approval's digest check needs it. jarvis-viewer already depends on jarvis-safety. remote_screen_text (jarvis-ffi/src/convert.rs:2865) also compacts the raw screen; today that sends the widgets' names to devices with screen text.

**Test.** Feed the real tree ios26_probes3/p15-springboard-02-home-runner-tree.txt to a Reducer. Assert that no timeline label contains "No Events Today" while "Settings" is still there. Do the same end to end through RemoteHub::viewer_update and a watching client.

**Trace.** Path: XCUITestPhoneRunner sends SpringBoard's whole tree → SessionDriver.swift:224 emits the raw event → JarvisCoordinator.swift:368-371 → AppModel.swift:662-665 feedViewer → jarvis-ffi/src/viewer.rs:513-535 → reducer.rs:533 → live_remote.rs:113 → hub.rs:934 → device. home_view is applied only to the session's own copy (session.rs:2706).

Run, hub to paired client in memory, with the real tree and only the text "No Events Today" replaced: the device held the labels above, while home_view(tree) did not contain "Oncology". No viewer or remote test uses an unlocked Home Screen with widgets.

## VIEW-3. Jarvis's own screen (the task's exact words, full links) is streamed to devices that may only watch the layout

`core/jarvis-viewer/src/reducer.rs:519`, medium

**Scenario.** 1. A paired device may watch the layout but may not see screen text, and it is watching. 2. The owner types "Text my sister that I am pregnant" and starts it. 3. The first look has Jarvis's run screen in front (driveOwnApp is false by default). Its title is the task's exact words, and its step list shows links in full.

**What happens.** The device receives the labels "Text my sister that I am pregnant" and "Open https://example.com/reset?token=[r…". The model gets only a fixed note for this screen, and a device WITH the screen-text permission gets nothing of it.

**What should happen.** An empty outline while Jarvis's own app is in front and the run does not drive it. ARCHITECTURE:164: a device never gets "the screen text of … Jarvis's own app while the run does not drive it". hub.rs:1301: "the model saw a stub of it; a remote device sees no more". TaskStarted is sent without any text for the same reason.

**Proposed fix.** Progress.screen_hidden arrives one update after the look, which is too late for the stream. So give ReducerConfig (and CoreViewerConfig) the app's own bundle ids: JarvisOwnBundles.ids(main:), or an empty list when the run drives the own app. In ingest_tree and ingest_text, keep no elements for such a screen, and leave the raw screen in remember_screen.

**Test.** Build a Reducer with "dev.jarvis.app" as its own id and feed an own-app tree with the label "Text my sister that I am pregnant". The encoded timeline must not contain it. With an empty id list it must still be drawn, because the simulator tests drive the own app.

**Trace.** Path: AppModel starts the run and shows RunView (RunView.swift:25-29 draws live.task; LiveRun.swift:225 `case .openUrl(let url): return "Open \(url)"`) → first Observe → SessionDriver.swift:224 → jarvis-ffi/src/viewer.rs:513-535 → reducer.rs:519 ingest_tree draws everything → live_remote.rs:113 → hub.rs:934 → device.

The FFI passes screen_hidden on (viewer.rs:552), but jarvis-viewer never reads it: a search for screen_hidden in core/jarvis-viewer/src finds nothing. The session strips only its own copy (session.rs:2721 own_hidden).

Run, hub to paired client, with Progress { screen_hidden: true } fed right after the look: the device held both labels above. The redaction removed the token but not the task's words.

## VIEW-4. A run the owner has dismissed stays in the remote hub and is sent to a device that starts watching later

`Shell/App/Jarvis/AppModel.swift:642`, medium

**Scenario.** 1. 10:00: a private run ends while remote control is on. 2. The owner taps "New task" and the run disappears from the phone. 3. 14:00: another device is paired and allowed to "Watch the screen layout" (or an already allowed device connects) and starts watching. No other run was started in between, and remote control was not turned off.

**What happens.** The device gets a snapshot of the 10:00 run: up to 100 step captions (tapped labels, typed text that may be shown) and the labels of its last screen. The phone no longer shows any of it, and nothing tells the owner it is still there. Only a new run, turning remote control off, or a restart of the app clears it.

**What should happen.** Nothing. dismissRun() is documented as "Leaves the finished run view. The Live view's replay and its frames go with it", and ARCHITECTURE:563 says a watcher sees the Run screen's timeline, which is empty by then.

**Proposed fix.** In dismissRun(), after resetViewer(), send one ignored event of the fresh viewer through the same path: feedViewer(.reply("")). The fresh viewer has a new run number, so the hub's encoder starts again empty, and devices watching at that moment get a reset. In dismissWorkflowRun() (line 941), add resetViewer() and the same call.

**Test.** JarvisKit: feed a finished run through RemoteControlService.feedLiveView, then feed .reply("") of a new LiveViewModel. Pair and allow a device, start watching, and expect no steps and no screens in the snapshot. Without the second feed, today's behaviour, the old steps arrive.

**Trace.** Path: hub.rs:670/741 holds one DeltaEncoder with the last timeline. It is fed only in viewer_update (hub.rs:934) and never cleared. AppModel.swift:663 is the only caller of feedLiveView, and dismissRun (642-650) only replaces the local viewer. Later, StartWatching (hub.rs handle_viewer, `needs_snapshot: true`) makes the pump send self.viewer.snapshot().

Run with the real hub and client: a device paired 4 h later held the label "Dr. Meyer oncology" and the caption Tap “Dr. Meyer oncology”. After viewer_update with a fresh LiveView under another run number it held no labels and no steps, so the fix works in the core. The Swift side was read, not run.

## VIEW-5. Stop, then Watch again within one round trip: the controller says "Stopped." while the phone keeps streaming

`core/jarvis-remote/src/client.rs:469`, low

**Scenario.** 1. The controller watches over a slow link. Its answer to a stop waits behind up to 128 KiB of queued deltas. 2. The user taps Stop and then Watch before that answer arrives. 3. The phone answers the stop with viewer_ended { stopped } and then starts the new stream.

**What happens.** The late "stopped" switches the NEW watch off in the client. The controller shows "Stopped." and drops every frame, while the phone shows "Watching now" and keeps sending. In the run, 7,110 more bytes went out in 5 updates, all thrown away. Tapping Watch again recovers.

**What should happen.** The second Watch stays on and its snapshot is shown.

**Proposed fix.** In RemoteClient::on_viewer, ignore ViewerEnded { reason: Stopped } while self.viewer.watching is true. The client's own stop sets watching to false (send_viewer, StopWatching), and the hub sends Stopped only as the answer to a stop (hub.rs:2745 is the only place). So a Stopped that arrives while watching always belongs to an earlier stop. PermissionRevoked and Other keep ending the stream.

**Test.** Watching client: send StopWatching and StartWatching back to back, let the hub handle both, then deliver its answers. Expect client.is_watching() to be true and a Snapshot event. Today: is_watching() is false and the only event is Ended { Stopped }.

**Trace.** Path: RemoteControllerModel.stopWatching / startWatching (567-594) → client.rs send_viewer (stop sets watching = false, start sets it true) → hub.rs handle_viewer (StopWatching answers ViewerEnded { Stopped }, StartWatching sets a new Watch) → client.rs:469-473 sets watching = false for any ViewerEnded → client.rs:481-484 ignores all later frames → RemoteLiveView.swift:136 .ended → RemoteControllerModel.receive sets watchWanted = false, so it does not ask again either.

Run output: client watching after start true; events ["ended Stopped"]; then client watching false, phone streams true, 7110 bytes sent, no further events. No test in core/jarvis-remote or JarvisKitTests stops and starts again on one connection.

## VIEW-6. The picture beside a question never outlines a notification banner on the Home Screen

`core/jarvis-viewer/src/approval.rs:188`, low

**Scenario.** 1. The Home Screen shows a notification banner (real tree ios26_probes/banner_springboard.txt). 2. The model gets one element, [1] Button "now, Jarvis probe, Probe banner 4417", frame (8, 58.7, 424 x 66), and taps it. 3. Jarvis asks the owner.

**What happens.** Nothing is outlined, and the sheet says "Jarvis could not mark the target; read the question." The picture is computed from the raw tree. There the banner is element 5, and element 1 is something else.

**What should happen.** The banner is outlined. The module's own rule is that the outline comes from the same tree and element numbers the core used.

**Proposed fix.** In element_mark, line 188: `let shown = jarvis_safety::home_view(evaluated.screen); let compact = jarvis_observe::compact(shown.as_ref().unwrap_or(evaluated.screen));`. The digest check above it stays on the raw screen.

**Test.** Use banner_springboard.txt and a ConfirmRequest whose target is element 1 of compact(home_view(screen)), with its frame and the raw digest. Expect ApprovalMark::Outline with the banner's frame.

**Trace.** Path: session.rs:2706-2709 lists elements from home_view(screen) → the request states element 1 and its frame → approval.rs:188 compacts the raw screen → element 1 has another frame → approval.rs:195 returns ApprovalMark::Nothing. This fails safe (no wrong box), so the severity is low.

Run over every real tree with tap, long press, type and swipe on every element: 4,886 questions, 4,881 outlined. The five without a mark are two on this banner and three on a notification from a lock-screen capture, which on a phone is a locked observation.

## VIEW-7. The approval sheet can print the line of a control the question is not about

`Shell/App/Jarvis/Views/OwnerSheets.swift:39`, low

**Scenario.** 1. The model server does not enforce the JSON schema the app sends. 2. On a shop page the model replies {"action":"open_app","app":"Maps","element":2}. 3. The core ignores the extra field and asks "Open Maps. Jarvis has read Shop in this task…".

**What happens.** Below that question the sheet shows `[2] Button "Show on the map"`, a control the action does not touch. The same happens with open_url plus an unused "element".

**What should happen.** No element line, because the core's request names no element.

**Proposed fix.** In elementLine, also require that the core names an element: `guard request.target?.element != nil, let index = model.live.chosen, …`.

**Test.** Move the line into a small JarvisKit function of (LiveRun, ConfirmRequest). After the reply above, expect nil for a request whose target has no element, and the line for a normal tap request.

**Trace.** Path: LiveRun.swift:126-132 stores json["element"] as `chosen` for ANY action → OwnerSheets.swift:39-43 looks it up in the prompt's list → lines 92-97 print it as confirm.element. The core's parser drops fields an action does not have (jarvis-agent/src/parser.rs).

Run: the reply above gives a Confirm with target element None and the summary "Open Maps. Jarvis has read Shop in this task…"; an open_url reply behaves the same. Condition: the app sends a schema with additionalProperties: false by default, so this needs a server that ignores it. In the normal flow the line is right, because every question directly follows the reply of the same step. The Swift side was read, not run.

## Suspicions that turned out to be handled

- Approval outline on real screens: 4,881 of 4,886 questions over all real trees are outlined; the only real miss is the Home Screen banner, reported above.
- A wrong control outlined after element numbers shift: the frame check (approval.rs:195) and the digest check mark nothing instead.
- Typed text shown because the wrong target guess calls the field plain: the core looks again after the focusing tap and types only into a focused field, so the evidence comes from the new screen.
- Typed text repeated as a label inside a text field: not in any real tree fixture; element values are never drawn.
- Picture of an earlier question with the same text: request equality and the store's questionKey stop it.
- Approval picture cleared while the question is still open: the driver sends no update between the question and the answer.
- Approval screenshot kept too long: removed on every exit path, at run start and end, and on lock; a wrong aspect ratio falls back to the layout.
- Enlarged screenshot left over the next question: the sheet is keyed by the prompt's id.
- Element line in the normal flow: every question directly follows the reply of the same step, and conflicting element numbers are refused by the core.
- A late reply of an abandoned model call changing the element line: the model client throws on cancellation, so nothing is reported.
- Real-screen frames of a workflow run after Done: only LiveScreenView sets isShown (line 123) and the workflow screen has none, so runEnded() drops the frames.
- Live view frames taken around a lock: the lock state is checked again after the capture and the frame is dropped.
- Control Center, Notification Center, App Switcher, App Library and folders: the runner sends only the application node, so nothing of them is drawn.
- Frames of two runs mixed up: a UUID task id per run and one frame per look.
- The controller drawing an old run's wireframe under a reused screen id: a reset empties the timeline and the cache is pruned first.
- An old run's rate-limited screen sent after a reset: the reset clears the waiting screen (hub.rs:553-559).
- A gap that never heals: advancing deltas are numbered one by one, a break asks for one snapshot, and a property test covers it.
- Late step changes for steps left out of a snapshot: tolerated (delta.rs:1207-1210 and 1245-1252).
- Queued frames after the permission is turned off: the stream is taken away in the same call, and unconfirmed devices cannot hold the permission.
- Hub rebuilt or remote control toggled during a run: a unique run number and a full comparison restart the stream.
- Memory growth: 200 steps, 201 screens, 400 elements per screen, 4,096 remembered labels and a 256 KiB queue per device are enforced.
- Hostile deltas from a phone: bounded, refused with one resync, property-tested.
- Controller after Forget: it gets a new view and a new state, so nothing of the old phone stays.
- Turning off "Show real screen in Live view" while a finished run is shown: the frames are removed.
- A failed or poisoned viewer: the reset gives another run number and the approval picture is dropped.
