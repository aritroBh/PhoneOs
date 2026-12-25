# The first hour with a new phone: second wave, 2026-12-24

One reviewer attacked what landed on 24 December in this area, across the borders of the single crates and screens; a second reader ran or traced every finding, tried to refute it and added what was missed. The line numbers are of the state of about 21:00 UTC. Where the second reader corrects a fix, the correction counts.

| Id | Severity | Finding | State |
|---|---|---|---|
| HOUR-1 | medium | iOS asks an owner who uses a model server for the local network with a text that says it is only for Remote control, and after a no Jarvis reports "this phone has no network" | fixed in `13e319ef`, without the second try: Setup looks again every two seconds, and "Try it" is a button |
| HOUR-2 | medium | When iOS does not allow UI automation, the guide, the script and the app never name the switch or the missed passcode, and send the owner round in a circle | fixed in the script (it recognises the refusal and asks for the passcode before both kinds of start) and in the guide; the app's pages: fixed in `13e319ef` |
| HOUR-3 | medium | After "Don't Allow" for notifications, a question that comes up while another app is in front is announced nowhere, and the only line about it speaks of unlocking | fixed in `13e319ef` |
| HOUR-4 | medium | Way A never says how the project gets onto the Mac, and it announces two stops where a new Mac has at least four | fixed in `d4c74fb` and `8c294bb` |
| HOUR-5 | medium | Newest tree only: the app's pages for a runner that closes again and for the weekly renewal know only a Mac and SideStore, so an owner who installed from a PC with iloader is told nothing he can do | fixed in `5cd25bf` |
| HOUR-6 | low | "Wait for Wi-Fi" waits for nothing: the download is not remembered, and at home there is still no model | fixed in `0a8a0b53` (the same as LLM-5) |
| HOUR-7 | low | The command that the guide and the app name for a runner that closes again does not run as written | fixed in `13e319ef` |
| HOUR-8 | low | The report the owner is asked to send says that the runner was not built, right after the script built and installed it | fixed in `d4c74fb`, with a test since |
| HOUR-9 | medium | In the newest app an owner who refused the local network can start no task with his model server, and Setup shows the line Local network as ready | fixed in `13e319ef` |
| HOUR-10 | low | A paused model download also stays paused for good after "Wait for Wi-Fi" | fixed in `0a8a0b53` (the same as LLM-5) |
| HOUR-11 | low | After a refused local network both screens of Remote control name the wrong cause | in progress: remote control |
| HOUR-12 | low | The commands on the app's new Setup pages do not run where the new guide leaves the owner | fixed in `5cd25bf` |

## HOUR-1. iOS asks an owner who uses a model server for the local network with a text that says it is only for Remote control, and after a no Jarvis reports "this phone has no network"

`Shell/project.yml:92`, medium

**Scenario.** 1. Fresh installation, the runner is connected. README.md:17 says that Jarvis needs a model server until the phone's own model is there; a Mac at 192.168.1.20 serves one on port 8080.
2. Control > On-device model > Advanced: a server on your network; Address of the model: http://192.168.1.20:8080; Use this server; Try it.
3. iOS shows its question about the local network with Jarvis's text: "Jarvis uses your local network only for Remote control: to listen for your paired devices when you turn it on, and to find and control another iPhone running Jarvis when you open Control another phone."
4. (a) The owner never turned Remote control on and taps Don't Allow. (b) Or he taps Allow, but iOS has already refused the request that raised the question.

**What happens.** Under Try it: "model server unreachable: this phone has no network", although Wi-Fi works. Apps, Model tile: "The model does not answer at http://192.168.1.20:8080 (this phone has no network)." A task ends after three calls without a pause: "The language model did not answer: model server unreachable: this phone has no network". Nothing names Settings > Privacy & Security > Local Network, and iOS does not ask a second time, so after (a) the owner looks for a network fault that does not exist. What iOS shows him is also untrue: the app uses the local network for the model server too.

**What should happen.** iOS's question names the model server. A refused local network is reported as that, with the place of the switch. The first request waits for the owner's answer or is sent again.

**Proposed fix.** 1. Shell/project.yml:92, for example: "Jarvis uses your local network to reach a model server you entered, and for Remote control: your paired devices, and another iPhone running Jarvis."
2. Shell/Sources/JarvisKit/Support/HTTPTransport.swift:212: for .notConnectedToInternet at a local address (private or link-local IP as in PeerAddressPolicy, .local, a name without a dot) say "iOS does not let Jarvis into your local network, or this phone is offline: Settings > Privacy & Security > Local Network".
3. HTTPTransport.swift:56-62: send such a request once more after about two seconds, or set waitsForConnectivity as Apple advises (a refusal then ends as a timeout, so line 210 needs the same hint).

**Test.** Swift, @testable import JarvisKit: #expect(URLSessionTransport.words(for: URLError(.notConnectedToInternet), at: "192.168.1.20:8080").contains("Local Network")). Today it is "this phone has no network". And a check that NSLocalNetworkUsageDescription in Shell/project.yml names the model server.

