# App icon and launch screen

`icon.py` draws the icon and writes it into `App/Jarvis/Assets.xcassets` (light, dark, tinted; 1024 px each). `python3 icon.py --candidates DIR` draws every candidate again, in the sizes a phone shows. It needs Pillow.

![The three candidates: pointer, letter, target](icon-candidates.png)

Each row: Home Screen (twice), Spotlight, Settings and notification size, then the dark and the tinted version.

| Candidate | For | Against |
|---|---|---|
| **Pointer** (chosen) | Says what the app does: something works the phone for you. It is the pointer the owner sees in the Live view and around the approval picture, in the same colours. | The phone's outline is thin at notification size; the pointer carries it there. |
| Letter | The clearest at every size; the dot is the app's status dot. | Says nothing about what the app does. |
| Target | The outline Jarvis draws around the control it asks about. | Reads as a banknote or a camera. |

The colours are the app's own (`App/Jarvis/Design/Theme.swift`): graphite, a light edge, and orange, which in the app only ever means "Jarvis is acting". In the icon Jarvis is.

The launch screen is the ground colour of the first screen (`LaunchBackground`, the same value as `Theme.ground`), so nothing flashes or moves when the app has drawn itself. Apple asks for no text or logo there.
