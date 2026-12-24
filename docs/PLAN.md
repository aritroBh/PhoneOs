# Jarvis — on-device phone-use agent for iPhone

Plan date: 2026-11-22. Target: iPhone 17 Pro Max, iOS 27.x, personal sideload, free Apple ID, model runs on the phone.

Core logic is Rust (see `docs/ARCHITECTURE.md`); the iOS shell is Swift. Working checklist: `docs/CHECKLIST.md`.

Claims marked **[U]** are unverified (reported by READMEs/press, not tested on a device).

**Corrected on 2026-12-24.** Every assumption about a real iPhone was researched, and most by a second researcher who tried to refute it: `docs/research/iphone/` has the sources. Numbers from there are other people's measurements on the same or a similar phone. What only your phone can answer is collected in one test (`docs/PHONE-TEST.md`). Where the build stands: `docs/CHECKLIST.md`; what is being checked: `docs/QA.md`.

---

## 1. What you asked for vs. what iOS allows

| Ask | Verdict | How |
|---|---|---|
| Tap/type/swipe in any app | Possible, personal sideload only | XCUITest runner on the phone exposing a local RPC server. Uses private APIs. Not App Store legal. |
| "Hey Jarvis" wake word | Possible, with caveats | In-app wake-word engine. The microphone has to be started while Jarvis is in front and then never stop: iOS refuses to open it from the background. Orange dot all day; recording apps use 15 to 40 % battery in 8 hours. Without any of that: "Hey Siri, ask Jarvis", Action Button. No system-level third-party wake word exists. |
| Own app, like the Siri app | Yes | Normal SwiftUI app. |
| Connected to all apps | Partially | No API to call other apps' App Intents directly. Three tiers: native frameworks → Shortcuts bridge → UI control. |
| Keeps working when phone is "closed" | Limited | Runner keeps running with display off **[U]**, but cannot enter a passcode. Practical mode: Auto-Lock Never + minimum brightness. A truly locked phone cannot be driven. |
| Use my logins / passkeys | Limited | No app can read iCloud Keychain. Agent taps the AutoFill suggestion; you approve Face ID. Assume the agent cannot pass Face ID sheets **[U]**. |
| Local model on the phone only | Possible, lowest success rate of all options | ≤4B-parameter model. The graphics chip is blocked while Jarvis is behind another app; the processor with Apple's Accelerate library is fast enough by published numbers: 5 to 11 seconds a step, estimated. No published iPhone agent computes on the phone behind another app; ours would be the first I know of. See §4. |
| Free Apple ID | Possible, painful | Weekly re-signing, 3-app limit, and Apple blocks some free accounts for signing without saying why. The higher memory limit is available to free accounts, but SideStore 0.7.0 drops it. $99/yr removes the weekly cycle and the app limit. |

Hard limits that no design removes:

- No official way to operate other apps. Apple staff, November 2026: "iOS has no API that lets an app tap a button in another app."
- No jailbreak or TrollStore for A19 / iOS 26–27.
- Siri "Extensions" are closed to third parties. Side-button assistant replacement is Japan-only.
- No system MCP layer in iOS for third-party agents. MCP shipped only in Xcode 27. iOS 27's Siri AI Developer Preview does the reverse: an app's intents become tools Siri calls (`ToolIntent`, app skills bundles); Siri orchestrates, not Jarvis ([Apple](https://developer.apple.com/documentation/appintents/siri-ai-developer-preview)). Worth testing as an extra voice entry (3.3).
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
│  Loopback VPN app + Developer Disk Image mount         │
│  (lets the phone start its own test session)           │
└────────────────────────────────────────────────────────┘
```

Two processes. Jarvis.app thinks, JarvisRunner acts. They talk over localhost.

### 2.1 Actuator: XCUITest runner

**Decided: our own runner** (`Shell/App/RunnerXCUITest`, typed protocol, `docs/JARVIS-RUNNER.md`), because the open ones report too little for the safety gate. It serves when its icon is tapped, without a Mac. LoopCtrl's protocol stays as a second client, incomplete. The open projects it learned from:

| Project | License | Notes |
|---|---|---|
| [LoopCtrl](https://github.com/Souitou-iop/LoopCtrl) | Apache-2.0 | Mounts the Developer Disk Image itself. On iOS 27+ pairing happens on the phone, so no computer at runtime **[U]**. One tap to remount after reboot. Runs with screen off **[U]**. |
| [iCTRL](https://github.com/OpenMinis/iCTRL) | Apache-2.0 (v1.32+) | Encrypted JSON-RPC. Start by tapping the runner icon. Sees SpringBoard and system alerts. Setup uses a computer once. |
| [rounak/PhoneAgent](https://github.com/rounak/PhoneAgent) | MIT | Reference for app + runner + wake word layout. Uses OpenAI cloud. README only documents launch from Xcode. |

Skip [Louis-iPhone-Agent](https://github.com/LouisHe511/Louis-iPhone-Agent) as a code base (GPL-3.0); read it for ideas only.

Still to try: two projects ship a single app that opens the automation session itself, without a second app, key or port. It would save one of the three app places and the runner's start (`docs/research/iphone/competition.md`).

Known runner limits to design around (`docs/research/iphone/runner-alone.md`, `xcuitest-speed.md`):

- iOS asks for the passcode after a restart and when a session starts 8 hours or more after the last entry. A running runner is not asked again. Longest life measured by others: 10 hours.
- Calm screens are read in 0.1 to 0.9 s, long moving feeds in 4 to 10 s, and some feeds and games never answer. A hung read cannot be cancelled, and a tap already reported as timed out can still land later.
- Stale UI snapshots during animations; a long wait for "idle" costs up to 26 s per tap unless it is skipped.
- Some iOS 27 phones lose typed characters and report success. Verify the field value after typing.
- iOS ends the runner like any app when one of its threads computes more than 48 of 60 seconds.
- "Automation Running" is visible all the time. Holding both volume buttons ends the session: the kill switch that always works.
- Breaks are likely on iOS updates. Turn off automatic iOS updates.

Fallback actuator if the runner route dies: [esp32-iphone-agent](https://github.com/onehumanbeing/esp32-iphone-agent). A $7 ESP32-S3 acts as AirPlay receiver (screenshots) and BLE mouse/keyboard (AssistiveTouch). No signing, works on any app, but 480×1040 at ≤5 fps, vision-only, stops when the phone locks.

### 2.2 Observation: tree first, pixels second

The runner returns the accessibility tree as text. Most steps need only that.

1. Compact the tree: visible, hittable elements only, each with a short numeric id, label, type, value.
2. Text-only model picks `tap(17)` / `type(4, "…")`.
3. Vision fallback only when the tree is empty or useless (games, canvases, unlabeled web views): screenshot with numbered overlays (set-of-marks), VLM picks a number.

This is the main cost lever. Text steps are small and fast on CPU. Vision steps are slow and memory-heavy.

### 2.3 Tool router: cheapest path first

| Tier | What | Examples | Reliability |
|---|---|---|---|
| 1. Native | Apple frameworks inside Jarvis | EventKit (calendar, reminders), Contacts, HomeKit, MusicKit, Photos, HealthKit, location, notifications, URL schemes | High |
| 2. Shortcuts bridge | `shortcuts://run-shortcut?name=…&input=…` with x-callback | Anything any app exposes to Shortcuts. Jarvis ships a starter library and reads the list of shortcuts you name for it. | Medium |
| 3. UI control | Runner | Everything else | Lowest |

The agent is told to try tier 1, then 2, then 3. "Connections to all my apps" in the Jarvis app is a screen that shows, per app: which tier is available, allow/deny, and whether confirmation is required.

Optional later: MCP client via the official [swift-sdk](https://github.com/modelcontextprotocol/swift-sdk) for remote services (mail, drive, etc.) that are easier to reach by API than by tapping.

### 2.4 Voice

| Piece | Choice | Reason |
|---|---|---|
| Wake word, primary | An engine inside Jarvis (`core/jarvis-wake`): the network of LiveKit WakeWord 2, taught "hey Jarvis", in plain Rust. [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) keyword spotting missed 24 to 78 % of the phrases, depending on distance and noise (`core/jarvis-wake/measure/README.md`) | Runs on a session that records and mixes with other sound, started in front and never stopped. When the engine is not sure, the name must also be in the recognised text before anything happens; when it is sure, asking the text as well would lose many correct calls from across the room. An answered call takes the microphone; a mixing session came back by itself in 3 of 4 reported calls. When it does not, or when iOS ended Jarvis, a notification says that listening has stopped. |
| Without a microphone of our own | "Hey Siri, ask Jarvis" → App Intent that takes the task as text | No battery cost, no orange dot. The simplest hands-free way. |
| Hardware trigger | Action Button → control or App Intent | Cannot open the microphone behind another app; opens Jarvis. |
| Vocal Shortcuts | Accessibility → Vocal Shortcuts → Shortcut → Jarvis App Intent | Optional. Holds the microphone too; reports about the locked phone contradict each other. |
| Speech-to-text | Apple `SpeechAnalyzer` (iOS 26+) | Free, on the phone, works in the background. Needs a model download during set-up. [WhisperKit](https://github.com/argmaxinc/WhisperKit) if accuracy is poor. |
| Text-to-speech | `AVSpeechSynthesizer` first | Zero setup. Upgrade to Kokoro via [FluidAudio](https://github.com/FluidInference/FluidAudio) later **[U]**. |

Staying awake is a separate job: a silent sound that mixes with everything else, started while Jarvis is in front, keeps it running behind other apps (`docs/research/iphone/audio-keepalive.md`: 16 hours on an iPhone 17 Pro Max). It shows no orange dot and does not let the microphone open later. It costs about 4 % battery an hour (one report), so it runs only while a task runs.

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

A phone locked with a passcode cannot be driven: the runner cannot enter the passcode or act behind the lock screen. So "closed" is built as **Away mode**: the phone stays unlocked and awake but looks off.

| State | Works? |
|---|---|
| Jarvis backgrounded, another app in front, screen on | Yes. This is the normal operating state. |
| **Away mode**: dark screen, not locked (below) | Yes, expected. This is the answer to "closed". Verified by spike S7. |
| Side button pressed, display off, no passcode needed yet | Runner stays alive **[U]**; read-only work continues **[U]**. |
| Locked with passcode | No. |

### 3.1 Away mode

| Piece | Mechanism | Status |
|---|---|---|
| Never auto-locks | Settings → Auto-Lock → Never (owner sets once). While Jarvis is in front: `isIdleTimerDisabled`. | Public API / setting |
| Looks off, idle | Jarvis shows a pure black screen (OLED pixels off) at brightness 0 (`UIScreen.brightness`; the change persists until the device locks). | Public API |
| Really off, idle | Proximity monitoring (`UIDevice.isProximityMonitoringEnabled`): phone face down or covered → display off and touches ignored, device not locked. Applies only while Jarvis is in front. | Public API; behaviour with the runner **[U]** |
| Dark while working | Brightness stays 0 while other apps are in front. Darker still: Accessibility → Zoom → Low Light filter or Reduce White Point on the triple-click shortcut. | Setting; whether the runner can drive with the display off by proximity **[U]** |
| Returns to dark | After each task the runner brings Jarvis back to the front. | Runner `launch_app` |
| Still listening | Wake word on the audio session (2.4), foreground in Away mode. | S4 |
| Tells you | Notifications for decisions and results. A Live Activity shows what the system draws by itself (a running clock) and Stop; iOS refused every update an app sent while only silent sound kept it awake (67 of 67, iOS 27.2.1). | Built, phone test pending |

Costs, stated plainly:

- **The phone is unlocked the whole time.** Anyone who picks it up has everything. Away mode is for home or a desk, not a pocket, bag or public place. The black screen can ask for Face ID before showing Jarvis, but a swipe home still reaches an unlocked phone; iOS offers no way to block that outside Guided Access, which would also block the runner.
- No pocket use: with the display on (dim) and unlocked, touches register. Face down with proximity blanking avoids this only while Jarvis is in front.
- Battery and heat: keep it on a charger; on-device inference plus charging runs warm.
- Auto-Lock Never applies to all use of the phone until switched back; Away mode should remind the owner when it ends.

### 3.2 Truly locked (side button pressed): what the evidence says

Researched from runner source (WebDriverAgent, LoopCtrl, iCTRL) and Apple documentation, 2026-11-22. Nothing here has been run on your phone yet.

| Question | Finding | Evidence |
|---|---|---|
| Can a runner enter the passcode? | No known way. Every runner's `unlock` only presses buttons; LoopCtrl's own error text says the passcode "cannot be entered automatically". Apple: "no officially supported way to automate the entry of this passcode". One forum snippet claims `springboard.secureTextFields["Passcode field"]` works; the only dated test of it failed (iOS 17.4 simulator). No real-device report for iOS 17 to 27. | WDA `XCUIDevice+FBHelpers.m`; LoopCtrl `ActionHandler.swift`; [Apple forum](https://developer.apple.com/forums/thread/693273); [Appium docs](https://github.com/appium/appium-xcuitest-driver/blob/master/docs/reference/execute-methods.md) |
| What does a locked phone give the runner? | "Black screenshots, dead taps" (iCTRL). Launching an app is refused: `Locked("Unable to launch … because the device was not, or could not be, unlocked")`. | iCTRL `SKILL.md`; [Apple forum](https://developer.apple.com/forums/thread/769872) |
| Does the runner survive the lock? | Both runners claim the server keeps running with the screen off. Unverified for a full passcode lock. | LoopCtrl and iCTRL READMEs |
| Can it tell it is locked? | Yes: the `com.apple.springboard.lockstate` notification; LoopCtrl reports `screen_locked`. | WDA source; LoopCtrl source |
| Can Jarvis open any app while locked? | No. A foreground launch always asks for unlock; `authenticationPolicy` does not change that. | [Apple DTS](https://developer.apple.com/forums/thread/779977) |
| What still runs while locked? | Audio session with microphone (wake word), CPU inference, App Intents in `.background` mode with `.alwaysAllowed`, notification actions not marked `authenticationRequired`, data in "after first unlock" classes. | [Apple](https://developer.apple.com/documentation/appintents/intentauthenticationpolicy), [Apple](https://developer.apple.com/documentation/security/restricting-keychain-item-accessibility) |
| After a reboot? | Nothing protected is readable until the first unlock. iOS reboots itself after about 72 h locked (reported). The runner needs its disk image mounted again, and iOS asks for the passcode when the runner starts. | [Apple DTS](https://developer.apple.com/forums/thread/760711); [TechCrunch](https://techcrunch.com/2024/11/14/new-apple-security-feature-reboots-iphones-after-3-days-researchers-confirm); LoopCtrl README |
| iOS 27 specifics | `pressLockButton` no longer locks (WDA switched to a HID power press); synthesized typing drops characters on real devices under Xcode 27 (FB24932647); LoopCtrl has a `keep_awake` command (a key press every 10 s), which suggests taps alone are not trusted to hold off auto-lock. | [WDA PR 1171](https://github.com/appium/WebDriverAgent/pull/1171); [Apple forum](https://developer.apple.com/forums/thread/849249); LoopCtrl source |

### 3.3 Design that follows

1. **Stay unlocked: Away mode (3.1) is the main route.** It is also what both runner authors recommend. Use the runner's `keep_awake` during tasks and Auto-Lock Never between them.
2. **If the phone locks anyway, pause and resume, never fail silently.** The core treats a lock as an interruption: no actions, no budget burned, "Unlock to continue" as a notification. After your Face ID glance it re-observes and carries on; nothing decided before the lock runs without a fresh look, and a confirmation given before the lock is asked again. (Built.)
3. **Do the screen-free part while locked.** Listening, thinking on CPU, notifications, background App Intents and whatever system frameworks allow. Tasks that need another app's screen wait for step 2.
4. **Jarvis never holds your passcode.** The evidence says typing it through the runner is unlikely to work, and storing it would weaken the phone. It stays an experiment (spike S8), not a dependency. A paired Bluetooth keyboard that you type on is the only reported way to unlock without touching the screen.
5. **Survive interruptions.** Detect a dead audio session, a reboot (before-first-unlock) and an expired runner; tell you with one notification what to tap. Keep working data in "after first unlock" storage.
6. **Verify typing.** After typing, read the field back and retry once; needed anyway because of the iOS 27 dropped-character bug. (Built.)
7. **Try Siri AI as a second voice entry.** Expose Jarvis actions as `ToolIntent`s plus an app skills bundle and test with the development build: whether a free account qualifies and what it does while locked are unknown.

**Before the first unlock after a restart, Jarvis cannot read its rules, so it refuses tasks.** Its files (your rules, what it has learned, the history, the schedule record, the remote-control audit log) are protected until the phone has been unlocked once. Until then every task, workflow and remote request is refused with "Jarvis cannot read your rules yet. Unlock the phone and try again.", and no file it could not read is ever overwritten; after the first unlock everything works again without restarting the app. A damaged rules file is set aside (never deleted), and tasks wait until you confirm you have reviewed your rules, which are back to the defaults.

`BGContinuedProcessingTask` is not the mechanism: without sound the model runs about 8 times slower there, iOS asks "continue?" after about 5 minutes, and the owner's Stop on its card ends the app's time. It may come back as an optional extra beside the silent sound, for its card with progress and Stop. A rescue to test: the runner holds a background assertion for Jarvis (private API).

---

## 4. Model: the hardest part of "on-phone only"

### 4.1 The conflict

While the agent drives another app, Jarvis is in the background. On iPhone:

- Background GPU (Metal) is not available on this phone as far as known. iOS 27 offers it on one iPhone, the foldable iPhone Duo; an iPhone 16 Pro Max does not have it; for the 17 Pro Max `BGTaskScheduler.supportedResources` has to say it. Metal work submitted from the background fails with `MTLCommandBufferError.notPermitted` ([Apple](https://developer.apple.com/documentation/metal/preparing-your-metal-app-to-run-in-the-background)).
- The Neural Engine in the background needs an entitlement a free account does not get ([release notes](https://developer.apple.com/documentation/ios-ipados-release-notes/ios-ipados-27-release-notes)).
- So behind another app the model computes on the processor. That is no longer the bad news it was: with Apple's Accelerate library prompts are read 4 to 9 times faster than in a plain build.
- **iOS ends a background app when one thread computes 48 seconds within 60.** Three reports are from this phone model on iOS 27. Pacing solves it: at most 30 processor seconds per thread in any 60. Until the phone has confirmed that the limit counts per thread, Jarvis applies it to all threads together (`docs/research/iphone/cpu-limit.md`).
- Counted memory: iOS ends the app at 3,376 MB, with the memory entitlement at 6,144 MB, the same in front and behind. Pages of a model file that is only mapped do not count (`docs/research/iphone/memory.md`), so a 4-bit model of about 4B fits, and is the ceiling. Jarvis keeps its own part near 1 GB: when memory runs short iOS drops mapped pages, and a model that is read again from flash for every token is ten times slower.

### 4.2 Ways out

| Option | How | State |
|---|---|---|
| **A. Processor, behind the other app** | llama.cpp inside Jarvis, built with Accelerate, without Metal, paced | **Chosen.** Published on an iPhone 17 Pro Max, prompt / reply tokens per second: Gemma 4 E2B 191 / 20, Qwen3.5-4B 79 / 5; plain build: 1.7B 45 / 30, 4B 19 / 11. A step (700 new, 40 reply tokens) is then about 6 s with E2B and 11 to 17 s with a 4B: an estimate until the phone test. LiteRT-LM reaches 532 / 25 with Gemma 4 E2B and is level with Qwen models; it would be a second engine with replies that cannot be repeated, so it is measured, not built in. |
| **B. Apple's system model** | Foundation Models, 8,192 tokens window on this phone | **Optional.** Free, installed, outside Jarvis's memory, 41 to 57 tokens per second in front. Behind another app iOS serves it for a while and then blocks it: after 4, 7 or 12 calls in three reports, 14 went through in another. Forced formats keep the strict content filter. llama.cpp must be able to answer every step. |
| C. Come to the front to think | The runner brings Jarvis to the front for each step, then returns | **Decided against** on 2026-12-24. It would save a few seconds with a graphics chip that a step on the processor no longer needs, and it closes menus, keyboards and half-filled forms in the app in use. |
| D. Compute inside the runner | Load the model in JarvisRunner | Not pursued: same limits, and a killed runner is worse than a killed app. |

### 4.3 Candidate models (fit a ≤4B budget)

| Model | Size | Published | Runtime | License |
|---|---|---|---|---|
| Gemma 4 E2B / E4B | 2B / 4B eff. | 56 tok/s GPU, 25 tok/s CPU (E2B, text). E4B multimodal 15.7 tok/s on Core ML. UI grounding **[U]**. | [LiteRT-LM](https://developers.google.com/edge/litert-lm/models/gemma-4), Core ML, MLX | Gemma terms |
| Qwen3-VL-4B | 4B | ScreenSpot-v2 94.0, ScreenSpot-Pro 59.5 | MLX, llama.cpp (GGUF availability **[U]**) | check card |
| [MAI-UI-2B](https://huggingface.co/Tongyi-MAI/MAI-UI-2B) | 2B | ScreenSpot-Pro 57.4. No per-size AndroidWorld number. | No MLX/GGUF build listed **[U]** | Apache-2.0 |
| Step-GUI-4B | 4B | ScreenSpot-v2 93.6, ScreenSpot-Pro 60.0 | **[U]** | **[U]** |
| Apple system model | — | Not benchmarked for UI | Foundation Models | built in |

Benchmarks are vendor-reported on Android/desktop. No per-model iOS numbers exist. What counts is our own measurement: the scripted tasks through the same core the app uses, with constrained replies (`docs/MODEL-EVAL.md`).

MLX is Metal-only, so it is foreground-only. Anything that must run in the background goes through llama.cpp on the processor (4.2).

### 4.4 Provider abstraction

One protocol, `ModelProvider`, with on-phone backends only by default. Evaluate [AnyLanguageModel](https://github.com/huggingface/AnyLanguageModel) (Apache-2.0; one API over Foundation Models, MLX, llama.cpp, Core ML) in Phase 0 instead of writing this.

On-phone is the default and the only thing wired up. The protocol leaves room for a home-machine or cloud backend if on-phone success rate disappoints. For scale: a small hosted model costs roughly $0.0004 per step at current list prices, about $0.04 per 100 steps.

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
| 3 sideloaded apps, 10 App IDs in 7 days | SideStore + Jarvis + JarvisRunner uses all three places. Extensions do not count as apps, but as App IDs. | With the Mac no place is lost to a store. One app instead of two would save another (2.1). |
| Increased-memory entitlement | A free account gets it through Xcode, AltStore or iloader; SideStore 0.7.0 drops it | Read the real limit at every start; never depend on it. |
| Apple blocks some free accounts for signing | "The provisioning profile is banned"; only another Apple ID helps | Use an Apple ID made for this. The scripts name the cause. |
| Developer disk image | The older form is gone after every restart; the newer one (iOS 26.4 on) stays until the next iOS update | Mounted by Xcode or by SideStore. Without a Mac a loopback VPN is needed; LocalDevVPN left the App Store, WireGuard replaces it. |
| Xcode needs a Mac | Cannot build on the phone | You have one. GitHub also builds both packages, unsigned, for a sideloading tool. |
| Developer Mode | Required | Settings → Privacy & Security |

A paid account ($99/yr) removes the 7-day cycle and the 3-app limit. It is the single cheapest reliability upgrade in this plan. Not required to start. The way in, step by step: `docs/INSTALL.md`.

---

## 6. Repository layout

```
PhoneOs/
├─ core/                       Rust workspace. All decision logic. Builds and tests on Linux.
│   ├─ jarvis-proto/           shared data types
│   ├─ jarvis-observe/         a11y tree compaction, prompt rendering, fingerprints
│   ├─ jarvis-safety/          confirm gates, deny list, caps, untrusted-text hygiene
│   ├─ jarvis-memory/          learned flows, profile, task log
│   ├─ jarvis-agent/           sans-IO session state machine, prompts, parser, router
│   ├─ jarvis-sim/             simulated phone + eval CLI (not shipped)
│   └─ jarvis-ffi/             UniFFI bindings → JarvisCore.xcframework
├─ project.yml                 XcodeGen spec; no .xcodeproj in git
├─ App/Jarvis/                 SwiftUI shell: all IO
│   ├─ SessionDriver           executes core effects, feeds back events
│   ├─ Runner/                 client for the XCUITest runner
│   ├─ Model/                  LiteRT-LM / llama.cpp / FoundationModels backends
│   ├─ Tools/                  EventKit, Contacts, HomeKit, MusicKit, Shortcuts bridge
│   ├─ Voice/                  wake word, STT, TTS, audio session keepalive
│   ├─ Intents/                App Intents, Action Button
│   └─ UI/                     chat, tasks, connections, settings, Live Activity
├─ Runner/JarvisRunner/        forked XCUITest runner + RPC server
├─ .github/workflows/          Linux: Rust fmt/clippy/test. macOS: manual build.
└─ docs/                       plan, architecture, checklist, spike guides
```

Why Rust for the core: the agent loop is a state machine with many edge cases (bad model output, stale screens, declined confirmations, budgets). Rust makes those states explicit and exhaustively matched, has no data races, and the whole core is deterministic and testable on Linux against recorded screens. The core does no IO, so it is driven identically by the Swift app and by the simulator.

## 7. Phases

Phases 1 to 6 were built without a phone, against a simulated phone, the iPhone simulator and real screen trees, because you asked not to wait. So Phase 0 is now the first thing to run on your iPhone, as one test inside the app, and its answers may change numbers, not the structure.

### Phase 0 — Spikes on the real phone

Each spike ends in a short result note in `docs/spikes/`.

| # | Question | Pass condition |
|---|---|---|
| S1 | Does a LoopCtrl / iCTRL runner install and run on iPhone 17 Pro Max, iOS 27.x, free Apple ID? | Tap, type, swipe, screenshot, tree in Safari, Settings, and one third-party app. Survives app switch. Documented restart steps after reboot. |
| S2 | Where can inference run while another app is in front? | Measured tok/s and time-per-step for options A–D in §4.2 with Gemma 4 E2B and Qwen3-VL-4B. One option under ~10 s per text step. |
| S3 | Memory budget without the paid entitlement | Largest model that loads and completes 50 steps without a jetsam kill. |
| S4 | Wake word + keepalive | "Hey Jarvis" detected from background for 8 h. Battery cost measured. Jarvis process still alive. |
| S5 | Runner vs. system UI | What happens on AutoFill bar, Face ID sheet, permission alerts, Control Center, display off. |
| S6 | Build pipeline | Unsigned `.ipa` from CI installs through SideStore, runner included. Or confirm a Mac is needed. |

If S1 fails on both runners: fall back to the ESP32 actuator or stop and reassess.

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

Audio-session keepalive, Live Activity with progress and stop, notifications for human-in-the-loop, pocket mode, task queue, resume after interruption.
Done when: a 5-minute multi-step task completes with Jarvis never in the foreground.

### Phase 5 — Reliability and speed

Vision fallback with set-of-marks, learned-flow record/replay, personal eval set (30 tasks you actually want), regression runs per model, model swap based on scores.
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
| iOS ends Jarvis behind the other app: too much processor time, too much memory, silent sound lost (call, CarPlay, audio reset) | High without pacing, medium with it | The task stops in the middle | Pacing per thread, memory counted before loading, state saved at every step, the next start says what happened and offers to go on |
| Steps on the phone are slower than published numbers suggest, or slow down with heat (21 to 25 % after 15 minutes on an A18 Pro) | Medium | Long tasks | Learned routines without the model, fewer new tokens per step, smaller model, longer pauses when warm |
| Apple blocks the Apple ID used for signing | Low to medium | Total until another ID is used | An Apple ID made for this; paid account |
| Free-account limits (3 apps, 7 days) | High | Friction | One command renews both apps; reminder on day 5; paid account |
| Face ID / passcode walls | Certain | Human needed | Notify-and-wait design |
| Heat and battery during long runs | Medium | Throttling | CPU thread cap, step pacing, charger for long tasks |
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
