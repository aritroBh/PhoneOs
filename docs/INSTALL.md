# Installing Jarvis on your iPhone

Jarvis is two apps: **Jarvis** itself, and **JarvisRunner-Runner** ("the runner"), which reads the screen and taps for it in the background. You sign both yourself with an Apple ID; a free one is enough.

> **Nothing here has been tried on an iPhone yet**: not the signing, not the start of the runner, not that it stays open, not the renewal. It comes from Apple's documentation, the tools' source code and other projects' reports. Try first: [S6](spikes/S6-build.md), then [S1](spikes/S1-runner.md).

## What you need

- An iPhone with iOS 26 or newer, its passcode, and a cable.
- **A second Apple ID, only for signing** (from account.apple.com; the iPhone keeps yours): Apple blocks some free ones since July 2026. A free one signs for **7 days** and allows **three** such apps on an iPhone; Jarvis needs two. Use it with one tool on one computer: a second one makes the first one's apps stop opening.
- Way A: a Mac with Xcode (for iOS 27: Xcode 27, an Apple chip and macOS 26.6).
- Way B: any computer with [pymobiledevice3](https://doronz88.github.io/pymobiledevice3/latest/installation/), a free Terminal tool, and a GitHub account.

## Way A: one command on a Mac

1. Install Xcode from the App Store, open it, let it install **iOS**. Then Xcode > Settings > Accounts > **+**: add the Apple ID.
2. Connect the iPhone with a cable, unlock it, tap **Trust**.
3. Open Terminal (Command-Space, type `Terminal`, Return), paste this and press Return:

   ```
   git clone -b claude/eloquent-cray-rbcrsg https://github.com/aritroBh/PhoneOs ~/PhoneOs
   ~/PhoneOs/Shell/scripts/install-on-iphone.sh
   ```

When it stops, do what it says, then paste the last line again. The first time, expect four stops:

- **Rust is missing.** Paste the command it shows.
- **Developer Mode.** On the iPhone: Settings > Privacy & Security > Developer Mode (at the very end): switch it on, restart, unlock, tap **Enable**, enter your passcode. Then Settings > Developer: switch on **Enable UI Automation**.
- **It is not known who signs.** Xcode opens; pick your name there, as the script says.
- **Trust** ("Untrusted Developer"), after building for 10 to 30 minutes. On the iPhone: Settings > General > VPN & Device Management > the Apple ID > **Trust**.

## Way B: the `.ipa` files and iloader

1. Sign in at GitHub. [Actions](https://github.com/aritroBh/PhoneOs/actions) > ios27 > the newest run > "Artifacts", at the bottom: `jarvis-iphone-…` (none: an older run, or ios-build > the newest green one). Unzip it: two `.ipa` files (23 MB).
2. Install iloader (Windows, Linux or Mac) from [iloader.app](https://iloader.app) and nowhere else; Windows needs iTunes for it. (SideStore 0.7.0 and AltStore may refuse the runner.) Connect the iPhone with a cable, unlock it, tap **Trust**. Sign in to iloader with the Apple ID.
3. With iloader install `Jarvis-unsigned.ipa`, then `JarvisRunner-unsigned.ipa`. Leave its settings as they are: the two apps find each other by their bundle ids.
4. Developer Mode, Enable UI Automation and Trust, as in way A. If Developer Mode is not in the list: `pymobiledevice3 amfi reveal-developer-mode`. Then "When the runner closes again at once", way B: needed the first time too.

## First start

The iPhone must be online: Apple checks new signatures. On a Mac, quit iPhone Mirroring: it would take the question for the passcode. Way A does step 1 for you, except the passcode.

1. Open **JarvisRunner-Runner** on the Home Screen. If the iPhone asks for your passcode, enter it within a minute: that lets the runner see the screen and tap. It goes to the background by itself, and Jarvis opens. (It asks again after a restart, an installation, or 8 hours.)
2. Jarvis leads you through the rest: the runner, a model (2 to 3 GB), a first task. [How to use it](GUIDE.md).

Leave the runner open in the background; closing it in the app switcher stops it. **Holding both volume buttons ends it at any time.** Then, once: Control > [Phone test](PHONE-TEST.md). In 20 minutes it finds out what this iPhone lets Jarvis do.

## Every 7 days, better on day 5

Then the signature runs out and neither app opens; your settings stay. First [a backup](#before-you-change-the-apple-id), then:

- **Way A:** connect and unlock the iPhone; in Terminal: `~/PhoneOs/Shell/scripts/install-on-iphone.sh --refresh`
- **Way B:** connect it, install both files again with iloader, open the runner.

## Before you change the Apple ID

Signed with another one, Jarvis starts empty. While the old one still opens: Control > **Backup** > **Make the backup**; keep the file outside Jarvis. In the new one: Control > Backup > **Restore a backup**. Make one now and then: once Jarvis no longer opens, it is too late.

## When the runner closes again at once

Open it again, with Enable UI Automation on, and enter the passcode in time. No help? Then the "developer disk image" it needs is gone: after an iOS update (before iOS 26.4: after every restart).

- **Way A:** connect and unlock the iPhone; in Terminal: `~/PhoneOs/Shell/scripts/install-on-iphone.sh --start` (after an iOS update, update Xcode first). If need be add `--through-xcode`.
- **Way B:** connect and unlock it; online, in Terminal (Windows: PowerShell): `pymobiledevice3 mounter auto-mount`. Open the runner. After an iOS update there may be none for a week.

## After an iOS update

The iPhone has restarted, so open the runner. Does it close again at once? Follow the section above. Still no runner? Install both apps again, as under "Every 7 days"; with the same Apple ID your settings stay. Jarvis says that iOS was updated when the runner does not answer afterwards, and Control > Setup has the same steps. Before the next update: [Using Jarvis](GUIDE.md#before-an-ios-update).

## What the messages mean

| You see | What it is, and what to do |
|---|---|
| Profile is banned, 0xe8008024 | Apple blocked this Apple ID. If Jarvis still opens, [make a backup](#before-you-change-the-apple-id). Then delete both apps and sign with another one. |
| An app closes at once, no longer available, 0xe8008018 | The 7 days are over, or the Apple ID was used elsewhere: "Every 7 days". |
| The runner stays in front | iOS has not let it work yet. Go to the Home Screen, wait half a minute. Is Enable UI Automation on, iPhone Mirroring closed? |
| Not started yet, Not running, Not answering, Not recognised; Jarvis did not open | The runner is closed or asleep, or the two apps have lost each other. Open the runner, tap Open Jarvis there. |
| iOS was updated | The runner has not answered since: [After an iOS update](#after-an-ios-update). |
| Stopped by iOS, The runner could not start, Has a problem | Both volume buttons were held, or iOS ended it. Close the runner in the app switcher, open it again. |
| Cannot find its Jarvis, Another version | Different tools, ids or builds. Install both again, ids untouched. |
| Stuck | An app does not answer the runner. Go to the Home Screen, then to Jarvis. |
| The runner is kept busy, The runner cannot listen | Another app calls it, or has its place. Close apps you do not know. |
| Anything else | Send the exact words, in way A also the log the script names. |