**Trace.** project.yml:92 is the only text for this question. Try it: ModelView.swift:250-278 (address, Use this server) and :119 -> AppModel+OnDeviceModel.swift:234-250 -> PhoneModels.swift:241-263 -> OpenAICompatibleModel.swift:213-220 -> HTTPTransport.swift:56-62 (ephemeral session, waitsForConnectivity not set), :195-198, :212 -> ModelError.swift:24. At every launch and under Check again: JarvisApp.swift:107 -> AppModel.swift:1416-1433 -> AppModel+OnDeviceModel.swift:120-123 -> JarvisCoordinator.swift:596-612. In a task: SessionDriver.swift:376-391 -> core/jarvis-agent/src/session.rs:1254-1272 (MAX_MODEL_RETRIES = 2, line 234) -> OutcomeText.swift:27.
iOS: Apple TN3179: "If the system presents a local network alert in response to one of your local network operations, it may deny the operation immediately, before the user has responded to the alert." Apple WWDC20 session 10110: "Until permission is granted, all local network communication is blocked"; "if your URLSession tasks use the local network, make sure to set the waitsForConnectivity property, so your task will complete once permission is granted"; the text has to indicate "exactly what feature is being enabled". Developers report that the refusal arrives as NSURLErrorDomain -1009 with "unsatisfied (Local network prohibited)" (developer.apple.com/forums/thread/771835, 788044; read as search summaries only).
No guard: NSAllowsLocalNetworking (project.yml:87) concerns only http. The project knows that iOS asks here (Readiness/ModelCheck.swift:24-26), and docs/PHONE-TEST.md Q21 looks only at 127.0.0.1. rg finds no test for these words. In the newest tree (81ede76) both places are unchanged; its Setup adds "Check its address" and, for Local network, "Not needed while Remote control is off." Settled by reading; the simulator does not have this permission and no phone was used.

**Second reader: confirmed, medium.** Traced to the end; nothing stops it.
- The question: Shell/project.yml:92 is the only text iOS can show, and it says "only for Remote control". Lines 84-85 of the same file say that plain http is allowed for "a model server on the local network".
- The way: ModelView.swift:250-278 (address, Use this server) -> OpenAICompatibleModel.swift:213-220 -> HTTPTransport.swift:55-63 (session without waitsForConnectivity) -> words(for:at:), line 212.
- Run as a Swift test on the frozen copy: the error iOS gives (NSURLErrorDomain -1009) becomes "The model does not answer at http://192.168.1.20:8080 (this phone has no network)." No test in the project covers these words.
- iOS side: Apple's note TN3179 says that iOS "may deny the operation immediately, before the user has responded to the alert", that the answer is remembered, and that it is changed in Settings > Privacy & Security > Local Network. That a refusal arrives as -1009 "Local network prohibited" comes from Apple's developer forums and was not measured on our phone.
- In the frozen copy a server is the only way to a model (README.md:13).
The text and the transport are unchanged in the newest shared state (da92728).

**Second reader on the fix.** 1. Shell/project.yml:92: "Jarvis uses your local network to reach a model server you entered, and for Remote control: your paired devices, and another iPhone running Jarvis."
2. HTTPTransport.swift:212: for .notConnectedToInternet at a local address (private or link-local IP as in PeerAddressPolicy, .local, a name without a dot) name both causes and the switch: "iOS does not let Jarvis into your local network, or this phone is offline: Settings > Privacy & Security > Local Network".
3. Send such a request once more after about two seconds.
Correction to the proposal: waitsForConnectivity alone is not enough. The probe gives up after 3 s (JarvisCoordinator.swift:579), while the owner is still reading iOS's question, and a refusal would then read "no answer in time". An exact answer is possible with an NWConnection to the same host and port: in state .waiting, currentPath?.unsatisfiedReason == .localNetworkDenied.
4. In the newest app these words never reach Setup and Ask: see the first item under missed. Tests as proposed.

## HOUR-2. When iOS does not allow UI automation, the guide, the script and the app never name the switch or the missed passcode, and send the owner round in a circle

`docs/INSTALL.md:42`, medium

**Scenario.** 1. Way A as written; Developer Mode and Trust are done.
2. One of these holds: Settings > Developer > Enable UI Automation is off; iPhone Mirroring is open on the Mac and takes the passcode question; the owner does not see the passcode question for a minute because the phone lies beside the Mac.
3. Shell/scripts/install-on-iphone.sh starts the runner, and iOS ends the start.
4. He looks up "The runner closes again" in the guide's table (line 69) and runs --start --through-xcode.

**What happens.** The script says: "The runner closed again before it could open Jarvis. Some versions of iOS and Xcode do that to a runner started this way." It goes on through Xcode and stops with "Timed out while enabling automation mode." and "This one is not in the script's list. Look the message up in docs/INSTALL.md", where it does not stand. Line 69 blames missing developer files and sends him to --through-xcode, which ends the same way. The app says the same ("if it closes again because the iPhone was restarted"). No place names the switch or iPhone Mirroring.

**What should happen.** The switch and iPhone Mirroring are named before the first start, and the script recognises the message and names the three causes.

