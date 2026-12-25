# How the app looks: every screen on a picture

Looked at: 185 pictures of commit `d482f69` (iPhone SE with iOS 26, iPhone 18 Pro Max with iOS 27; normal text, the largest text size, Bold Text with Increase Contrast), 35 of `22010fa` (iPhone SE), recordings of UI tests of both systems, and every text in the source, read as somebody who has just installed the app. The pictures come from the screen gallery (`ScreenGalleryUITests`; `CONTRIBUTING.md` says where to find them and how a new screen gets its line). Contrast is computed from the colours (`PaletteTests`) and measured in the pictures (`PictureContrast`).

| Id | Severity | What | State |
|---|---|---|---|
| PIC-1 | high | Approval at a large text size: only the picture could be seen above Decline and Approve; the question, which is what the owner answers, was further down | fixed in `21b923b1` |
| PIC-2 | high | Every font had a fixed size: Larger Text did nothing | fixed in `7ef48d19` |
| PIC-3 | high | iOS 26: a run that started by itself closed the form the owner was typing in | fixed in `48b08b54` |
| PIC-4 | medium | The approval sheet came up at half height without its picture and grew a second later: Decline and Approve moved away under the finger | fixed in `7b83814f` |
| PIC-5 | medium | The edge of an empty field had 1.3:1, an icon of something unavailable 1.75 to 2.2:1 | fixed in `7ef48d19` |
| PIC-6 | medium | A button that could not be used looked like one that could | fixed in `7ef48d19` |
| PIC-7 | medium | The order in which VoiceOver reads the approval sheet: what will happen, where, the warnings, Decline, Approve. On iOS 26 the category still came before the question | fixed in `7ef48d19`, `48b08b54` |
| PIC-8 | medium | VoiceOver said nothing when a task ended, although its button (Stop) went away at that moment | fixed in `d745d175` |
| PIC-9 | medium | Buttons 16 to 34 points high: "Add a phrase", "Add a step", "Read answers aloud", the speed of the Live view | fixed in `7ef48d19`, `9b346f40` |
| PIC-10 | medium | A page that scrolled ran through the clock and under the back button | fixed in `21b923b1` |
| PIC-11 | medium | iOS's questions ("Delete this skill?") had no Cancel and cut their text when it was large | fixed in `9b346f40` |
| PIC-12 | medium | iOS 27: the button of the damaged-rules card could not be found by its name: the card gave its own to everything in it | fixed in `f6989ac1`, a test finds the next one (`48b08b54`) |
| PIC-13 | medium | No icon, no accent colour, a black flash at the start | fixed in `10634237` |
| PIC-14 | medium | The keyboard covered the tab bar and could not be put away: the owner was held on Ask until they sent something | fixed in `efda3a23` |
| PIC-15 | medium | The reason why a task was refused stood below the screen | fixed in `21b923b1` |
| PIC-16 | low | "STEP 2 OF 40" read as if 40 steps were coming; "Driving", "Replaying", "Listening" said nothing to a new user | fixed in `7ef48d19` |
| PIC-17 | low | The core's sentences as they are: "Cancelled by the owner.", "Step budget used up (40 steps)." | fixed in `a4a050b5` |
| PIC-18 | low | Apps on a small phone: "Guar-ded", "D-en-ie-d", ids cut in the middle | fixed in `21b923b1` |
| PIC-19 | low | "com.apple.mobilecal" where an app's name belongs | fixed in `21b923b1` |
| PIC-20 | low | The question was said twice, and the label "Outline of the screen" lay on the control that was outlined | fixed in `21b923b1` |
| PIC-21 | low | The pill said "Stopped" where the result said "Failed"; a task the owner stopped was red | fixed in `21b923b1` |
| PIC-22 | low | A task that never got to a step showed an empty phone and "0 steps" | fixed in `21b923b1` |
| PIC-23 | low | What was heard was cut off on a small phone | fixed in `21b923b1` |
| PIC-24 | low | A learned task listed "Tap the learned control" twice; now each step has its control's name | fixed in `9b346f40` |
| PIC-25 | low | "3 steps" above a list of two | fixed in `9b346f40` |
| PIC-26 | low | The Live view said "Live" after the end, pointed at a locked screen, cut its cursor's name at the edge and drew "W…" into narrow boxes | fixed in `9b346f40` |
| PIC-27 | low | "Standing by" over a task that was just started | fixed in `7b83814f` |
| PIC-28 | low | A form's error stayed beside a name that had just been typed | fixed in `48b08b54`, `25cda30f` |
| PIC-29 | low | Technical lines in the cards about damaged skills and workflows | fixed in `9b346f40` (behind "Details") |
| PIC-30 | low | The same thing under several names: routine and learned task, cell and row; and "Live Activity", which is Apple's word, for tasks on the lock screen | fixed in `f6989ac1`, `9b346f40` |
| PIC-31 | low | The app search at the largest text size cut names and ids, and finding nothing said nothing | fixed in `7360a4d8` |
| PIC-32 | low | Status dots stayed tiny beside large text; symbols did not stand on their line | fixed in `21b923b1` |

## Xcode's accessibility audit

It runs on every picture of the large iPhone (contrast, hit regions, descriptions, traits, elements that VoiceOver cannot reach). A finding fails the gallery's test, unless `ScreenChecks.accepted` lists it:

| Accepted | Why |
|---|---|
| The handle of a sheet, a switch lower than 44 points | iOS's own; the row around a switch has 44 |
| A hit region that is too small, on a text or a line that VoiceOver reads as one | not a control |

Its contrast is an estimate. What it reports is measured in the picture and counts below 4.5:1: of 141 texts it reported on the first pictures, none that was in sight was. Its two text-size parts are left out: they make the text of the running app larger, which scrolls the page and once ended the app inside iOS's own code (`_axAuditCheckDynamicTextSupport`, 25 December, iOS 26.7). The pictures at the largest size show what they look for, and `SourceRulesTests` finds a font that does not grow.

## Not looked at

- A light look: there is none. The app is dark by its design (`docs/PLAN.md`, 2.7), in every setting of the phone.
- A real iPhone. The pictures are from simulators; VoiceOver itself does not run there, only the order and the names it would read are checked.
