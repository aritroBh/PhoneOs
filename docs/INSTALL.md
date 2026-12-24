# Installing Jarvis on your iPhone

Jarvis is two apps. **Jarvis** is the one you use. **JarvisRunner-Runner** ("the runner") reads the screen and taps for it; it has to run in the background while Jarvis works. You sign both yourself, instead of the App Store, with an Apple ID; a free one is enough.

> **Nothing here has been tried on an iPhone yet**: not the signing, not the start of the runner, not that it stays open, not the renewal. The steps come from Apple's documentation, the tools' source code and other projects' reports. What to try first: [S6](spikes/S6-build.md), then [S1](spikes/S1-runner.md).

## What you need

- An iPhone with iOS 26 or newer, its passcode, and a cable.
- **A second Apple ID, only for signing** (made at account.apple.com; the iPhone itself keeps yours): since July 2026 Apple blocks some free ones. A free one signs for **7 days** at a time and allows **three** such apps on an iPhone; Jarvis needs two. Use it with one tool on one computer: a second one makes the apps of the first stop opening. Under another Apple ID, Jarvis is a new app and starts empty: [make a backup first](#before-you-change-the-apple-id).
- Way A: a Mac with Xcode. For iOS 27: Xcode 27, on a Mac with an Apple chip (M1 or newer) and macOS 26.6.
- Way B: any computer with [pymobiledevice3](https://doronz88.github.io/pymobiledevice3/latest/installation/) (a free tool, typed into a Terminal window), and a GitHub account.

## Way A: one command on a Mac

1. Install Xcode from the App Store, open it, let it install **iOS**. Xcode > Settings > Accounts: press **+** and add the Apple ID.
2. Connect the iPhone with a cable, unlock it, tap **Trust**.
3. Open Terminal (Command-Space, type `Terminal`, Return), paste this and press Return:

   ```
   git clone -b claude/eloquent-cray-rbcrsg https://github.com/aritroBh/PhoneOs ~/PhoneOs
   ~/PhoneOs/Shell/scripts/install-on-iphone.sh
   ```

When it stops, it says why and what to do: do that, then paste the last line again. The first time, expect four stops:

- **Rust is missing.** Paste the command it shows.
- **Developer Mode.** On the iPhone: Settings > Privacy & Security > Developer Mode (at the very end): switch it on, restart, unlock, tap **Enable**, enter your passcode.
- **It is not known who signs.** Xcode opens; pick your name there, as the script says. If macOS then asks for your password for "codesign": enter the one of the Mac, **Always Allow**.
- **Trust** ("Untrusted Developer"). On the iPhone: Settings > General > VPN & Device Management > the Apple ID > **Trust**.

## Way B: the `.ipa` files and iloader

1. Sign in at GitHub. [Actions](https://github.com/aritroBh/PhoneOs/actions) > ios27 > the newest run; under "Artifacts", at the bottom, click `jarvis-iphone-` with a number. Unzip it: two `.ipa` files. None there: an older run, or ios-build > the newest green run.
2. Install iloader (Windows, Linux or Mac), from [iloader.app](https://iloader.app) and nowhere else; Windows needs iTunes for it. (SideStore 0.7.0 and AltStore may refuse the runner.) Connect the iPhone with a cable, unlock it, tap **Trust**; in iloader, sign in with the Apple ID.
3. With iloader install `Jarvis-unsigned.ipa`, then `JarvisRunner-unsigned.ipa`. Leave its settings as they are: the two apps find each other by their bundle ids.
4. Developer Mode and Trust, as in way A. If Developer Mode is not in the list: `pymobiledevice3 amfi reveal-developer-mode`. Then "After a restart", way B, needed the first time too.

## First start

Way A does step 1, except the passcode. The iPhone must be online: Apple checks new signatures.

1. Open **JarvisRunner-Runner** on the Home Screen. If the iPhone asks for your passcode, enter it within a minute: that lets the runner see the screen and tap. It then goes to the background by itself, and Jarvis opens.
2. Jarvis leads you through the rest: the runner, a model (2 to 3 GB), a first task. Later, Apps > Runner and model says how both are.

Leave the runner open in the background; closing it in the app switcher stops it. **Holding both volume buttons ends it at any time.**

**Then the phone test**, once: Control > Phone test > Start. In about 20 minutes, five of them yours, it measures what this iPhone lets Jarvis do and writes a report to share ([PHONE-TEST.md](PHONE-TEST.md)).

## Every 7 days, better on day 5

Then the signature runs out and neither app opens. Your settings stay.

- **Way A:** connect and unlock the iPhone. In Terminal: `~/PhoneOs/Shell/scripts/install-on-iphone.sh --refresh`.
- **Way B:** connect the iPhone, install both files again with iloader, open the runner.

## Before you change the Apple ID

To iOS, a Jarvis signed with another Apple ID is another app: it starts without your skills, workflows, learned routines, settings and past tasks. Take them along while the old one still opens:

1. In the old Jarvis: Control > **Backup**. Choose a passphrase, tap **Make the backup**, save the file in Files or on a computer.
2. Sign and install both apps with the new Apple ID.
3. In the new Jarvis: Control > Backup > **Restore a backup**, or "You used Jarvis before?" on its first page. Skills and workflows arrive switched off; the list after the restore has a switch for each.

**Make one now and then, also without a reason.** Once Jarvis no longer opens (the 7 days are over and Apple has blocked the account, or the phone broke), nothing can be taken out of it. What is not in the file, and why, stands on the same page: which apps you allowed, paired devices, the model.

## After a restart of the iPhone

Open the runner. If it closes at once, the restart has removed the "developer disk image" it needs:

- **Way A:** connect and unlock the iPhone. In Terminal: `~/PhoneOs/Shell/scripts/install-on-iphone.sh --start`.
- **Way B:** connect and unlock it. In Terminal (Windows: PowerShell), online: `pymobiledevice3 mounter auto-mount`. Then open the runner.

## What the messages mean

| You see | It means | Do this |
|---|---|---|
| "Profile is banned", 0xe8008024 | Apple blocked this Apple ID for signing | If Jarvis still opens, [make a backup](#before-you-change-the-apple-id). Then delete both apps and sign with another |
| An app closes at once, "no longer available" | 7 days are over, or the Apple ID signed elsewhere (0xe8008018) | Every 7 days |
| The runner closes again | No developer disk image, or iOS has ended it | After a restart. If it stays, way A: add `--through-xcode` to that command; way B: no remedy yet |
| The runner stays in front | iOS has not allowed it to work | Swipe up to the Home Screen, wait half a minute. Else switch on Settings > Developer > Enable UI Automation, close iPhone Mirroring on the Mac, open the runner again |
| "Stopped by iOS" | By both volume buttons, or by iOS itself | Close the runner in the app switcher, open it again |
| "Cannot find its Jarvis", "Another version" | Different tools, ids or builds | Install both again, ids untouched |
| "Not started yet", "Not running", "Not recognised" | No runner, or one with another key | Open the runner; tap Open Jarvis there |
| "The runner is kept busy" | Another app keeps calling it | Close apps you do not know |
| "Stuck" | An app does not answer it | Go to the Home Screen, then to Jarvis |

Anything else: send the exact words, and in way A the log that the script names.