**Proposed fix.** docs/INSTALL.md after line 25: "UI Automation: Settings > Developer > Enable UI Automation on. Close iPhone Mirroring on the Mac: it takes the passcode question." Name both first in line 69. Shell/scripts/install-on-iphone.sh, explain() (253-295): one more pattern, 'Timed out while enabling automation mode|Not authorized for performing UI testing actions', with these steps and the passcode; the same hint in line 475. One sentence in RunnerReadiness.swift:51 (newest tree also: SetupGuide.runner).

**Test.** Shell/scripts/tests/test_install_on_iphone.py: processes=[[], [[70, RUNNER]], [], [], [], []], fail={"test-without-building": 'Testing failed: ... Failed to initialize for UI testing: ... "Timed out while enabling automation mode."'}, run --start and expect "Enable UI Automation" and "passcode" in what it says. And a check that docs/INSTALL.md holds "Enable UI Automation".

**Trace.** Run on the project's fake Mac with exactly that scenario ((scratch copy), stops 8 and 9 in first_hour.log), exit 1: "The runner closed again before it could open Jarvis. Some versions of iOS and Xcode do that to a runner started this way. / Starting the runner as a test run by Xcode. ... / Stopped: The runner stopped. ... \"Timed out while enabling automation mode.\" ... What to do: This one is not in the script's list. Look the message up in docs/INSTALL.md, or send the log and the output of Shell/scripts/device-facts.sh."
Code: install-on-iphone.sh:474-477 (text and fallback), 253-295 (no pattern), 296-299 (last resort); INSTALL.md:25, 42, 69; RunnerReadiness.swift:50-51. rg for "UI Automation" and "Mirroring" over docs/INSTALL.md, Shell/scripts, Shell/Sources and Shell/App finds nothing for the owner.
Sources: docs/research/iphone/runner-alone.md:7 (the runner needs the switch), :33 ("Add to INSTALL.md: switch on Settings > Developer > Enable UI Automation, and close iPhone Mirroring on the Mac before the first start."), :114 ("Jarvis's install guide does not mention the switch."), :117 (an unanswered passcode ends after about a minute with this very text); Appium's device setup page: "UI Automation must be enabled: Settings -> Developer -> Turn Enable UI Automation ON". The known INST-10 lists five other messages, not this one.
Not known: whether the switch is off by default on iOS 27, and the exact message when it is off. The passcode case and its message are documented.

**Second reader: confirmed, medium.** Run on the fake Mac with the frozen script and with the shared one (8cef11c), with the documented message "Timed out while enabling automation mode."
- Both say "The runner closed again before it could open Jarvis. Some versions of iOS and Xcode do that to a runner started this way.", start it through Xcode, and stop with "This one is not in the script's list". --start --through-xcode ends the same way.
- Code: install-on-iphone.sh:253-299 (no pattern for it), 474-477.
- Also found: start_through_xcode (432-440) never says that the iPhone asks for the passcode. With --through-xcode line 449 returns before the sentence in line 458. So the owner who missed the question once is not told that it comes a second time.
- App: RunnerReadiness.swift:51 blames only a restart.
The project's own research asks for this (docs/research/iphone/runner-alone.md:33, 114, 117). Newest shared state (da92728): the guide names the switch and iPhone Mirroring in the row "The runner stays in front", and the app's text for "Stopped by iOS" names the switch. Still open: the script, the guide's row "The runner closes again" ("way B: no remedy yet"), the app's text for "Not running", and SetupGuide.runner.
Not known: whether the switch is off by default on iOS 27, and what iOS says when it is off. The passcode case and its message are documented.

**Second reader on the fix.** 1. install-on-iphone.sh, explain(): one more pattern, 'Timed out while enabling automation mode|Not authorized for performing UI testing actions', with three steps: when the iPhone asks for the passcode, enter it within a minute; Settings > Developer > Enable UI Automation on; close iPhone Mirroring on the Mac, because it takes the question.
2. The passcode sentence also in start_through_xcode, and the same hint where the script says "closed again" (frozen line 475, shared line 585).
3. Guide, row "The runner closes again": name the passcode and the switch first, for both ways. The same sentence in RunnerReadiness ("Not running") and in SetupGuide.runner, "If it opens and closes again".
4. Test as proposed, plus one that --start --through-xcode mentions the passcode.

## HOUR-3. After "Don't Allow" for notifications, a question that comes up while another app is in front is announced nowhere, and the only line about it speaks of unlocking

`Shell/Sources/JarvisKit/App/NotificationAccess.swift:15`, medium

**Scenario.** 1. The first task, "Turn on Dark Mode", is typed on Ask. iOS asks about notifications; the owner taps Don't Allow.
2. "Let Jarvis act in Settings?" comes up in Jarvis; he approves.
3. Jarvis opens Settings, Display & Brightness; Settings is now in front. The core asks its second question: Turn on "Dark Mode" in Settings, screen "Display & Brightness". (With "Text my mother that I am late" it is the question for Send, with Messages in front.)

**What happens.** The question waits in Jarvis behind Settings and nothing says so: no notification is posted, and iOS drops what Jarvis tells its Live Activity from behind. Settings stands still. After 600 s the silence counts as a no and the task ends without Dark Mode. The one line about it stands only in Control: "Notifications are off for Jarvis, so it cannot tell you when it needs an unlock." An owner who does not lock his phone concludes that he misses nothing. iOS never asks again.

