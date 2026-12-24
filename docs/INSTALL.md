# Installing Jarvis on your iPhone

Jarvis is two apps. **Jarvis** is the one you use. **JarvisRunner-Runner** ("the runner") reads the screen and taps for it; it has to run in the background while Jarvis works. You sign both yourself with your own Apple ID; a free one is enough.

> **Nothing here has been tried on an iPhone yet.** The steps come from Apple's documentation, the tools' own source code and other projects' reports. Where something is only expected, it says so.

## What you need

- An iPhone with iOS 26 or newer, and its passcode.
- An Apple ID. A free one signs for **7 days** at a time, allows **three** self-signed apps on the iPhone, and ten new app ids a week. Jarvis needs two of the three apps.
- Way A: a Mac with Xcode 26 or newer (Xcode 27 for iOS 27) and a cable. Way B: any computer, once, and a sideloading tool.

## Way A: one command on a Mac

1. Install Xcode from the App Store and open it once. Xcode > Settings > Accounts: press **+** and add your Apple ID.
2. Connect the iPhone with a cable, unlock it, tap **Trust**.
3. In Terminal, in the folder of this repository:

   ```
   Shell/scripts/install-on-iphone.sh
   ```

It checks everything first and tells you exactly what is missing. Then it builds, signs, installs both apps and starts the runner. When it stops, it says why and what to do; do that and run it again, it goes on from there. The first time, expect two stops:

- **Developer Mode.** On the iPhone: Settings > Privacy & Security > Developer Mode (at the very end; it appears once the iPhone has been connected to Xcode). Switch it on and restart. After the restart unlock, tap **Enable**, enter your passcode.
- **Trust.** Settings > General > VPN & Device Management > your Apple ID > **Trust**.

`--dry-run` shows the commands without running them.

## Way B: the `.ipa` files

1. On GitHub: Actions > ios-build > the newest green run > Artifacts > `jarvis-iphone` (if it is missing: `jarvis-iphone-xcode26`). Unzip it: two `.ipa` files.
2. Install [SideStore](https://docs.sidestore.io) as its own guide says (a computer once, and the free LocalDevVPN app). AltStore works the same way. SideStore is itself one of the three apps, so nothing else fits.
3. Install `Jarvis-unsigned.ipa`, then `JarvisRunner-unsigned.ipa`, with the **same** tool and Apple ID. Leave the bundle ids as the tool suggests: the two apps find each other by them.
4. Developer Mode and Trust, as in way A. If Developer Mode is not in the list, `pymobiledevice3 amfi reveal-developer-mode` makes it appear (the tool from "After a restart").
5. Do "After a restart", way B, once: the runner needs it the first time too.

## First start

Way A does steps 1 and 2 for you.

1. Open **JarvisRunner-Runner** on the Home Screen. If the iPhone asks for your passcode, enter it: you allow the runner to see the screen and tap.
2. The runner goes to the background, and Jarvis opens by itself. If the runner's screen stays in front instead, swipe up to the Home Screen and wait half a minute.
3. In Jarvis: Apps > Connections. **Runner: Connected** means that it works. Jarvis finds the runner by itself; you never enter anything.

Leave the runner open in the background. Closing it in the app switcher stops it; open it again to start it.

## Every 7 days

The signature runs out, and then neither app opens. Your settings stay.

- **Way A:** connect the iPhone and run `Shell/scripts/install-on-iphone.sh --refresh`. The script says until when it is signed.
- **Way B:** with LocalDevVPN switched on, refresh all apps in SideStore.

## After a restart of the iPhone

A restart removes the developer files (the "developer disk image") that the runner needs.

- **Way A:** connect the iPhone and run `Shell/scripts/install-on-iphone.sh --start`.
- **Way B:** connect it to any computer (Windows, Linux or Mac, online) that has [pymobiledevice3](https://doronz88.github.io/pymobiledevice3/latest/installation/) and run `pymobiledevice3 mounter auto-mount`. Then open the runner as in "First start".

## What the messages mean

| You see | It means | Do this |
|---|---|---|
| "Untrusted Developer", or the script says the iPhone does not trust you | You have not confirmed your own certificate | Trust, above |
| "Developer Mode required" | iOS does not start self-signed apps yet | Developer Mode, above |
| The app closes at once, or "no longer available" | The 7 days are over | Every 7 days |
| The runner opens and closes again | The developer files are missing (restart, iOS update), or this iOS closes a runner that is started this way | After a restart; if it stays: `install-on-iphone.sh --start --through-xcode` |
| "This runner cannot find its Jarvis" | The two apps were signed by different tools, or an id was changed by hand | Install both again, same tool, ids untouched |
| "The runner cannot listen" | Another app uses its port | Close other apps; it keeps trying |
| Jarvis: "Not started yet", "Not running" | No runner is running | Open the runner |
| Jarvis: "Not recognised" | Jarvis has the key of an earlier runner, or the apps are from different builds | Open the runner; if it stays, install both again |
| "maximum number of apps" | Three self-signed apps are installed | Delete one |
| "maximum App ID limit" | Ten new ids in a week | Use the id you had, or wait up to 7 days |

Anything else: send the script's log and what `Shell/scripts/device-facts.sh` prints.

## Not tried on an iPhone

That the runner starts by its icon, and by the script; that it stays open with a free Apple ID; that it survives the lock screen; that Jarvis gets its key and connects; that SideStore signs the runner so that it runs; that `--refresh` gives 7 new days. In which order to try them, and what to write down: [S6](spikes/S6-build.md), then [S1](spikes/S1-runner.md).
