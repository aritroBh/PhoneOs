# QA: active to-do list

Started 2026-12-24. One line per check. What was built, and every past review, is in `docs/CHECKLIST.md`.

Status: **open** (nobody on it), **running**, **pass** (with the commit or run that shows it), **fail** (with what happened), **phone** (needs the owner's iPhone; nothing here can stand in for it).

## Now

| # | Check | Status |
|---|---|---|
| N1 | Linux checks green on the newest commit (`core`, `shell`) | running |
| N2 | The three simulator machines green on one commit | running; last green: `ec56065`, 79 passed, 0 failed, 1 skipped (one machine, before the split) |
| N3 | The app and its runner compile for a real iPhone; two `.ipa` files come out | running (first time ever tried) |
| N4 | Pass 41's six findings fixed: a right-to-left digit inside a word (high), a risk word lost in a cut label, a warning about the wrong control, sentences in an app's name, a broken amounts heading, a lost "and press Return" | open |
| N5 | Run 177: a test ended with "signal term" while the previous app was being stopped | open; did not come back in the four runs since; crash reports are now kept |
| N6 | Run 181: no sign-in alert, probe P13e at its time limit, `searchd` crashed on the simulator | open; both tests passed in the next two runs |

## Installing on the phone

| # | Check | Status |
|---|---|---|
| I1 | One command on a Mac builds, signs with a free Apple ID, installs both apps and starts the runner | open |
| I2 | The unsigned `.ipa` files install through a sideloading tool | phone |
| I3 | The runner starts by tapping its icon, without a Mac | phone |
| I4 | Another bundle id than `dev.jarvis.app` works everywhere (free accounts need their own) | open |
| I5 | The guide is followed word for word by someone who has not seen it | open |

## First run

| # | Check | Status |
|---|---|---|
| F1 | A fresh install says what is missing (runner, model, permissions) and each line can be fixed from there | open |
| F2 | Nothing asks for a permission before it is needed; refusing one leaves the rest working | open |
| F3 | A task started with no model or no runner says so in one sentence and does nothing | open |

## Model on the phone

| # | Check | Status |
|---|---|---|
| M1 | A real model runs inside the core on Linux and passes the scripted tasks through the same code the app uses | open |
| M2 | Which model: measured pass rate on the 36 tasks with constrained replies on | running |
| M3 | The fixed part of the prompt is evaluated once, not at every step (counted) | open |
| M4 | A download is checked against its SHA-256; a wrong, cut or swapped file is never loaded; a stopped download goes on later | open |
| M5 | Not enough memory, storage or battery: said before, not found out by a crash | open |
| M6 | Stop during a long prompt ends the call at once | open |
| M7 | Apple's built-in model as a second choice, with a clear reason where it is not available | open |
| M8 | Seconds per step on the phone; heat over a 10-minute task | phone |

## Working while another app is in front

| # | Check | Status |
|---|---|---|
| B1 | Jarvis keeps running in the background for as long as a task runs, and not longer | open |
| B2 | A phone call, Siri or another app's sound interrupts: Jarvis goes on afterwards or says that it cannot | open |
| B3 | Live Activity: step count and Stop; never the task's words, the question or screen text on the lock screen | open |
| B4 | A question while Jarvis is behind another app reaches the owner (notification, Live Activity) | open |
| B5 | A 5-minute task with Jarvis never in front | phone |

## Native tools and Shortcuts

| # | Check | Status |
|---|---|---|
| T1 | Calendar, reminders, contacts, alarms: create, read, refuse; wrong dates and time zones | open |
| T2 | A tool that sends, deletes or changes asks like the screen would; its result is data, not an instruction | open |
| T3 | A Shortcut runs only when the owner put it on the list; its answer cannot be forged by another app | open |
| T4 | Opening a link or using a tool with no known app asks the first time | open |

## Safety gate and the question

| # | Check | Status |
|---|---|---|
| S1 | Pass 42 on the fixes of pass 41 | open |
| S2 | Risk words in the languages the owner may meet: German, French, Spanish, Italian, Portuguese, Dutch, and more | open |
| S3 | The new surfaces attacked together: tools, links into the app, the model file, the runner that serves by itself | open |
| S4 | The independent flow checker with the new actions in its alphabet | open |
| S5 | Number of questions in the scripted tasks before and after every change | open |

## Voice

| # | Check | Status |
|---|---|---|
| V1 | Both voice UI tests | pass (`fbff943` and `ec56065`) |
| V2 | Listening while another app is in front: only when switched on, stops when switched off, locked or interrupted | open |
| V3 | "Hey Jarvis" recognised, and not recognised in ordinary speech, measured on recordings | open |
| V4 | Eight hours of listening: battery, still alive | phone |

## Screens

| # | Check | Status |
|---|---|---|
| U1 | A picture of every screen, at normal and at the largest text size, looked at one by one | open |
| U2 | VoiceOver: every control has a name; nothing is only a colour | open |
| U3 | App icon, launch screen, empty states, error texts | open |
| U4 | A small and a large iPhone | open |

## Recovery

| # | Check | Status |
|---|---|---|
| R1 | The app is killed in the middle of a task, a download, a save: nothing is lost or half written, nothing runs by itself afterwards | open |
| R2 | The runner dies in the middle of a task: said within seconds, and the task can go on after a restart | open |
| R3 | A full disk; a clock that jumps; no network at all | open |

## Speed

| # | Check | Status |
|---|---|---|
| P1 | Benchmark budgets | pass (`ec56065`) |
| P2 | Time to the first step, and per step, with a real model on Linux; what the core adds is not noticeable | open |
| P3 | Launch time and scrolling in the app with a full history | open |

## On the owner's iPhone

`docs/spikes/` has the steps. In this order: install (S6), runner in three apps (S1), a task with the on-phone model (S2, S3), a system sheet and the lock (S5, S8), Away mode (S7), a night of listening (S4).