**What should happen.** The line says that questions go unseen too and where to change it, and it stands where a task is started.

**Proposed fix.** NotificationAccess.swift:15, for example: "Notifications are off for Jarvis. When it has a question or needs an unlock behind another app, nothing tells you: open Jarvis to look, or allow them in Settings > Notifications > Jarvis." Show the same line on Ask (AskView.swift, beside the rules problem, lines 63-81) while access is denied.

**Test.** Shell/Tests/JarvisKitTests/TransportAndIntentTests.swift:311 pins today's text. It should require the word "question": #expect(NotificationAccess.denied.warning?.contains("question") == true).

**Trace.** Asked at the first task: AppModel.swift:500-503, 626-630, 1335-1342. Two questions in both tasks: core/jarvis-sim/tests/fixtures/eval_questions.txt:5-8. The second one behind another app: BackgroundRunning.swift:139-147 posts .needsYourOK (OwnerNotices.swift:18) -> BackgroundAdapters.swift:178-180 "guard await NotificationPermission.current() == .allowed else { return }". Live Activity: docs/ARCHITECTURE.md:769 ("nothing depends on it") and docs/research/iphone/live-activity-free.md:15 (67 of 67 updates refused). The end: DriverConfiguration.swift:74 (600 s), SessionDriver.swift:463-479 (no decision is a decline). Where the line shows: NotificationAccess.swift:18 (only when denied) and ControlView.swift:34, its only use. ARCHITECTURE.md:767 names the notification as the way questions reach the owner. That the result then says the owner declined is the known APP-14 and not part of this. In the newest tree (81ede76) the text is unchanged; its Setup page names the purpose rightly, but a task starts without a word.

**Second reader: confirmed, medium.** Traced.
- iOS asks at the first task (AppModel.swift:503, 630, 647 -> 1335).
- A question behind another app goes out only as the notification .needsYourOK (BackgroundRunning.swift:146), and SystemNotices.post returns without permission (BackgroundAdapters.swift:180). Nothing brings Jarvis to the front for a question, and iOS drops Live Activity updates sent from behind (live-activity-free.md:15).
- After 600 s (DriverConfiguration.swift:74) the silence counts as a no (SessionDriver.swift:463-480). Both first tasks have a second question behind another app (eval_questions.txt).
- Run as a test: the only line is "Notifications are off for Jarvis, so it cannot tell you when it needs an unlock." It stands only in Control (ControlView.swift:34).
What softens it: opening Jarvis shows the question, and the silence does nothing that nobody asked for. It stays medium because every task with a second question ends without a result for an owner who tapped Don't Allow, and the app's one explanation points elsewhere.
Unchanged in the newest shared state. There the Setup page names the purpose rightly, but the card on Ask (SetupService.notice, SetupService.swift:73) shows only missing required things, the renewal, or an unfinished setup, never refused notifications.

**Second reader on the fix.** NotificationAccess.swift:15 as proposed: "Notifications are off for Jarvis. When it has a question or needs an unlock behind another app, nothing tells you: open Jarvis to look, or allow them in Settings > Notifications > Jarvis."
The same line on Ask while they are refused. In the newest app put it into SetupService.notice, as one more kind after "missing", with the button Open Settings, instead of a separate line in AskView.
TransportAndIntentTests.swift:311 pins today's text and has to require the word "question".

## HOUR-4. Way A never says how the project gets onto the Mac, and it announces two stops where a new Mac has at least four

`docs/INSTALL.md:17`, medium

**Scenario.** 1. Somebody who does not program reads docs/INSTALL.md on GitHub. "What you need" (line 11) lists a Mac with Xcode and a cable; Xcode and the Apple ID are set up as in step 1, the iPhone is connected as in step 2.
2. Step 3 says: "In Terminal, in the folder of this repository: Shell/scripts/install-on-iphone.sh".

**What happens.** He has no such folder. Neither this page nor README.md says how to get it (Code > Download ZIP, or git clone) or how to go into a folder in Terminal, so he is stuck before the first command. With the folder the script stops for Xcode's first start and its iOS platform, for xcodegen (which needs Homebrew) and for Rust; then again for two Rust targets; only then come the two announced stops, Developer Mode and Trust, and one more when Xcode has not recorded a team. Homebrew, xcodegen and Rust are not on the list of what he needs.

**What should happen.** "What you need" names everything, one step brings the folder onto the Mac, and the number of stops is right.

**Proposed fix.** docs/INSTALL.md:11: add Homebrew (brew.sh), xcodegen and Rust, "the script gives the commands". Before step 3: "On the project's GitHub page: Code > Download ZIP, unpack it. In Terminal type cd and a space, drag the folder into the window, press Return." Line 23: "The first time, expect several stops: missing tools, the Rust targets, and these two".

**Test.** A check beside Shell/scripts/tests/test_install_on_iphone.py: every tool that check_mac() can miss (xcodegen, Homebrew, Rust) is named above "Way A" in docs/INSTALL.md, and the page says how to get the folder.

