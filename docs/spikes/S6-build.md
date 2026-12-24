# S6: Build and install

Question: do Jarvis and its runner get onto the iPhone with a free Apple ID: from a Mac with one command, and as `.ipa` files through a sideloading tool?

Do this first; S1 needs the installed apps. The guide is `docs/INSTALL.md`; follow it word for word and write down where it is wrong. Time: about an hour, most of it waiting.

## Part A: from the Mac

1. Before anything else, save what this Mac says: `Shell/scripts/device-facts.sh > ~/Desktop/device-facts.txt`.
2. Run `Shell/scripts/install-on-iphone.sh`. Each time it stops, copy the text after "Stopped:", do what it says, run it again.
3. Write down the table below. Then run it once more without changing anything: does it say "Nothing changed since the last build" and end well?
4. On the day after, run it with `--refresh`. Write down both "Signed until" dates: a new one, or the old one again?

| Write down | Result |
|---|---|
| iPhone model, iOS version, Xcode version | |
| Every "Stopped:" text, in order | |
| Did a step ask for something the script did not mention? | |
| Bundle ids it chose (`Shell/Config/Local.xcconfig`; leave the team id out) | |
| Both apps on the Home Screen; what are they called under their icons? | |
| Last lines of the script: did the runner open Jarvis? | |
| "Signed until", first run | |
| "Signed until", after `--refresh` | |
| Slots used of 3 (Settings > General > VPN & Device Management) | |

## Part B: the `.ipa` files (needs a free slot: delete both apps first)

5. Download `jarvis-iphone` from the newest green `ios-build` run and install both files with SideStore, as in the guide. Write down which VPN app you used and whether its steps were right: they come from other users, not from SideStore's guide.
6. If a file is refused, copy the text. If the runner installs and closes at once, go on with S1 step 2; it may only lack the developer disk image.

| Write down | Result |
|---|---|
| SideStore version; both files accepted? | |
| Bundle id of each app after signing (SideStore > the app > details) | |
| Jarvis opens? | |
| The runner's screen after opening it: which title? ("This runner cannot find its Jarvis" means the ids do not fit) | |

## Pass / fail

Pass: both apps are installed by part A, and the script ended with the runner having opened Jarvis. Part B decides whether a Mac is needed at all.

If it fails: send the "Stopped:" text, the newest file in `Shell/build/iphone/logs`, and `device-facts.txt`. Not more than two tries in a row at the same step.
