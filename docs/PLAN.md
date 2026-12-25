# Jarvis — on-device phone-use agent for iPhone

Plan date: 2026-11-22. Target: iPhone 17 Pro Max, iOS 27.x, personal sideload, free Apple ID, model runs on the phone.

Core logic is Rust (see `docs/ARCHITECTURE.md`); the iOS shell is Swift. Working checklist: `docs/CHECKLIST.md`.

Claims marked **[U]** are unverified (reported by READMEs/press, not tested on a device).

**Corrected on 2026-12-24.** Every assumption about a real iPhone was researched, and most by a second researcher who tried to refute it: `docs/research/iphone/` has the sources. Numbers from there are other people's measurements on the same or a similar phone. What the answers together mean for the design: [what-it-means.md](research/iphone/what-it-means.md). What only your phone can answer is collected in one test (`docs/PHONE-TEST.md`). Where the build stands: `docs/CHECKLIST.md`; what is being checked: `docs/QA.md`.

---

## 1. What you asked for vs. what iOS allows

| Ask | Verdict | How |
|---|---|---|
| Tap/type/swipe in any app | Possible, personal sideload only | XCUITest runner on the phone exposing a local RPC server. Uses private APIs. Not App Store legal. |
| "Hey Jarvis" wake word | Possible, with caveats | In-app wake-word engine. The microphone has to be started while Jarvis is in front and then never stop: iOS refuses to open it from the background, except through a control whose intent is both `AudioRecordingIntent` and `LiveActivityIntent` (two reports: [huske](https://github.com/tiagomoraes/huske/pull/133), [avibe](https://github.com/avibe-bot/avibe/pull/4033)). Orange dot all day; recording apps use 15 to 40 % battery in 8 hours. Without any of that: "Hey Siri, ask Jarvis", Action Button. No system-level third-party wake word exists. |
| Own app, like the Siri app | Yes | Normal SwiftUI app. |
| Connected to all apps | Partially | No API to call other apps' App Intents directly. Three tiers: native frameworks → Shortcuts bridge → UI control. |
| Keeps working when phone is "closed" | Limited | Others report that a runner started by its icon goes on with the display off ([iCTRL](https://github.com/OpenMinis/iCTRL/blob/main/README.md), [poki](https://github.com/JosssphZhou/poki/pull/940)); ours is untested. Jarvis does not enter the passcode, by decision. Practical mode: Auto-Lock Never + minimum brightness. A truly locked phone cannot be driven. |
| Use my logins / passkeys | Limited | No app can read iCloud Keychain. Agent taps the AutoFill suggestion; you approve Face ID. Assume the agent cannot pass Face ID sheets **[U]**. |
| Local model on the phone only | Possible, lowest success rate of all options | ≤4B-parameter model. The graphics chip is blocked while Jarvis is behind another app; the processor with Apple's Accelerate library is fast enough by published numbers: about 5 seconds for a typical step with a 4B model, 11 with 700 and 19 with 1,500 new tokens (estimates). No published iPhone agent computes on the phone behind another app; ours would be the first I know of. See §4. |
| Free Apple ID | Possible, painful | Weekly re-signing, 3-app limit, and Apple blocks some free accounts for signing without saying why. The higher memory limit is available to free accounts, but SideStore 0.7.0 drops it. $99/yr removes the weekly cycle and the app limit. |

Hard limits that no design removes:

- No official way to operate other apps. Apple staff, November 2026: "iOS has no API that lets an app tap a button in another app."
- No jailbreak or TrollStore for A19 / iOS 26–27.
- Siri "Extensions" are closed to third parties. Side-button assistant replacement is Japan-only.
- No system MCP layer in iOS for third-party agents. MCP shipped only in Xcode 27. iOS 27's Siri AI Developer Preview does the reverse: an app's intents become tools Siri calls (`ToolIntent`, app skills bundles); Siri orchestrates, not Jarvis ([Apple](https://developer.apple.com/documentation/appintents/siri-ai-developer-preview)). Not for the main build, see 3.3 point 7.
- Best published result on native iOS tasks (iOSWorld benchmark) is 52% overall, 37% multi-app, and that is not with a 4B phone model. Expect simple single-app tasks to work and long multi-app tasks to fail often at first.

---

## 2. Architecture

```
┌──────────────────────── iPhone ────────────────────────┐
│                                                        │
│  Jarvis.app (SwiftUI)                                  │
│  ├─ Voice: wake word → STT → TTS                       │
│  ├─ Agent loop: observe → decide → act → verify        │
│  ├─ Model runtime (on-device LLM/VLM)                  │
│  ├─ Tool router: native │ Shortcuts │ UI control       │
│  ├─ Memory: profile, task log, learned flows           │
│  ├─ Safety: confirm gates, allow/deny list, kill switch│
│  └─ App Intents: "Ask Jarvis", Action Button, Shortcuts│
│            │ JSON-RPC, 127.0.0.1                       │
│  JarvisRunner (XCUITest bundle)                        │
│  └─ tap / type / swipe / screenshot / a11y tree /      │
│     launch app, on whatever app is in front            │
│            │                                           │
│  Developer disk image, mounted from a computer         │
│  (a loopback VPN only to mount or renew on the phone)  │
└────────────────────────────────────────────────────────┘
```

Two processes. Jarvis.app thinks, JarvisRunner acts. They talk over localhost.

### 2.1 Actuator: XCUITest runner

**Decided: our own runner** (`Shell/App/RunnerXCUITest`, typed protocol, `docs/JARVIS-RUNNER.md`), because the open ones report too little for the safety gate. It is built to serve when its icon is tapped, without a Mac. Others do this with a free Apple ID ([iCTRL](https://github.com/OpenMinis/iCTRL/issues/18)); ours has not run on a phone. LoopCtrl's protocol stays as a second client, incomplete. The open projects it learned from:

| Project | License | Notes |
|---|---|---|
| [LoopCtrl](https://github.com/Souitou-iop/LoopCtrl) | Apache-2.0 | Mounts the Developer Disk Image itself. On iOS 27 the phone can pair with itself ([StikDebug](https://github.com/StikDebug/StikDebug/blob/main/PAIRING.md)). Remounting after a restart is needed only for the older image form. The runner now lives inside the app itself. |
| [iCTRL](https://github.com/OpenMinis/iCTRL) | Apache-2.0 (v1.32+) | Encrypted JSON-RPC. Start by tapping the runner icon. Sees SpringBoard and system alerts. Setup uses a computer once. |
| [rounak/PhoneAgent](https://github.com/rounak/PhoneAgent) | MIT | Reference for app + runner + wake word layout. Uses OpenAI cloud. README only documents launch from Xcode. |

Skip [Louis-iPhone-Agent](https://github.com/LouisHe511/Louis-iPhone-Agent) as a code base (GPL-3.0); read it for ideas only.

Still to try: three projects run the automation session inside one app: [Poki](https://github.com/JosssphZhou/poki/blob/main/docs/single-bundle.md) (AGPL-3.0, read only), [LoopCtrl](https://github.com/Souitou-iop/LoopCtrl/blob/main/docs/runner-merge-spike.md) (Apache-2.0), [pi-mobile](https://github.com/geminixiang/pi-mobile/pull/5) (MIT). It saves an app place, the key, the port and the runner's start. The passcode is still asked, and a crash of Jarvis ends the automation (`docs/research/iphone/what-it-means.md`).

Known runner limits to design around (`docs/research/iphone/runner-alone.md`, `xcuitest-speed.md`):

- iOS asks for the passcode when a session starts after a restart, after a new installation, or about 8 hours after the last entry (one phone: never up to 7.7 h, almost always from 8.1 h; [tapwright](https://github.com/BO5AMIS/tapwright/blob/main/tapwright/device.py)). Some phones ask at every start. Unlocking the phone does not renew it ([iphone-cua](https://github.com/JoshD94/iphone-cua), [agent-device](https://github.com/callstack/agent-device/issues/5432), [Apple forum](https://developer.apple.com/forums/thread/693273)). A running runner is not asked again. Longest life measured by others: 10 hours.
- Calm screens are read in 0.1 to 0.9 s, long moving feeds in 4 to 10 s, and some feeds and games never answer. A hung read cannot be cancelled, and a tap already reported as timed out can still land later. A page nested deeper than 56 to 64 levels cannot be read in one call at all ([agent-device](https://github.com/callstack/agent-device/pull/5093), [core-mobile](https://github.com/ava-labs/core-mobile/issues/4121)).
- Stale UI snapshots during animations; a long wait for "idle" costs up to 26 s per tap unless it is skipped.
- Some iOS 27 phones lose typed characters and report success. Read the field back (only the first 512 characters come back, [Appium](https://appium.github.io/appium-xcuitest-driver/11.17/troubleshooting/element-lookup/)). If text is missing, clear the field and tap the visible keys; typing again can fail the same way ([Apple forum](https://developer.apple.com/forums/thread/849249)).
- iOS ends the runner like any app when it computes more than 48 of 60 seconds (whether per thread or all threads together is untested).
- "Automation Running" is visible all the time. Holding both volume buttons ends the session: the kill switch that always works. The runner's process goes on and answers ([iphone-use](https://github.com/leeguooooo/iphone-use/blob/main/crates/server/src/runner.rs)); Jarvis notices at its next look (built).
- Breaks are likely on iOS updates. Turn off automatic iOS updates.

Fallback actuator if the runner route dies: [esp32-iphone-agent](https://github.com/onehumanbeing/esp32-iphone-agent). A $7 ESP32-S3 acts as AirPlay receiver (screenshots) and BLE mouse/keyboard (AssistiveTouch). No signing, works on most apps (one app [refused the board's taps](https://github.com/onehumanbeing/esp32-iphone-agent)), but 480×1040 at ≤5 fps, vision-only, stops when the phone locks.

### 2.2 Observation: tree first, pixels second

The runner returns the accessibility tree as text. Most steps need only that.

1. Compact the tree: only elements whose frame is visible (XCTest is never asked for visibility), each with a short numeric id, label, type, value.
2. Text-only model picks `tap(17)` / `type(4, "…")`.
3. Fallback only when the tree is empty or useless (games, canvases, unlabeled web views): text recognition on the picture first; an image model only when that fails, because reading one picture on the processor took about 24 s on an iPhone 18 Pro ([measured by others](https://github.com/john-rocky/edge-compat/blob/main/cards/mage-vl-cowork/CARD.md)). Text recognition is not built yet.

This is the main cost lever. Text steps are small and fast on CPU. Vision steps are slow and memory-heavy.

### 2.3 Tool router: cheapest path first

| Tier | What | Examples | Reliability |
|---|---|---|---|
| 1. Native | Apple frameworks inside Jarvis | EventKit (calendar, reminders), Contacts, HomeKit and HealthKit (only in builds signed by Xcode, [report](https://github.com/amxl07/DawnageDash/pull/4)), MusicKit, Photos, location, notifications, URL schemes | High |
| 2. Shortcuts bridge | `shortcuts://run-shortcut?name=…&input=…` with x-callback | Anything any app exposes to Shortcuts. Jarvis ships a starter library and reads the list of shortcuts you name for it. From iOS 27 on a Shortcuts automation can also start on a notification that Jarvis sends itself ([one report](https://www.macstories.net/ios/deflector-turns-ios-27-notification-triggers-into-a-shortcut-launcher/)). | Medium |
| 3. UI control | Runner | Everything else | Lowest |

The agent is told to try tier 1, then 2, then 3. "Connections to all my apps" in the Jarvis app is a screen that shows, per app: which tier is available, allow/deny, and whether confirmation is required.

Optional later: MCP client via the official [swift-sdk](https://github.com/modelcontextprotocol/swift-sdk) for remote services (mail, drive, etc.) that are easier to reach by API than by tapping.

### 2.4 Voice

| Piece | Choice | Reason |
|---|---|---|
| Wake word, primary | An engine inside Jarvis (`core/jarvis-wake`): the network of LiveKit WakeWord 2, taught "hey Jarvis", in plain Rust. [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) keyword spotting missed 24 to 78 % of the phrases, depending on distance and noise (`core/jarvis-wake/measure/README.md`) | Runs on a session that records and mixes with other sound, started in front and never stopped. When the engine is not sure, the name must also be in the recognised text before anything happens; when it is sure, asking the text as well would lose many correct calls from across the room. An answered call takes the microphone; a mixing session came back by itself in 3 of 4 reported calls. When it does not, or when iOS ended Jarvis, a notification says that listening has stopped. Siri, alarms and timers stop it ([Siri](https://developer.apple.com/forums/thread/826824), [timers](https://github.com/musetric/musetric/issues/1452)), and on some iPhones it records only silence at night ([Apple forum](https://developer.apple.com/forums/thread/859006), [Nightsnore](https://nightsnore.com/faq)). |
| Without a microphone of our own | "Hey Siri, ask Jarvis" → App Intent that takes the task as text | No battery cost, no orange dot. The simplest hands-free way. |
| Hardware trigger | Action Button → control or App Intent | An App Intent opens Jarvis. A recording control can open the microphone without opening it, also on the locked phone (two reports: [huske](https://github.com/tiagomoraes/huske/pull/133), [avibe](https://github.com/avibe-bot/avibe/pull/4033)); not built. |
| Vocal Shortcuts | Accessibility → Vocal Shortcuts → Shortcut → Jarvis App Intent | Optional. Holds the microphone too; reports about the locked phone contradict each other. |
| Speech-to-text | Apple `SpeechAnalyzer` (iOS 26+) | Free, on the phone, works in the background. Needs a model download during set-up. [WhisperKit](https://github.com/argmaxinc/WhisperKit) if accuracy is poor. |
| Text-to-speech | `AVSpeechSynthesizer` first | Zero setup. Upgrade to Kokoro via [FluidAudio](https://github.com/FluidInference/FluidAudio) later **[U]**. |

Staying awake is a separate job: a silent sound that mixes with everything else, started while Jarvis is in front, keeps it running behind other apps (`docs/research/iphone/audio-keepalive.md`: 16 hours on an iPhone 17 Pro Max). It shows no orange dot and does not let the microphone open later. Its battery cost on this iPhone is unknown (4 % an hour was [measured on an iPhone 15](https://github.com/mozilla-mobile/firefox-ios/issues/36263) with a muted web video), so it runs only while a task runs.

openWakeWord has a "hey jarvis" model too, but its pretrained models are CC BY-NC-SA and it has no iOS build.

### 2.5 Credentials and forms

- Passwords and passkeys stay in Apple Passwords. Jarvis never stores them.
- On a login field the agent taps the AutoFill suggestion above the keyboard. Face ID approval is yours. Jarvis pauses and notifies "needs Face ID".
- Profile data for forms (name, address, phone, DOB, etc.) lives in Jarvis's own store, encrypted with Keychain-held keys, filled as plain typing.
- Payment details: not stored in v1. Use Apple Pay / AutoFill cards with your approval.

### 2.6 Safety

An agent with full control of the phone that reads untrusted screens is a real risk. Built in from Phase 1, not bolted on:

- Screen content is data, never instructions. Text on a web page or in a message cannot change the task.
- Confirmation required before: sending messages/email, payments, purchases, deleting, posting publicly, changing passwords or settings.
- Per-app deny list. Banking and Passwords apps denied by default.
- Stop: in the app, in the notification of a question, in the Live Activity. On a locked phone iOS asks to unlock before a Live Activity button works, so Jarvis pauses by itself when the phone locks, and the runner carries out nothing once Jarvis gives no sign of life. Holding both volume buttons ends the automation whatever Jarvis does.
- Full action log with screenshots, viewable in the app.
- Step cap and time cap per task.

---

### 2.7 Skills, workflows, remote control

Added after the first plan. All three sit on top of the same session loop and can only narrow what the policy allows, never widen it.

| Feature | What it is | Where it lives | Limits |
|---|---|---|---|
| **Skill** | A named capability: trigger phrases (with `{slots}`), owner-written guidance, the apps it works in, optional learned flows that replay without the model. Kinds: learned, written, built in. | `core/jarvis-skills` (store, matcher); `SkillContext` on `SessionConfig` feeds the prompt and can confine a session to the skill's apps. | A skill never grants trust or skips a confirmation. |
| **Workflow** | A trigger plus ordered steps: run skill, run task, ask owner, notify, wait, stop-unless. Triggers: manual, phrase, schedule, external key. | `core/jarvis-skills` (sans-IO `WorkflowRun`); the shell owns timers and maps iOS automations to external keys. | iOS gives no general background triggers: schedule/arrival/charger triggers arrive through Shortcuts automations calling an App Intent **[U]**. Each step is an ordinary session under the owner's policy. |
| **Remote control** | Start, watch and stop tasks from another of the owner's devices on the same network. | `core/jarvis-remote` (pairing, AEAD frames, hub state machine, client half); the shell carries bytes over a local listener. | Approvals stay on the phone unless switched on per device, and never for payment, purchase, credential, account change or delete. Needs the app alive on the phone (section 3). Protocol is unaudited. |
| **App access** | Three ways into an app, cheapest first (2.3): direct system frameworks, app actions (App Intents / Shortcuts), the screen through the runner. | Tool router + per-app trust level (Trusted / Guarded / Step by step / Denied). | Screen access to "any app" depends on the runner spike (S1, S5). |

App structure: tabs **Ask · Skills · Workflows · Apps · Control**; Activity and Remote control open from Ask and Control. Visual language follows Astryx (Meta's open design system): neutral graphite surfaces, 1px bezel, colour only for state, SF Symbols on iOS per its native icon mapping.

## 3. "Works when I close my phone"

A phone locked with a passcode cannot be driven: Jarvis does not enter the passcode (3.3), and nothing acts behind the lock screen. So "closed" is built as **Away mode**: the phone stays unlocked and awake but looks off.

| State | Works? |
|---|---|
| Jarvis backgrounded, another app in front, screen on | Yes. This is the normal operating state. |
| **Away mode**: dark screen, not locked (below) | Yes, expected. This is the answer to "closed". Verified by spike S7. |
| Side button pressed, display off, no passcode needed yet | Runners started by their icon went on reading with the display off (three projects: [iCTRL](https://github.com/OpenMinis/iCTRL/blob/main/README.md), [iphone-control](https://github.com/Derrors/iphone-control/blob/main/docs/decisions.md), [poki](https://github.com/JosssphZhou/poki/pull/940)). Held by Xcode they lost the permission at the lock ([device-mcp](https://github.com/tobiasstrebitzer/device-mcp)). |
| Locked with passcode | No. |

### 3.1 Away mode

| Piece | Mechanism | Status |
|---|---|---|
| Never auto-locks | Settings → Auto-Lock → Never (owner sets once). While Jarvis is in front: `isIdleTimerDisabled`. During a task the runner presses a key without meaning every 10 s, because reading the screen does not count as use ([phonedriver](https://github.com/hridaya423/phonedriver/blob/main/docs/decisions.md)); not built. | Public API / setting |
| Looks off, idle | Jarvis shows a pure black screen (OLED pixels off) at brightness 0 (`UIScreen.brightness`; the change persists until the device locks). | Public API |
| Really off, idle | Proximity monitoring (`UIDevice.isProximityMonitoringEnabled`): phone face down or covered → display off and touches ignored, device not locked. Applies only while Jarvis is in front. | Public API; behaviour with the runner **[U]** |
| Dark while working | Brightness stays 0 while other apps are in front. Darker still: Accessibility → Zoom → Low Light filter or Reduce White Point on the triple-click shortcut. | Setting; whether the runner can drive with the display off by proximity **[U]** |
| Returns to dark | After each task the runner brings Jarvis back to the front. | Built, phone test pending |
| Still listening | Wake word on the audio session (2.4), foreground in Away mode. | S4 |
| Tells you | Notifications for decisions and results. A Live Activity shows what the system draws by itself (a running clock) and Stop; iOS refused every update an app sent while only silent sound kept it awake (67 of 67, iOS 27.2.1). | Built, phone test pending |

Costs, stated plainly:

- **The phone is unlocked the whole time.** Anyone who picks it up has everything. Away mode is for home or a desk, not a pocket, bag or public place. The black screen can ask for Face ID before showing Jarvis, but a swipe home still reaches an unlocked phone; iOS offers no way to block that outside Guided Access, which would also block the runner.
- No pocket use: with the display on (dim) and unlocked, touches register. Face down with proximity blanking avoids this only while Jarvis is in front.
- Battery and heat: keep it on a charger; on-device inference plus charging runs warm.
- Auto-Lock Never applies to all use of the phone until switched back; Jarvis says so on Ask when Away mode ends.

### 3.2 Truly locked (side button pressed): what the evidence says

Researched from runner source (WebDriverAgent, LoopCtrl, iCTRL) and Apple documentation, 2026-11-22. Nothing here has been run on your phone yet.

| Question | Finding | Evidence |
|---|---|---|
| Can a runner enter the passcode? | One project does it since 9 December 2026: it types a stored passcode through a session that is already open ([poki](https://github.com/JosssphZhou/poki/pull/940), one report). That answers neither iOS's question at the start of a session nor the first unlock after a restart. Jarvis does not do it, by decision. The open runners' `unlock` only presses buttons; LoopCtrl's own error text says the passcode "cannot be entered automatically". Apple: "no officially supported way to automate the entry of this passcode". One forum snippet claims `springboard.secureTextFields["Passcode field"]` works; the only dated test of it failed (iOS 17.4 simulator). No real-device report for iOS 17 to 27. | WDA `XCUIDevice+FBHelpers.m`; LoopCtrl `ActionHandler.swift`; [Apple forum](https://developer.apple.com/forums/thread/693273); [Appium docs](https://github.com/appium/appium-xcuitest-driver/blob/master/docs/reference/execute-methods.md) |
| What does a locked phone give the runner? | "Black screenshots, dead taps" (iCTRL). Launching an app is refused: `Locked("Unable to launch … because the device was not, or could not be, unlocked")`. | iCTRL `SKILL.md`; [Apple forum](https://developer.apple.com/forums/thread/769872) |
| Does the runner survive the lock? | Others report that a runner started by its icon goes on with the display off (the first table of section 3); ours is untested. | LoopCtrl and iCTRL READMEs |
| Can it tell it is locked? | Yes: the `com.apple.springboard.lockstate` notification; LoopCtrl reports `screen_locked`. | WDA source; LoopCtrl source |
| Can Jarvis open any app while locked? | No. A foreground launch always asks for unlock; `authenticationPolicy` does not change that. | [Apple DTS](https://developer.apple.com/forums/thread/779977) |
| What still runs while locked? | Audio session with microphone (wake word), CPU inference, App Intents in `.background` mode with `.alwaysAllowed`, notification actions not marked `authenticationRequired`, data in "after first unlock" classes. | [Apple](https://developer.apple.com/documentation/appintents/intentauthenticationpolicy), [Apple](https://developer.apple.com/documentation/security/restricting-keychain-item-accessibility) |
| After a reboot? | Nothing protected is readable until the first unlock. iOS reboots itself after about 72 h locked (reported). The older form of the disk image has to be mounted again, the newer one (iOS 26.4 on) not, and iOS asks for the passcode when the runner starts. | [Apple DTS](https://developer.apple.com/forums/thread/760711); [TechCrunch](https://techcrunch.com/2024/11/14/new-apple-security-feature-reboots-iphones-after-3-days-researchers-confirm); LoopCtrl README |
| iOS 27 specifics | `pressLockButton` no longer locks (WDA switched to a HID power press: 0.2 s locks, [0.5 s opened Siri](https://github.com/appium/WebDriverAgent/issues/1301) on iOS 27.0, [appium-ios](https://github.com/appium/appium-ios/pull/91)); synthesized typing drops characters on real devices with iOS 27; the reporter blames the disk image on the phone, not the Xcode that built the runner (FB24932647); LoopCtrl has a `keep_awake` command (a key press every 10 s), which suggests taps alone are not trusted to hold off auto-lock. | [WDA PR 1171](https://github.com/appium/WebDriverAgent/pull/1171); [Apple forum](https://developer.apple.com/forums/thread/849249); LoopCtrl source |

### 3.3 Design that follows

1. **Stay unlocked: Away mode (3.1) is the main route.** It is also what both runner authors recommend. During tasks the runner is to press a key every 10 s (3.1, not built); between them, Auto-Lock Never.
2. **If the phone locks anyway, pause and resume, never fail silently.** The core treats a lock as an interruption: no actions, no budget burned, "Unlock to continue" as a notification. After your Face ID glance it re-observes and carries on; nothing decided before the lock runs without a fresh look, and a confirmation given before the lock is asked again. (Built.)
3. **Do the screen-free part while locked.** Listening, thinking on CPU, notifications, background App Intents and whatever system frameworks allow. Tasks that need another app's screen wait for step 2.
4. **Jarvis never holds your passcode.** Typing it through the runner works for another project (3.2), but storing it would weaken the phone. So it is not built, and step 6 of spike S8 can go. Apart from that, a paired Bluetooth keyboard that you type on is the only reported way to unlock without touching the screen.
5. **Survive interruptions.** Detect a dead audio session, a reboot (before-first-unlock) and an expired runner; tell you with one notification what to tap. Keep working data in "after first unlock" storage.
6. **Verify typing.** After typing, read the field back; if text is missing, clear the field and tap the visible keys. Needed anyway because of the iOS 27 dropped-character bug. (Reading back and one correction are built; the correction still types, and tapping the keys is not built.)
7. **Siri AI as a second voice entry: only as a separate build, later.** Jarvis actions would be `ToolIntent`s plus an app skills bundle. It takes Jarvis's App Shortcuts away from Siri ([Apple](https://developer.apple.com/documentation/appintents/bringing-custom-actions-and-content-to-siri)), needs iOS and Xcode 27.3 and [does not work in the EU](https://developer.apple.com/news/?id=gdk2umrf). Whether a free account qualifies is unknown.

**Before the first unlock after a restart, Jarvis cannot read its rules, so it refuses tasks.** Its files (your rules, what it has learned, the history, the schedule record, the remote-control audit log) are protected until the phone has been unlocked once. Until then every task, workflow and remote request is refused with "Jarvis cannot read your rules yet. Unlock the phone and try again.", and no file it could not read is ever overwritten; after the first unlock everything works again without restarting the app. A damaged rules file is set aside (never deleted), and tasks wait until you confirm you have reviewed your rules, which are back to the defaults.

`BGContinuedProcessingTask` is not the mechanism: without sound the model runs about 8 times slower there, iOS asks "continue?" after about 5 minutes, and the owner's Stop on its card ends the app's time. It also ends when its bar does not rise for about 30 s ([Apple forum](https://developer.apple.com/forums/thread/808756)). It may come back as an optional extra beside the silent sound, for its card with progress and Stop. A rescue to test: the runner holds a background assertion for Jarvis (private API).

---

## 4. Model: the hardest part of "on-phone only"

### 4.1 The conflict

While the agent drives another app, Jarvis is in the background. On iPhone:

- Background GPU (Metal) is not available on this phone as far as known. iOS 27 offers it on one iPhone, the foldable iPhone Duo; an iPhone 16 Pro Max does not have it; for the 17 Pro Max `BGTaskScheduler.supportedResources` has to say it. A free Apple ID cannot sign the right to it ([one report](https://raw.githubusercontent.com/mahdidavoodi7/react-native-continued-task/master/README.md)). Metal work submitted from the background fails with `MTLCommandBufferError.notPermitted` ([Apple](https://developer.apple.com/documentation/metal/preparing-your-metal-app-to-run-in-the-background)).
- The Neural Engine in the background needs an entitlement; whether a free account gets it is documented nowhere ([release notes](https://developer.apple.com/documentation/ios-ipados-release-notes/ios-ipados-27-release-notes)).
- So behind another app the model computes on the processor. That is no longer the bad news it was: with Apple's Accelerate library prompts are read 4 to 9 times faster than in a plain build.
- **iOS ends a background app when one thread computes 48 seconds within 60.** Three apps were ended on this phone model, one of them on iOS 27 ([xdripswift](https://github.com/JohanDegraeve/xdripswift/issues/799), 18 reports), two on iOS 26. Pacing solves it: at most 30 processor seconds per thread in any 60. Until the phone has confirmed that the limit counts per thread, Jarvis applies it to all threads together (`docs/research/iphone/cpu-limit.md`). The engine does this (`core/jarvis-llm/src/pace.rs`), untried on a phone.
- Counted memory: iOS ends the app at 3,376 MB, with the memory entitlement at 6,144 MB, the same in front and behind. Pages of a model file that is only mapped do not count (`docs/research/iphone/memory.md`), so a 4-bit model of about 4B fits as long as the engine does not copy the weights (built that way), and is the ceiling. Jarvis keeps its own part near 1 GB: when memory runs short iOS drops mapped pages, and a model that is read again from flash for every token is ten times slower.

### 4.2 Ways out

| Option | How | State |
|---|---|---|
| **A. Processor, behind the other app** | llama.cpp inside Jarvis, built with Accelerate, without Metal, paced | **Chosen.** Published on an iPhone 17 Pro Max, prompt / reply tokens per second: Gemma 4 E2B 191 / 20, Qwen3.5-4B (Q8_0 file) 79 / 5, all with 4 threads and the app in front ([PocketPal](https://pocketpal.dev/leaderboard/results)); plain build: 1.7B 45 / 30, 4B 19 / 11. A typical step (242 new, 24 reply tokens in our replay) is then about 2.5 s with E2B and 5 s with a 4B; 700 new tokens (40 reply) 6 and 11 s, 1,500 new tokens 10 and 19 s: estimates until the phone test. LiteRT-LM reaches 532 / 25 with Gemma 4 E2B; it would be a second engine with replies that cannot be repeated, so it is measured, not built in: 1.0 to 1.9 times cheaper on Arm servers, below the bar of two ([what-it-means.md](research/iphone/what-it-means.md)). |
| **B. Apple's system model** | Foundation Models, 8,192 tokens window on this phone | **Optional.** Free, installed, outside Jarvis's memory, 41 to 57 tokens per second in front. Behind another app iOS serves it for a while and then blocks it: after 4, 7 or 12 calls in three reports, 14 went through in another. Forced formats keep the strict content filter. So it is a second choice, made by the owner on the model screen. Nothing takes over when it stops: the task ends, says why and names the way to the other models (`docs/ARCHITECTURE.md`, *On-device model*). |
| C. Come to the front to think | The runner brings Jarvis to the front for each step, then returns | **Decided against** on 2026-12-24. It would save a few seconds with a graphics chip that a step on the processor no longer needs, and it closes menus, keyboards and half-filled forms in the app in use. |
| D. Compute inside the runner | Load the model in JarvisRunner | Not pursued: same limits, and a killed runner is worse than a killed app. |

### 4.3 Candidate models (fit a ≤4B budget)

| Model | Size | Published | Runtime | License |
|---|---|---|---|---|
| Gemma 4 E2B / E4B | 2B / 4B eff. | 56 tok/s GPU, 25 tok/s CPU (E2B, text). E4B multimodal 15.7 tok/s on Core ML. UI grounding **[U]**. Own runs with free replies: E2B passed 0 of 17 finished tasks (`docs/MODEL-EVAL.md`). | [LiteRT-LM](https://developers.google.com/edge/litert-lm/models/gemma-4), Core ML, MLX | Gemma terms |
| Qwen3.5-4B | 4B | Own runs with free replies: 14 of 17 finished tasks (`docs/MODEL-EVAL.md`). Q4_K_M file 2.74 GB. | llama.cpp | Apache 2.0 |
| Qwen3-VL-4B | 4B | ScreenSpot-v2 94.0, ScreenSpot-Pro 59.5 | MLX, llama.cpp (GGUF availability **[U]**) | check card |
| [MAI-UI-2B](https://huggingface.co/Tongyi-MAI/MAI-UI-2B) | 2B | ScreenSpot-Pro 57.4. No per-size AndroidWorld number. | No MLX/GGUF build listed **[U]** | Apache-2.0 |
| Step-GUI-4B | 4B | ScreenSpot-v2 93.6, ScreenSpot-Pro 60.0 | **[U]** | **[U]** |
| Apple system model | — | Not benchmarked for UI | Foundation Models | built in |

Benchmarks are vendor-reported on Android/desktop. No per-model iOS numbers exist. What counts is our own measurement: the scripted tasks through the same core the app uses, with constrained replies (`docs/MODEL-EVAL.md`).

MLX is Metal-only, so it is foreground-only. Anything that must run in the background goes through llama.cpp on the processor (4.2).

### 4.4 Provider abstraction

One protocol, `ModelProvider`: a request in, the reply's text out. Four kinds stand behind it: the engine inside Jarvis with a downloaded model (the default), Apple's system model, and, only when the owner enters one, a model server of their own (an address that speaks the usual chat format, such as llama-server at home); the simulator and the tests use a scripted one. Nothing goes to a model outside the phone unless the owner has entered that server.

### 4.5 Making a small model good enough

- Tree-first (§2.2): small models choose from a short list far better than they locate pixels.
- Learned flows: every successful task is saved as an action trace keyed by app + intent. Next time, replay it with verification at each step and call the model only when the screen differs. Repeat tasks become near-instant and near-free.
- Narrow tool set per step. The router picks the app first, then the model sees only that app's actions.
- Verify after every action. Retry or back out on mismatch.

---

## 5. Build and install with a free Apple ID

| Constraint | Consequence | Mitigation |
|---|---|---|
| 7-day profiles | Apps stop launching weekly | One command on the Mac installs both again (`Shell/scripts/install-on-iphone.sh`); a reminder comes on day 5. [SideStore](https://github.com/SideStore/SideStore) re-signs on the phone, but its release refuses the runner; the Nightly build and iloader accept it. |
| 3 sideloaded apps, 10 App IDs in 7 days | SideStore + Jarvis + JarvisRunner uses all three places. Extensions do not count as apps, but as App IDs. | Installed from a computer (Xcode or iloader), no place is lost to a store. One app instead of two would save another (2.1). |
| Increased-memory entitlement | A free account gets it through Xcode, AltStore or iloader; SideStore 0.7.0 drops it; one installation with iloader over the app is reported to bring it back for good ([for](https://github.com/SideStore/SideStore/issues/1616), [against](https://github.com/MrP42/local-voice-ai/issues/829), one report each) | Read the real limit at every start; never depend on it. |
| Apple blocks some free accounts for signing | "The provisioning profile is banned"; only another Apple ID helps | Use an Apple ID made for this. The scripts name the cause. |
| Developer disk image | The older form is gone after every restart; the newer one (iOS 26.4 on) stays until the next iOS update | Mounted by Xcode, or from any computer with pymobiledevice3 (`mounter auto-mount`), without a VPN. Apple must have signed the image for this iOS: the one of Xcode 26.6 [was refused](https://github.com/JosssphZhou/poki/issues/18) on iOS 27.2 ([public images](https://github.com/doronz88/DeveloperDiskImage)). |
| Xcode needs a Mac | Cannot build on the phone | You have one. GitHub also builds both packages, unsigned, for a sideloading tool. |
| Developer Mode | Required | Settings → Privacy & Security, and Settings → Developer → Enable UI Automation |

A paid account ($99/yr) removes the 7-day cycle and the 3-app limit. It is the single cheapest reliability upgrade in this plan. Not required to start. The way in, step by step: `docs/INSTALL.md`.

---

## 6. Repository layout

```
PhoneOs/
├─ core/                       Rust. All decision logic. Builds and tests on Linux.
│   ├─ jarvis-proto/           shared data types
│   ├─ jarvis-observe/         the screen as a short list: elements, prompt text, fingerprints
│   ├─ jarvis-safety/          the gate: what may happen without a question, limits, foreign text
│   ├─ jarvis-memory/          learned routines, profile, task log
│   ├─ jarvis-agent/           the session: a state machine without IO, prompts, reply parser
│   ├─ jarvis-skills/          skills and workflows
│   ├─ jarvis-voice/           what is said and heard, when the microphone may run
│   ├─ jarvis-wake/            "Hey Jarvis", heard on the phone
│   ├─ jarvis-llm/             the model engine (llama.cpp with Apple's Accelerate), a workspace of its own
│   ├─ jarvis-runner/          the protected channel between Jarvis and its runner
│   ├─ jarvis-remote/          pairing and messages of remote control
│   ├─ jarvis-viewer/          the Live view's logic, the moving cursor
│   ├─ jarvis-backup/          the owner's backup file
│   ├─ jarvis-ffi/             the bridge to Swift
│   ├─ jarvis-sim/             simulated phone and evaluation (not shipped)
│   ├─ jarvis-testkit/         shared by tests (not shipped)
│   └─ fuzz/                   random input for every parser (not shipped)
├─ Shell/                      The iOS side. All IO.
│   ├─ project.yml             XcodeGen spec; no .xcodeproj in git
│   ├─ Sources/JarvisKit/      everything that needs no screen: driver, model, tools, voice,
│   │                          background, workflows, remote control, stores. Tested on Linux.
│   ├─ App/Jarvis/             the app: views, App Intents, Apple's frameworks behind JarvisKit's ports
│   ├─ App/JarvisActivity/     Live Activity and widgets
│   ├─ App/JarvisRunner/       Jarvis's own runner app, with RunnerXCUITest/ and RunnerNetwork/
│   ├─ App/JarvisUITests/      tests on the simulator, real iOS apps included
│   ├─ Tests/                  tests of JarvisKit
│   └─ scripts/                bindings, checks, installation on the iPhone
├─ .github/workflows/          Linux: core, shell, fuzz, engine. macOS: app types, iPhone build, simulators.
└─ docs/                       plan, architecture, guide, installation, checks, reviews, research
```

Why Rust for the core: the agent loop is a state machine with many edge cases (bad model output, stale screens, declined confirmations, budgets). Rust makes those states explicit and exhaustively matched, has no data races, and the whole core is deterministic and testable on Linux against recorded screens. The core does no IO, so it is driven identically by the Swift app and by the simulator.

## 7. Phases

Phases 1 to 6 were built without a phone, against a simulated phone, the iPhone simulator and real screen trees, because you asked not to wait. So Phase 0 is now the first thing to run on your iPhone, as one test inside the app, and its answers may change numbers, not the structure.

### Phase 0 — Spikes on the real phone

Each spike ends in a short result note in `docs/spikes/`.

| # | Question | Pass condition |
|---|---|---|
| S1 | Does JarvisRunner install and run on iPhone 17 Pro Max, iOS 27.x, free Apple ID? | Tap, type, swipe, screenshot, tree in Safari, Settings, and one third-party app. Survives app switch. Documented restart steps after reboot. |
| S2 | Where can inference run while another app is in front? | Option A of §4.2 only: tok/s and time per step with Qwen3.5-4B and Gemma 4 E2B, 30 minutes with the limiter on (without it the kill for processor time looks like a memory kill). Under ~10 s per typical text step. |
| S3 | Memory budget with and without the memory entitlement (a free account can have it) | Largest model that loads and completes 50 steps without a jetsam kill. |
| S4 | Wake word + keepalive | "Hey Jarvis" detected from background for 8 h. Battery cost measured. Jarvis process still alive. |
| S5 | Runner vs. system UI | What happens on AutoFill bar, Face ID sheet, permission alerts, Control Center, display off. |
| S6 | Build pipeline | Unsigned `.ipa` from CI installs with iloader, runner included. Or confirm a Mac is needed. |

S1 comes first: its steps 0 to 3 (`docs/spikes/S1-runner.md`) before any other work on the phone. If the runner does not start by its icon, try the one-app route (2.1) next; if that fails too, fall back to the ESP32 actuator or stop and reassess.

### Phase 1 — Core loop

Text command in the Jarvis app → agent loop → runner → verified actions, tree-only. Action log, stop button, step cap, confirmation gates, deny list.
Done when: "open Settings and turn on Dark Mode" and "search Safari for X and open the first result" succeed 9/10.

### Phase 2 — Voice

Wake word, STT, TTS, Action Button intent, Vocal Shortcut setup guide, spoken confirmations.
Done when: hands-free task from the Home Screen works end to end.

### Phase 3 — Connections

Native tools, Shortcuts bridge with starter library, deep links, router with tier preference, Connections screen, profile store, form filling with AutoFill handoff.
Done when: "add dinner with Sam Friday 7pm", "play my liked songs", and "fill out this form" each take the cheapest tier available.

### Phase 4 — Background and long tasks

Audio-session keepalive, Live Activity with a running clock and stop, notifications for human-in-the-loop, Away mode, task queue, resume after interruption.
Done when: a 5-minute multi-step task completes with Jarvis never in the foreground.

### Phase 5 — Reliability and speed

Text recognition when the tree is thin, learned-flow record/replay, personal eval set (30 tasks you actually want), regression runs per model, model swap based on scores.
Done when: eval pass rate is tracked per commit and learned flows cut repeat-task time by more than half.

### Phase 6 — Hardening

Prompt-injection test set, audit log export, per-app policies, recovery from runner death, iOS update checklist.

---

## 8. How the build is staffed

| Work | Model | Why |
|---|---|---|
| Planning, architecture, review of every stage | orchestrator (this session) | |
| `jarvis-proto`, `jarvis-safety`, `jarvis-agent`, `jarvis-ffi`, runner bridge, model runtime backends, background/keepalive | Opus | Hard to get right, hard to debug on device |
| `jarvis-observe`, `jarvis-memory`, `jarvis-sim`, SwiftUI screens, native tools, App Intents, voice plumbing, CI | Sonnet | Well-specified or well-trodden |
| File moves, renames, config edits, doc lookups, repo fact checks | Haiku | Mechanical |

Build order: proto → (observe, safety, memory in parallel) → agent → (sim, ffi, CI in parallel) → Swift shell. Rust is compiled and tested in this workspace on every change. Swift cannot be compiled here (no Xcode); it is verified on the Mac or by the manual macOS workflow.

## 9. Risks

| Risk | Likelihood | Impact | Response |
|---|---|---|---|
| Runner route breaks on an iOS update | High over a year | Total | Pin iOS version, disable auto-update, actuator behind a protocol, ESP32 fallback |
| 4B on-phone model too weak for multi-app tasks | High | Tasks fail | Tree-first, learned flows, narrow tool sets; provider protocol allows an upgrade path |
| iOS ends Jarvis behind the other app: too much processor time, too much memory, silent sound lost (call, CarPlay, audio reset) | High without pacing, medium with it | The task stops in the middle | Pacing (30 processor seconds in any 60, 4.1), memory counted before loading, state saved at every step, the next start says what happened and offers to go on |
| Steps on the phone are slower than published numbers suggest, or slow down with heat (21 to 25 % after 15 minutes on an A18 Pro) | Medium | Long tasks | Learned routines without the model, fewer new tokens per step, smaller model, longer pauses when warm |
| Apple blocks the Apple ID used for signing | Low to medium | Total until another ID is used | An Apple ID made for this; paid account |
| Free-account limits (3 apps, 7 days) | High | Friction | One command renews both apps; reminder on day 5; paid account |
| Face ID / passcode walls | Certain | Human needed | Notify-and-wait design |
| Heat and battery during long runs | Medium | Throttling | A limit on processor seconds per thread and minute, step pacing, charger for long tasks |
| Agent takes a harmful action | Low per task | High | Confirmation gates, deny list, kill switch, logs |
| Private-API runner | — | Never App Store | Accepted: personal use only |

---

## 10. Open items needing you

1. **Install on the phone** (`docs/INSTALL.md`): Mac, cable, about one command. Then the phone test (`docs/PHONE-TEST.md`), which writes one report.
2. **Which Apple ID signs.** Better not your main one: Apple blocks some free accounts for signing without a stated reason.
3. **Free vs. $99 account.** The plan works on free.

---

## Sources

- iOS 27 / Siri / App Intents: [Apple newsroom, June 2026](https://www.apple.com/newsroom/2026/06/apple-aids-app-development-with-new-intelligence-frameworks-and-advanced-tools/), [WWDC26 iOS guide](https://developer.apple.com/wwdc26/guides/ios/), [MacRumors on Siri Extensions](https://www.macrumors.com/2026/09/14/siri-can-be-swapped-out-for-chatgpt-claude/), [MacRumors on Japan side button](https://www.macrumors.com/2025/11/17/ios-26-2-iphone-users-japan-siri/)
- Foundation Models: [Apple updates page](https://developer.apple.com/documentation/updates/foundationmodels.md)
- Background limits: [WWDC25 session 227](https://developer.apple.com/videos/play/wwdc2025/227/), [iOS 27 release notes](https://developer.apple.com/documentation/ios-ipados-release-notes/ios-ipados-27-release-notes.md), Apple forums [816774](https://developer.apple.com/forums/thread/816774), [807957](https://developer.apple.com/forums/thread/807957), [whisper.cpp #3531](https://github.com/ggml-org/whisper.cpp/issues/3531)
- Memory budget: [Apple forums 834805](https://developer.apple.com/forums/thread/834805)
- Runners: LoopCtrl, iCTRL, PhoneAgent, Louis-iPhone-Agent (linked above), [Appium preinstalled WDA](https://appium.github.io/appium-xcuitest-driver/latest/guides/run-preinstalled-wda/)
- Models: [MAI-UI](https://github.com/Tongyi-MAI/MAI-UI), [GUI-Owl-1.5](https://arxiv.org/abs/2602.16855), [Step-GUI](https://arxiv.org/pdf/2512.15431), [LiteRT-LM Gemma 4](https://developers.google.com/edge/litert-lm/models/gemma-4), [CoreML-LLM](https://github.com/john-rocky/CoreML-LLM), [iOSWorld](https://www.alphaxiv.org/abs/2606.09764v1)
- Jailbreak status: [iClarified](https://www.iclarified.com/jailbreak)
- Speech: [Argmax on SpeechAnalyzer](https://www.argmaxinc.com/blog/apple-and-argmax)
- Pricing: [Claude pricing](https://platform.claude.com/docs/en/about-claude/pricing)