**Trace.** Walk of a new owner on the project's fake Mac, (scratch copy) Stop 1: "this Mac is not ready. Missing: - Xcode's first start (licence and components) ... - Xcode's iOS platform ... - xcodegen (Homebrew, from https://brew.sh, installs it) ... - Rust". Stop 2, after installing these: "- the Rust target aarch64-apple-ios ... - the Rust target aarch64-apple-ios-sim". Stop 5: Developer Mode. Stop 6, only when Xcode has recorded no team: "Xcode has not signed anything on this Mac yet, so it is not known who signs." Code: install-on-iphone.sh:113-143 and 212-229. rg for "git clone", "Download ZIP", "Homebrew", "xcodegen" and "rustup" over README.md, docs/INSTALL.md, docs/PHONE-TEST.md and docs/spikes finds nothing. The script itself names each missing tool with its command, so the second half alone would be low.

**Second reader: confirmed, medium.** Confirmed for the frozen copy: docs/INSTALL.md:11 and 17-25, and the walk repeated on the fake Mac stops for the missing tools, the Rust targets, Developer Mode and the team.
Already fixed on the shared branch by d4c74fb: the guide has a git clone command and a path that can be pasted anywhere, "expect four stops", and the script fetches the Rust targets and xcodegen itself.
A further stop of the newer trees is closed too: cmake was missing and named nowhere. I reproduced that on 81ede76 and 8cef11c ("cmake not found ... This one is not in the script's list"). 8c294bb fetches it, and on the fake Mac the script no longer stops there. Nothing is left to build here.

**Second reader on the fix.** Take the shared branch's guide, not the proposed text. "Code > Download ZIP" would not work: GitHub's default branch is main, and main holds nothing but README.md (git ls-remote --symref origin HEAD; git ls-tree origin/main). The ZIP would contain no script.
The same fact matters after the merge: the guide's command names the branch claude/eloquent-cray-rbcrsg, and git clone -b fails once that branch is deleted. Take "-b ..." out of docs/INSTALL.md when it is merged.

## HOUR-5. Newest tree only: the app's pages for a runner that closes again and for the weekly renewal know only a Mac and SideStore, so an owner who installed from a PC with iloader is told nothing he can do

`Shell/Sources/JarvisKit/Readiness/SetupGuide.swift:60`, medium

**Scenario.** This file came with 79bf01a and 289b013; it is in /home/user/PhoneOs (81ede76), not in the frozen copy.
1. The owner has a Windows PC and no Mac and installs by the guide's way B: both .ipa files with iloader (docs/INSTALL.md:28-34).
2. First run, page "Get the runner going", or any time after a restart of the iPhone: the runner opens and closes at once because the developer disk image is missing.
3. On day 5 Ask shows "Jarvis stops on Thursday at 18:40 unless you renew it." with the button "How to renew it".

**What happens.** In step 2 the page says: "If it opens and closes again: Connect this iPhone to your Mac and unlock it. On the Mac, in the folder of Jarvis, run this command. Shell/scripts/install-on-iphone.sh --start". In step 3 the page "Renew Jarvis" has the parts "From your Mac" and "With SideStore" (without a word that the released SideStore refuses the runner). "If Jarvis and the runner are from different versions" also knows only the Mac. Nothing names iloader or the disk image, so he concludes that he needs a Mac.

**What should happen.** Both pages also carry way B's steps, as the file's own comment promises ("The steps are those of docs/INSTALL.md").

**Proposed fix.** SetupGuide.swift, runner (after line 64): a part "If it opens and closes again and you have no Mac": connect the iPhone to a computer that has pymobiledevice3, run the command pymobiledevice3 mounter auto-mount, open the runner again. installation (after lines 93 and 102): a part "From any computer with iloader": connect the iPhone, install Jarvis-unsigned.ipa and then JarvisRunner-unsigned.ipa again. In the SideStore part: only the Nightly build takes the runner.

**Test.** SetupTextsTests: the texts of SetupGuide.installation contain "iloader", and those of SetupGuide.runner contain the command "pymobiledevice3 mounter auto-mount" (both fail today).

**Trace.** docs/INSTALL.md:53 (way B: "install both files again with iloader"), :60 (way B: pymobiledevice3 mounter auto-mount), :36 (SideStore 0.7.0 refuses the runner). App: RunnerCheck.swift:39-44 -> .page(.runner) -> SetupGuide.swift:49-70, shown in the first run by FirstRunView.swift:126; Installation.swift:38-44 -> .page(.installation) -> SetupGuide.swift:85-110; RunnerCheck.swift:48-49 -> the same page, lines 99-102. rg for "iloader" and "pymobiledevice3" over the Swift files that hold the app's texts finds nothing. SetupTextsTests checks only passcodes, protections and one action per line. The older text (RunnerReadiness.swift:51) still has the half sentence for owners without a Mac; the new pages dropped it.

**Second reader: confirmed, medium.** Read in 81ede76 and again in the newest shared state (da92728), where it is still open.
- SetupGuide.swift:60-64: "Connect this iPhone to your Mac" and Shell/scripts/install-on-iphone.sh --start.
- 92-101 (89-98 in 81ede76): only "From your Mac" and "With SideStore".
- 102-105 (99-102): for different versions again only the Mac.
- RunnerCheck.state, Installation.state ("How to renew it") and the first run lead there. git grep finds neither iloader nor pymobiledevice3 in Shell/Sources/JarvisKit/Readiness.
What softens it: the guide has the steps for way B, and Apps > Runner and model still has the half sentence for owners without a Mac. But the guide now says that Jarvis leads through the rest, and the reminder before the seventh day points to this page.

