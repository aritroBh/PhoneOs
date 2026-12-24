# Installing Jarvis on your iPhone

Jarvis is two apps. **Jarvis** is the one you use. **JarvisRunner-Runner** ("the runner") reads the screen and taps for it; it has to run in the background while Jarvis works. You sign both yourself with an Apple ID; a free one is enough.

> **Nothing here has been tried on an iPhone yet**: not that the runner starts by its icon or by the script, that it stays open with a free Apple ID and survives the lock screen, that Jarvis connects to it, that iloader signs it so that it runs, or that `--refresh` gives 7 new days. The steps come from Apple's documentation, the tools' source code and other projects' reports. What to try in which order: [S6](spikes/S6-build.md), then [S1](spikes/S1-runner.md).

## What you need

- An iPhone with iOS 26 or newer, and its passcode.
- **An Apple ID made only for signing**: since July 2026 Apple blocks some free ones for it. A free one signs for **7 days** at a time and allows **three** self-signed apps on the iPhone; Jarvis needs two. Use it with one tool on one computer; a second one makes the apps of the first stop opening. Under another Apple ID, Jarvis is a new app with empty settings: [make a backup first](#before-you-change-the-apple-id).
- Way A: a Mac with Xcode, and a cable. For iOS 27: Xcode 27, on a Mac with Apple silicon and macOS 26.6. Way B: any computer, and a cable.

## Way A: one command on a Mac

1. Install Xcode from the App Store and open it once. Xcode > Settings > Accounts: press **+** and add the Apple ID.
2. Connect the iPhone with a cable, unlock it, tap **Trust**.
3. In Terminal, in the folder of this repository:

   ```
   Shell/scripts/install-on-iphone.sh
   ```

It says exactly what is missing, then builds, signs, installs both apps and starts the runner. When it stops, it says why and what to do; do that and run it again. (`--dry-run` only shows the commands.) The first time, expect two stops:

- **Developer Mode.** On the iPhone: Settings > Privacy & Security > Developer Mode (at the very end; it appears once the iPhone has been connected to Xcode). Switch it on and restart. After the restart unlock, tap **Enable**, enter your passcode.
- **Trust.** Settings > General > VPN & Device Management > the Apple ID > **Trust**.

## Way B: the `.ipa` files and iloader

1. On GitHub: Actions > ios27 > the newest run that has the artifact `jarvis-iphone` (if there is none: Actions > ios-build > the newest green run > `jarvis-iphone-xcode26`). Unzip it: two `.ipa` files.
2. On any computer (Windows, Linux or Mac) install iloader, from [iloader.app](https://iloader.app) and nowhere else; Windows needs iTunes for it. Connect the iPhone with a cable, unlock it, tap **Trust**. In iloader, sign in with the Apple ID.
3. With iloader install `Jarvis-unsigned.ipa`, then `JarvisRunner-unsigned.ipa`. Leave its settings as they are: the two apps find each other by their bundle ids.
4. Developer Mode and Trust, as in way A. If Developer Mode is not in the list, `pymobiledevice3 amfi reveal-developer-mode` makes it appear (the tool from "After a restart").
5. Do "After a restart", way B, once: the runner needs it the first time too.

Other tools: SideStore 0.7.0 and AltStore refuse the runner. SideStore's Nightly build takes it and renews on the iPhone itself, but it is the third of the three apps and needs a VPN app (WireGuard; LocalDevVPN, which its guide names, left the App Store in December 2026).

## First start

Way A does steps 1 and 2 for you. The iPhone must be online: iOS checks a new signature with Apple.

1. Open **JarvisRunner-Runner** on the Home Screen. If the iPhone asks for your passcode, enter it within a minute: you allow the runner to see the screen and tap.
2. The runner goes to the background by itself, and a little later Jarvis opens. If it stays in front, swipe up to the Home Screen and wait half a minute.
3. In Jarvis: Apps > Runner and model. **Runner: Connected** means that it works. Jarvis finds the runner by itself; you never enter anything.

Leave the runner open in the background; closing it in the app switcher stops it. While it runs, iOS shows "Automation Running". **Holding both volume buttons ends it at any time.**

## Every 7 days, better on day 5

Then the signature runs out and neither app opens. Your settings stay.

- **Way A:** connect the iPhone and run `Shell/scripts/install-on-iphone.sh --refresh`. The script says until when it is signed.
- **Way B:** connect the iPhone and install both files again with iloader.

## Before you change the Apple ID

To iOS, a Jarvis signed with another Apple ID is another app: it starts without your skills, workflows, learned routines, settings and past tasks. Take them along while the old one still opens:

1. In the old Jarvis: Control > **Backup**. Choose a passphrase, tap **Make the backup**, save the file in Files or on a computer.
2. Sign and install both apps with the new Apple ID.
3. In the new Jarvis: Control > Backup > **Restore a backup**, or "You used Jarvis before?" on its first page. Skills and workflows arrive switched off; the list after the restore has a switch for each.

**Make one now and then, also without a reason.** Once Jarvis no longer opens (the 7 days are over and Apple has blocked the account, or the phone broke), nothing can be taken out of it. What is not in the file, and why, stands on the same page: which apps you allowed, paired devices, the model.

## After a restart of the iPhone

A restart usually removes the developer files (the "developer disk image") that the runner needs; it then closes again at once.

- **Way A:** connect the iPhone and run `Shell/scripts/install-on-iphone.sh --start`.
- **Way B:** connect it to any computer (Windows, Linux or Mac, online) that has [pymobiledevice3](https://doronz88.github.io/pymobiledevice3/latest/installation/) and run `pymobiledevice3 mounter auto-mount`. Then open the runner as in "First start".

## What the messages mean

| You see | It means | Do this |
|---|---|---|
| "Untrusted Developer", "Developer Mode required" | iOS does not start self-signed apps yet | Trust, Developer Mode (above) |
| "Profile is banned", 0xe8008024 | Apple blocked this Apple ID for signing | [Backup](#before-you-change-the-apple-id) if Jarvis still opens, then sign with another Apple ID |
| The app closes at once | The 7 days are over, or another tool signed with the same Apple ID (0xe8008018) | Every 7 days |
| The runner closes again | The developer files are missing (restart, iOS update), or iOS closes a runner started this way | After a restart; if it stays: `install-on-iphone.sh --start --through-xcode` |
| "Cannot find its Jarvis" | Signed by different tools, or an id was changed | Install both again, ids untouched |
| "Not started yet", "Not running", "Not recognised" | No runner, or one with another key | Open the runner |
| "Another version" | Two apps from different builds | Install both again |

Anything else: send the script's log and what `Shell/scripts/device-facts.sh` prints.
