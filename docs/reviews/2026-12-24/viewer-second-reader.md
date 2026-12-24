# Live view: second reader, 2026-12-24

Somebody who did not write `viewer.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `viewer.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| VIEW-8 | medium | What a denied app shows is sent to paired devices with the first look of any task | fixed in 983bcec |
| VIEW-9 | medium | Jarvis's own run screen shows element values as text, and a look at Jarvis sends them to watching devices | fixed in 94131b6 (nothing of Jarvis's own screens is drawn or sent; the app 20d1b5a) |
| VIEW-10 | low | "That phone streams a newer format" disappears after a moment, and Watch repeats the loop | fixed in 983bcec |
| VIEW-11 | low | A workflow's start clears the phone's Live view but not the devices': they see the last run's screen as if it were current | fixed in 20d1b5a (`resetViewer`) |
| VIEW-12 | low | Scrolls and swipes outline a control that was not meant | fixed in 983bcec |
| VIEW-13 | low | A stray "element" on open_app highlights an untouched control | fixed in b35202c |
| VIEW-14 | low | On the Home Screen devices get the names of the widgets | fixed in 6adefb1 |

**VIEW-8.** MEDIUM, run. core/jarvis-agent/src/session.rs:1068 with core/jarvis-viewer/src/reducer.rs:519-533 and Shell/Sources/JarvisKit/Remote/RemoteControlService.swift:806-818: the content of a DENIED app is sent to devices. Scenario: Passwords is open on the phone (denied by default like Wallet; AppsView.swift:303 tells the owner "Closed: the app is denied."), and a paired device, a schedule or voice starts any task. The session stops as Blocked (session.rs:1125) without one model call, but the look has already been drawn and streamed, and it stays as the run's last picture. In my run the layout-only device held "mybank.example, anna.mueller@example.com", "User Name" and "clinic.example, patient 4471". The device with screen text got the same as label: value text in the Finished progress, because screen_hidden covers only Jarvis's own app. An app the owner set to Denied behaves the same (a bank screen went out as "Checking · Loan payment overdue, $1,250.00 · Transfer"). Fix: in Session::progress use `screen_hidden: self.own_hidden || check_app(&self.config.policy, app).is_denied()`, and give ReducerConfig the denied list next to the own bundle ids, so ingest_tree and ingest_text keep no elements for such a screen.