**Second reader on the fix.** As proposed:
- runner: a part "If you have no Mac": connect and unlock the iPhone, on any computer run pymobiledevice3 mounter auto-mount, open the runner again.
- installation: a part "From any computer with iloader": install Jarvis-unsigned.ipa, then JarvisRunner-unsigned.ipa, open the runner. The same for "different versions".
- SideStore: say that the released version refuses the runner.
Tests in SetupTextsTests as proposed.

## HOUR-6. "Wait for Wi-Fi" waits for nothing: the download is not remembered, and at home there is still no model

`Shell/App/Jarvis/Views/ModelView.swift:46`, low

**Scenario.** 1. On mobile data the owner opens Control > On-device model and taps Download on the first model.
2. "Use mobile data?" comes up; he taps "Wait for Wi-Fi".
3. He comes home, the iPhone joins the Wi-Fi, and the next day he opens Jarvis to start his first task.

**What happens.** The card says "Not installed" the whole time. Nothing was noted and nothing starts on Wi-Fi; a task is refused because no model is installed. The app does have a real waiting state ("Downloading ... Waiting for Wi-Fi"), but only for a download that had already begun.

**What should happen.** The download waits for the Wi-Fi, as the button says, or the button says what it does.

**Proposed fix.** Smallest: ModelView.swift:46 Button("Not now", role: .cancel) {}, with ModelUITests.swift:111. Or keep the words and let ModelLibrary.download (line 383) record the download with mayUseLimitedNetwork = false when the owner taps the button; networkChanged (481-488) then starts it by itself.

**Test.** ModelUITests.testMobileDataIsAskedForWithTheSize (105-118): after "Wait for Wi-Fi" expect "Waiting for Wi-Fi" on the card. Today line 112 pins "Not installed".

**Trace.** ModelView.swift:40-49: the button's action is empty. AppModel+OnDeviceModel.swift:164-177: .asksForMobileData only fills the question. ModelLibrary.swift:383 returns .asksForMobileData before index.downloads[id] is written at 392; networkChanged at 481-488 goes only through index.downloads. The real waiting state: ModelView.swift:317, 325-327, 421-422. ModelLibraryTests.swift:279-290 ("mobile data: nothing starts") shows that nothing is recorded. The same lines stand in the newest tree.

**Second reader: confirmed, low.** Run as a Swift test on the frozen copy: on mobile data download() answers .asksForMobileData; after the change to Wi-Fi no piece was asked for and the state is .notInstalled. In the same run a download that had begun does go on by itself, so only this button is empty.
Code: ModelView.swift:46 (action {}), ModelLibrary.swift:383 returns before the download is written down (392), networkChanged (481-488) goes only through downloads that are written down. ModelUITests.swift:111-112 pins "Not installed". Unchanged in the newest shared state.

**Second reader on the fix.** Smallest: the button says "Not now" (with ModelUITests.swift:111).
Or make it true: the button records the download with mayUseLimitedNetwork = false and also paused = false, and hands over its pieces, so that the card says "Waiting for Wi-Fi" and networkChanged starts it. paused = false matters: see the paused download under missed.

## HOUR-7. The command that the guide and the app name for a runner that closes again does not run as written

`docs/INSTALL.md:69`, low

**Scenario.** 1. The runner closes again after a restart. The owner reads the table in the guide, or the help text under Apps > Connections.
2. In Terminal, in the folder of the repository, he types what stands there: install-on-iphone.sh --start --through-xcode (guide) or install-on-iphone.sh --start (app).

**What happens.** "install-on-iphone.sh: command not found". Shell/scripts/ is missing in front; everywhere else in the guide it is there.

**What should happen.** Both places name the command as it can be pasted: Shell/scripts/install-on-iphone.sh ...

**Proposed fix.** Put Shell/scripts/ in front in docs/INSTALL.md:69 and in Shell/Sources/JarvisKit/Runner/JarvisRunner/RunnerReadiness.swift:51.

**Test.** RunnerHostTests.swift:496: expect "Shell/scripts/install-on-iphone.sh --start" instead of "install-on-iphone.sh --start". And a check that every install-on-iphone.sh in a command of docs/INSTALL.md begins with Shell/scripts/.

**Trace.** Run with the fake Mac's tools ((scratch copy)): "/bin/bash: line 1: install-on-iphone.sh: command not found", exit 127. rg over docs/INSTALL.md: lines 20, 52 and 59 have the path, line 69 does not. The app shows RunnerReadiness.explanation in AppsView.swift:67-72 for "Not started yet" and "Not running". Both places are unchanged in the newest tree.

**Second reader: confirmed, low.** Run with the fake Mac's tools: "install-on-iphone.sh: command not found", exit 127. Places: docs/INSTALL.md:69 and RunnerReadiness.swift:51, shown by AppsView.swift:68 for "Not started yet" and "Not running"; RunnerHostTests.swift:496 pins it.
Newest shared state: the guide's row is fixed, the app's text (RunnerReadiness.swift:55) and its test (RunnerHostTests.swift:621) are not.

