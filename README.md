# Jarvis

Jarvis uses your iPhone for you. You type or say what you want ("turn on Dark Mode", "find the address in my notes and open it in Maps"), and it opens the apps, reads the screen, taps, types and scrolls until it is done.

- **It asks first.** Before it sends, pays, buys, deletes, posts or changes an account or a setting, it stops and shows you what it is about to do. Only a touch on this iPhone says yes. It never stores or types a password, a passcode or payment details.
- **What it sees stays on the iPhone.** Screens, your words and audio are not sent anywhere, except to what you switch on yourself: a model server you name, or another device of yours that you paired.
- **It is your own installation.** Jarvis works other apps through Apple's UI test framework, which the App Store does not allow. You sign it with your own Apple ID (a free one is enough) and renew it every 7 days.

**Install it: [docs/INSTALL.md](docs/INSTALL.md)**, with one command on a Mac or from two `.ipa` files. **Use it: [docs/GUIDE.md](docs/GUIDE.md).**

## Where it stands

Built and tested on Linux and in the iPhone simulator. **It has not run on a real iPhone yet**; one test in Jarvis (Control > Phone test) measures what only the phone can answer and writes one report ([docs/PHONE-TEST.md](docs/PHONE-TEST.md)), and what it cannot do is in [docs/spikes](docs/spikes/README.md). The model that decides runs on the iPhone too: Jarvis downloads it once (Control > On-device model). How fast it is there is part of the same test; a model server of your own also works. Open checks: [docs/QA.md](docs/QA.md).

## How it is made

| Where | What |
|---|---|
| `core/` | Rust: every decision, and none of the input or output. The task loop, the safety rules, memory, remote control, voice |
| `Shell/` | Swift: the iPhone app and the runner that reads the screen and taps |
| `docs/` | [Architecture](docs/ARCHITECTURE.md), [plan](docs/PLAN.md), [the runner](docs/JARVIS-RUNNER.md) |

Working on it: [CONTRIBUTING.md](CONTRIBUTING.md).