**VIEW-9.** MEDIUM, part of finding 3, read and not run. Shell/App/Jarvis/Views/RunView.swift:73 and 343-344, and WorkflowsView.swift:915: Jarvis's own run screen shows the element list of the last prompt with each element's VALUE as text, and every row is combined into one accessibility label (`.accessibilityElement(children: .combine)`). When a look catches Jarvis in front (after an approval, or in a workflow's run view), those values reach watching devices as labels, although ARCHITECTURE.md:563 says element values are never sent. The fix of finding 3 covers it.

**VIEW-10.** LOW, run in the core. core/jarvis-remote/src/client.rs:469 with 489-500, and Shell/Sources/JarvisKit/Viewer/RemoteLiveView.swift:136: the phone streams a newer format. The client sends a stop and shows "That phone streams a newer format. Update Jarvis on this device". One round trip later the phone's ViewerEnded{Stopped} overwrites it with "Stopped." and enables Watch again. The notice disappears after a moment, and every new tap on Watch repeats the loop. The client's own unit test (about lines 785-794) pins this event order. Fix: see finding 5.

**VIEW-11.** LOW, read. Shell/App/Jarvis/AppModel.swift:734-738: workflowStarted resets the phone's viewer but does not tell the hub. While a workflow runs steps without a session (open, notify, wait), a device that watches or starts watching gets the previous run's steps and screen as if they were current. Fix: the feed inside resetViewer() from finding 4.

**VIEW-12.** LOW, run. core/jarvis-viewer/src/reducer.rs:683: scrolls and swipes outline whatever lies deepest under the START of the drag. A page scroll has no target, yet on all 109 real app trees something was outlined (26 times a text, 9 times a button). For drags on a given element, 973 of 1,951 outlines were not that element (for example 'scroll down': 388 of 451). The caption is right, only the outline is wrong. Fix: outline only when both ends of the drag hit the same listed control, otherwise none.

**VIEW-13.** LOW, read. Shell/Sources/JarvisKit/App/LiveRun.swift:126-132 and 199-205, and RunView.swift:322: same root as finding 7. With a stray "element" on open_app or open_url, the running step row reads `Open_app "Show on the map"` until the next progress arrives, and the element list highlights that untouched control. Fix: set `chosen` only for actions that take an element.

**VIEW-14.** LOW, run. core/jarvis-ffi/src/convert.rs:2865 (remote_screen_text): on the Home Screen and the Today view, devices with screen text get the widgets' names ("Calendar: Widget · Batteries: Widget · News: Widget · Maps: Widget") although ARCHITECTURE.md:272 says the remote progress text is built from home_view, where a widget has no label. Only the names went out in my run, never a widget's content. Fix: apply home_view there, together with finding 2.

## The findings in `viewer.md`

**VIEW-1. The Live view names and outlines a different control than the one Jarvis tapped (tab bars, menus and headers over a page)** confirmed, medium.

I found no guard, no viewer test with overlapping controls, and no mention in Known gaps. target_node (reducer.rs:1058) lets tree depth win over what is drawn on top. Its result feeds pointer_caption, the outline in live.rs:80 and LiveScreenView.swift, and the delta stream to devices.

I ran my own sweep in a scratch copy. For every listed element of every non-SpringBoard tree in ios26_probes, ios26_probes3 and safari_form, I fed the tap the real session sends to a Reducer. Result for 1,765 taps: 868 with the right name, 144 with another element's name, 753 without a name. Only 1,054 outlines match the tapped control.

Both of the reviewer's examples reproduce:
- p5c-contacts, tap (42,78) on "close": the caption is Tap “add”.
- p13g, tap (370,904) on the tab "Control": the caption is Tap “Tap row 14”.

This is display only. The tap itself is right, and the step list below the Live view names the right control. But the caption is all that a VoiceOver user on this view and a layout-only device get.

Fix: For Tap and LongPress in Reducer::add_step, use the core's hit test as proposed: compact_view(home_view(screen) or the screen), then control_at, else the smallest listed element containing the point, else target_node. Leave target_field on target_node.

Two corrections to the proposal:
1. control_at must get Some(&ScreenTree) including `bars`. session.rs:5481-5495 (action_target) passes None, and without the bars the smallest control at (42,78) is "Insert add birthday".
2. Do not use the START of a swipe. The core's drags often start outside their element: for 'scroll down' on an element only 69 of 451 starts lie inside it, and 125 starts lie on another listed control. Outline a swipe only when both ends hit the same listed control, otherwise draw no outline (the trail already shows the drag). Over 1,951 element drags this rule never outlined a wrong control.

I implemented the tap and long-press part in the scratch copy: 1,765 of 1,765 tap outlines are right. Every name is right (17 are cut at 40 characters), and the 13 taps still without a name are controls that have no label. In jarvis-viewer's own tests only tests/timeline.rs:141 changes (StaticText becomes Button). jarvis-ffi/tests/viewer.rs:58 and LiveViewModelTests.swift:140 hold the same expectation; I did not run those two.

**VIEW-2. Text of Home Screen widgets reaches the Live view and every watching device** confirmed, medium.

docs/ARCHITECTURE.md:272 names the Live view among the consumers of home_view(raw), but ingest_tree (reducer.rs:533) draws the raw tree. Only Session::ingest applies home_view, to its own copy.

Run with the real tree p15-springboard-02 through hub and paired client: a device that may only watch the layout held "THURSDAY, NOVEMBER 26", "THURSDAY", "26" and "No Events Today". The model's list for the same screen has 13 entries and none of these. On the Today view the viewer kept 63 labels, including news headlines and "iPhone 17 Pro Max, 100% Charged", while the model's list was empty. I found no viewer or remote test that uses a Home Screen with widgets.

Fix: As proposed: `let shown = jarvis_safety::home_view(&screen)` in ingest_tree (533) and ingest_text (571), draw the wireframe from it, take step targets from the same tree, and keep the raw screen in remember_screen for the digest check. In my scratch copy the widget texts are then gone, "Settings", the Dock and the app names stay, and the jarvis-viewer tests still pass (apart from the one expectation changed by finding 1).

Also apply home_view in remote_screen_text (jarvis-ffi/src/convert.rs:2865). Session::ingest further reduces edit mode, the App Library and folders (home_screen_mode), and the viewer does not. The app's own runner already sends those as a bare application node, so this only matters with another runner. One shared core function for "what may be shown of this look", used by Session::ingest, the Reducer and remote_screen_text, would stop the three from drifting apart again.

**VIEW-3. Jarvis's own screen (the task's exact words, full links) is streamed to devices that may only watch the layout** confirmed, medium.

Run with hub and watch-only client, with Progress{screen_hidden:true} fed right after the look: the device held "Text my sister that I am pregnant" and "Open https://example.com/reset?token=[r…". SessionDriver emits the look before the progress, and nothing in jarvis-viewer/src reads screen_hidden, so no guard can act.