**Second reader on the fix.** In RunnerReadiness name the path that the new guide uses and that runs from any folder: ~/PhoneOs/Shell/scripts/install-on-iphone.sh --start, with RunnerHostTests to match. The proposed Shell/scripts/ alone runs only inside the project's folder, and the new guide never sends the owner there. The new Setup pages have the same fault: see missed.

## HOUR-8. The report the owner is asked to send says that the runner was not built, right after the script built and installed it

`Shell/scripts/device-facts.sh:21`, low

**Scenario.** 1. Shell/scripts/install-on-iphone.sh has built, signed and installed both apps; then the start of the runner fails.
2. The script and docs/INSTALL.md:74 ask for the output of Shell/scripts/device-facts.sh; the owner runs it as written.

**What happens.** Under "the built runner" it prints "not built: .../Shell/build/DerivedData-device/Build/Products/Release-iphoneos/JarvisRunner-Runner.app", and nothing under what the runner links against. The two parts that would show why a runner does not start are missing, and whoever reads the report is told a wrong cause.

**What should happen.** It describes the runner that install-on-iphone.sh built.

**Proposed fix.** device-facts.sh:21: without an argument take $shell/build/iphone/DerivedData/Build/Products/Release-iphoneos when it exists, otherwise today's folder (CI uses that one). Lines 10-11 with it.

**Test.** In test_install_on_iphone.py: after a whole installation run device-facts.sh without arguments and expect no "not built:".

**Trace.** Run on the project's fake Mac ((scratch copy)): the runner that the script built and installed is there (True), and device-facts.sh prints "== the built runner == not built: ~/repo/Shell/build/DerivedData-device/Build/Products/Release-iphoneos/JarvisRunner-Runner.app". Code: device-facts.sh:21 (default), 91-101; install-on-iphone.sh builds in Shell/build/iphone/DerivedData. It asks for this report in line 299, docs/INSTALL.md in line 74. Unchanged in the newest tree.

**Second reader: confirmed, low.** Run on the fake Mac: after a whole installation the runner is in Shell/build/iphone/DerivedData, and device-facts.sh without an argument prints "not built: .../Shell/build/DerivedData-device/..." (device-facts.sh:21; install-on-iphone.sh:27 builds elsewhere; the report is asked for in line 299 and in INSTALL.md:74).
Already fixed on the shared branch by d4c74fb: it looks in iphone/DerivedData first, then in DerivedData-device. The same run with that script no longer prints "not built:".

**Second reader on the fix.** Nothing left to do on the shared branch. For the frozen copy: the change of d4c74fb in device-facts.sh. The proposed test (a whole installation, then device-facts.sh without arguments, expect no "not built:") is worth adding if it is not there.

# Found by the second reader

## HOUR-9. In the newest app an owner who refused the local network can start no task with his model server, and Setup shows the line Local network as ready

medium

Newest shared state (da92728), read, not run: Shell/App/Jarvis/AppModel+Setup.swift:120-122 and 149-152, Shell/Sources/JarvisKit/Readiness/ModelCheck.swift:101, PhoneChecks.swift:181 and 194 (the same in 81ede76).

Scenario: 1. The model is a server at http://192.168.1.20:8080. 2. Setup > Model > Look for it. iOS asks with the text that says "only for Remote control"; the owner taps Don't Allow. 3. He starts a task.

What happens: the model is required for every task, so none starts: "Your task did not start. The model you connected does not answer." with the button "Check its address". The address is right. Setup's line Local network says Ready, "Not needed while Remote control is off.", and its purpose names only paired devices. Nothing names the permission, and iOS does not ask again.

The fix proposed for the first finding does not reach this: lookAtModel() turns every reason into .connectedSilent, so the words of HTTPTransport are never shown here.

Fix: a state of its own in ModelReadiness, for example "iOS does not let Jarvis into your local network." with the action Open Settings, when the server's address is local and the refusal is recognised (NWConnection, unsatisfiedReason == .localNetworkDenied) or the error is -1009. LocalNetworkCheck also counts a model server outside this phone as use, and its purpose names it. Tests: ModelCheck.state of the new state; LocalNetworkCheck with a server and Remote control off is not "Not needed".

## HOUR-10. A paused model download also stays paused for good after "Wait for Wi-Fi"

low

Shell/App/Jarvis/Views/ModelView.swift:46, Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:383 and 481-488 (frozen copy; the same in the newest shared state).

Scenario: 1. A download is paused with part of the file there. 2. On mobile data the owner taps Continue; "Use mobile data?" comes up. 3. He taps "Wait for Wi-Fi" and comes home.

What happens, run as a Swift test: the state stays .paused(1000 of 3500), and no piece is asked for when the Wi-Fi is there. networkChanged leaves out paused downloads, and download() returns the question before it sets paused = false. In the newest app "Go on with the download" in Setup ends in the same question.

Fix: together with the finding about this button. If the words stay, the button has to write paused = false and mayUseLimitedNetwork = false for a known download as well. Recording only new downloads would leave this case broken. With "Not now" as the label both cases are gone. Test: pause, network .limited, the button, network .open, expect the missing pieces to be asked for.

## HOUR-11. After a refused local network both screens of Remote control name the wrong cause

