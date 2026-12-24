# Phase 0 spikes

These six spikes decide whether Jarvis is buildable on your phone. Do them in the order below. Each one ends with a filled-in results table that you send back. No product code is written until S1 and S2 pass (PLAN.md section 7).

Setup assumed throughout: iPhone 17 Pro Max, iOS 27.x, free Apple ID, a Mac with Xcode. Runner background is in `docs/RUNNER.md`.

## Order and time

| Order | Spike | Question | Time | Needs |
|---|---|---|---|---|
| 1 | [S6 build](S6-build.md) | Do Jarvis and its runner get onto the phone (one command on a Mac; `.ipa` files)? | About 1 h | Mac, phone, cable |
| 2 | [S1 runner](S1-runner.md) | Does Jarvis's runner start, stay alive, and drive other apps? | 1 to 2 h, plus overnight | Output of S6 |
| 3 | [S5 system UI](S5-system-ui.md) | What does the runner see on system screens? | 1 h | S1 running |
| 4 | [S2 inference](S2-inference.md) | Where can the model run while another app is in front? | Half a day, plus the harness app (written later) | Harness app |
| 5 | [S3 memory](S3-memory.md) | How big a model survives without the paid entitlement? | 2 h, plus harness | Harness app, S2 numbers |
| 6 | [S4 wake word](S4-wake-word.md) | Does Jarvis hear you, how often is it wrong, what does listening cost? | 1 h, and two days of normal use | The app |
| 7 | [S7 away mode](S7-away-mode.md) | Can the phone look off, stay unlocked, and still be driven? | 1 h, plus 8 h wait | S1 running, harness app, S4 |
| 8 | [S8 locked](S8-locked.md) | What happens when the side button is pressed, and what gets back in? | 2 h, plus overnight | S1 running, harness app |

S6 is first because S1 depends on a working install path. S2 and S3 need a harness app that does not exist yet. Do S6, S1 and S5 now, then wait for the harness.

Total hands-on time: about 8 hours, plus the 8 hour soak in S4.

## What to send back

For each spike, send the filled results table from that guide, plus:

- The exact iOS version (Settings, General, About, iOS Version) and the model name.
- Screenshots or short screen recordings where the guide asks.
- For anything that failed: the exact error text, copied, and what you pressed just before it.
- Anything that was different from the guide, even small. The guides cannot be checked against a device yet.

Put results in `docs/spikes/results/<spike>.md` or paste them into the chat. Do not paste Apple ID passwords, pairing files, or keys.

## Rules

- Do not turn on automatic iOS updates and do not update iOS during Phase 0. Results are tied to one version.
- Write down the version of every third-party tool you install (iloader, pymobiledevice3, LoopCtrl or iCTRL, with the date).
- If a step in a third-party README no longer matches what you see, follow the tool's README and tell us what changed.
- A failure is a result. Record it and move on.

## Links

- LoopCtrl: https://github.com/Souitou-iop/LoopCtrl
- iCTRL: https://github.com/OpenMinis/iCTRL
- PhoneAgent: https://github.com/rounak/PhoneAgent
- SideStore: https://github.com/SideStore/SideStore (docs linked from its README)
- iloader: https://iloader.app
- pymobiledevice3: https://github.com/doronz88/pymobiledevice3
- LocalDevVPN, which LoopCtrl's README names, left the App Store in December 2026; WireGuard or Clash Mi replace it (`docs/research/iphone/runner-alone.md`)