It is not only the first look. After every approval or answer given in Jarvis, the next look can catch the run screen with its whole step list.

The expectation is inferred, not written for this permission. ARCHITECTURE.md:164 withholds Jarvis's own app from devices WITH screen text, and hub.rs:1301 says a remote device sees no more than the model's stub. A layout-only device has fewer rights but gets more.

Fix: As proposed: ReducerConfig and CoreViewerConfig get the app's own bundle ids (JarvisOwnBundles.ids(main:)), empty when the run drives the own app, and the shell passes them per run. ingest_tree and ingest_text keep no elements when the front app matches exactly (same rule as Session::is_agent_app, session.rs:3442). The raw screen stays in remember_screen. Build it together with the denied-app rule listed first under `missed`, because both need the same switch.

**VIEW-4. A run the owner has dismissed stays in the remote hub and is sent to a device that starts watching later** confirmed, medium.

Run in the core: a device paired 4 hours after the run held the label "Dr. Meyer oncology" and the caption Tap “Dr. Meyer oncology”. The hub's encoder is fed only by viewer_update, and dismissRun (AppModel.swift:642-650) replaces only the phone's local viewer. No other path clears it while remote control stays on.

The fix works in the core: after viewer_update with a fresh LiveView under another run number, the device and a further late device held no labels and no steps. By reading, it also works on the Swift side: LiveViewModel maps .reply to .ignored and still calls feedAndStream.

Fix: Put the feed into resetViewer() itself (AppModel.swift:654): after creating the new viewer, if remote.isOn, call remote.feedLiveView(viewer, .reply("")). This covers dismissRun, sessionStarted and workflowStarted with one line, instead of one call per place. Also call resetViewer() in dismissWorkflowRun() (941), which today resets nothing.

**VIEW-5. Stop, then Watch again within one round trip: the controller says "Stopped." while the phone keeps streaming** confirmed, low.

Run with the real hub and client: after stop and start back to back the client is watching, then the late ViewerEnded{Stopped} (client.rs:469-473) switches it off. The only event is Ended{Stopped}. The phone went on streaming: 3,250 more bytes in 5 updates, all dropped by the guard at client.rs:481. RemoteControllerModel also clears watchWanted, so it does not ask again. Another tap on Watch recovers it.

Fix: In RemoteClient::on_viewer ignore ViewerEnded{Stopped} when `self.viewer.watching || self.viewer.incompatible`. The first half is the reviewer's fix. The second half cures the related defect in `missed` (the update notice is overwritten). The client unit test around client.rs:785-794, which expects Ended{Stopped} after Incompatible, has to change with it.

**VIEW-6. The picture beside a question never outlines a notification banner on the Home Screen** confirmed, low.

Run with banner_springboard.txt: the model's list has the banner as element 1, frame (8, 58.7, 424 x 66). The raw compaction at approval.rs:188 has it as element 5, with "7:33 AM" as element 1. The frames differ, so the mark is Nothing and the sheet says "Jarvis could not mark the target; read the question."

It fails safe, since a wrong box is never drawn. It is limited to the banner: on a Home Screen with widgets, 11 of 11 app icons are outlined, also with a button added inside a widget. In addition, BannerGate in XCUITestPhoneRunner holds the event back while a banner is up.

Fix: As proposed: compact home_view(evaluated.screen) in element_mark and leave the digest check on the raw screen. In the scratch copy the banner is then outlined with its exact frame, the icons stay at 11 of 11, and the jarvis-viewer tests are unaffected.

**VIEW-7. The approval sheet can print the line of a control the question is not about** confirmed, low.

I ran the core half. {"action":"open_app","app":"Maps","element":2} asks "Open Maps. Jarvis has read Shop in this task…" with no target element, and open_url with a stray element does the same.

The Swift half I read, not ran. LiveRun.swift:126-132 stores json["element"] as `chosen` for any action. OwnerSheets.swift:39-43 then looks it up without looking at the request, and lines 92-97 print it.

It needs a model server that ignores the schema the app sends (additionalProperties: false). The question itself is right, but a second, unrelated control is printed below it.

Fix: Compare the two indexes instead of only requiring one: `guard let index = request.target?.element, index == model.live.chosen, let element = …`. This also covers a tap_point reply with a stray element, where the core names the control under the point itself.

At the root, set `chosen` in LiveRun.swift only for actions that take an element (tap, long_press, type, clear, scroll, swipe). That also cures the related step-row defect in `missed`. Moving the line into a JarvisKit function with a test, as the reviewer suggests, is right.