low

Frozen copy: Shell/App/Jarvis/Platform/RemoteAdapters.swift:204-205 with Views/RemoteControlView.swift:131; Platform/RemoteControllerAdapters.swift:92-95 and 151-170. Newest shared state: Shell/App/RemoteNetwork/NetworkRemoteTransport.swift:213-214, NetworkRemoteDialer.swift:163, Shell/App/Jarvis/Platform/RemotePhoneBrowser.swift:18-30.

Scenario: the owner tapped Don't Allow, perhaps already at the model server's question, and later turns Remote control on or opens Control another phone.

What happens: on the phone to be controlled "Devices cannot connect: waiting for the network (-65570: PolicyDenied)", although Wi-Fi works. On the other one the list "On this Wi-Fi" stays away without a word, because the browser has no stateUpdateHandler, and a typed address ends as "The phone could not be reached: no answer within ... s", because .waiting is ignored. Neither names Settings > Privacy & Security > Local Network. Only the newest Setup line does it right for the listener.

Read, not run. Apple's TN3179 describes these states for NWBrowser and NWConnection; what the listener gets after a no has not been seen on a phone (docs/ARCHITECTURE.md:873 says so).

Fix: one function that recognises the refusal (.dns with kDNSServiceErr_PolicyDenied; currentPath?.unsatisfiedReason == .localNetworkDenied) and gives one sentence with the place of the switch. Use it in the listener's .waiting, in the browser's new stateUpdateHandler, and when the dial's time is over.

## HOUR-12. The commands on the app's new Setup pages do not run where the new guide leaves the owner

low

Newest shared state (da92728): Shell/Sources/JarvisKit/Readiness/SetupGuide.swift:63, 94 and 104.

Scenario: 1. The owner installed with the new guide: he pasted git clone ... ~/PhoneOs and ~/PhoneOs/Shell/scripts/install-on-iphone.sh and never went into a folder. 2. After a restart, or on day 5, he follows Jarvis's page: "On the Mac, in the folder of Jarvis, run this command. Shell/scripts/install-on-iphone.sh --start" (or --refresh). 3. He copies it into a new Terminal window.

What happens: "Shell/scripts/install-on-iphone.sh: No such file or directory", exit 127 (run in another folder). Nothing in the app or in the new guide says what "the folder of Jarvis" is or how to go there.

Fix: the guide's own command in all three places, ~/PhoneOs/Shell/scripts/install-on-iphone.sh with --start, --refresh or nothing, and "On the Mac, in Terminal, run this command." Do it together with RunnerReadiness.swift:55. Test in SetupTextsTests: every command of SetupGuide that holds install-on-iphone.sh stands word for word in docs/INSTALL.md.

# Suspicions that turned out to be handled

- iOS's notification question over the screen Jarvis reads at the first task: real in the frozen copy (a tap by the model on Don't Allow goes through without a question, and the owner's own answer adds a flow question before Settings opens), fixed since in 79bf01a (AppModel+Setup.swift, missingBeforeStart). My two Rust tests fail on the frozen copy and can stay as a guard for the core's side: (scratch copy)
- The needless question for a tap on About in Settings > General (Apple's text there names AirDrop): already known in docs/REAL-TASKS.md of the newest tree (fe6e4ab). Worth knowing there: the first run's trial task goes through exactly that page, while its text announces only one question
- Way B needs pymobiledevice3: line 60 of the guide links to its installation page, which has the commands for Windows, Linux and Mac
- The guide ends at Runner: Connected without a word about the model: README says openly that a server is needed for now, a refused start names Control, On-device model, and the newest tree has a model page in its first run
- First tasks "Turn on Dark Mode" and "Text Mom": exactly two questions each in the simulator's record, first use of the app and then the switch or Send
- A task without a model or without a runner is refused before it starts, with one sentence that names the way out
- A request whose start is refused keeps its words (fixed in c3a41f8, APP-9)
- The first downloaded model is chosen by itself; a model that can never run on this phone is shown with its reason and not offered
- Both models are refused without the memory right: openly recorded in docs/QA.md M11 and in work
- A free Apple ID gets the higher memory limit through Xcode and iloader, as the guide's two ways assume
- The runner's start does not restart a Jarvis that already has its key
- The script makes the Xcode project before it tells the owner to open it
- The pinned Rust toolchain installs itself at the first call; building from a downloaded ZIP without git works
- A missing iOS platform in Xcode is recognised and explained by the script
- The device list of Xcode 27 still has the three groups of fields that iphone.py reads
- Xcode 27 calls its settings pane Apple Accounts; the owner finds it anyway under Settings > Accounts
- The places and words of Developer Mode, Trust and Enable in the guide match Apple's
- The .xctest id in the packages is the one iloader accepts
- "Automation Running" and holding both volume buttons agree with the research
- The message titles in the guide's table match the app of the frozen copy; the titles it lacks are the known INST-10 and INST-20
- The iPhone packages from CI contain both .ipa files that way B names
- The missing pause between the two retries of a failed model call is the known MODEL-15
- A question nobody answered that is reported as declined is the known APP-14
- The other faults of the install script that I met on the way are known (INST-2, 4 to 7 and 12 to 16)
