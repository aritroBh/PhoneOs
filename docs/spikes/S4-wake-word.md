# S4: "Hey Jarvis"

Question: does Jarvis hear "Hey Jarvis" on your iPhone, in front and behind other apps, how often is it wrong, and what does listening cost in battery?

The engine is in the app (what it does on a computer: `core/jarvis-wake/measure/README.md`). Control > Voice: "Listen for “Hey Jarvis”", and with it on, "Listen while I use other apps".

**The phone test answers** (`docs/PHONE-TEST.md`, Q3, Q18, Q26) whether Jarvis stays awake behind other apps at all, whether it gets the sound back after an interruption, and with a tick whether it lasts a night. It does not open the microphone: a test that listens by itself would record the room.

**Known without the phone:** iOS lets a microphone go on behind another app when it was started in front, and refuses to start one there (`docs/research/iphone/speech.md`). So listening ends when the phone is locked and starts again when Jarvis is opened.

By hand:

| # | Do | Write down |
|---|---|---|
| 1 | Jarvis in front, quiet room. Say "Hey Jarvis" ten times from half a metre, ten times from 3 m, then ten times with music from the iPhone's own speaker | How often it heard you, each time of ten |
| 2 | "Hey Jarvis, what's the weather tomorrow?" five times in one breath | Is a word of the request ever missing in the text on Ask, or one too many in front ("this")? |
| 3 | "Hey Jarvis", wait for the sound, count to three, then ask | Is the request complete? |
| 4 | "Listen while I use other apps" on, Safari in front: "Hey Jarvis, turn off Wi-Fi" | Does it? Is the orange dot there the whole time? Does another app's music go on, also in AirPods, as loud and clear as before? |
| 5 | Behind Safari, one after the other: AirPods in and out, Siri, a timer that rings, a declined call, a call. After each: "Hey Jarvis" | After which of them it no longer listens, whether it comes back by itself within 20 seconds, and whether the notification "Jarvis does not hear you now." comes when it does not, once |
| 6 | Lock the phone, count the seconds until the orange dot is gone, unlock it, stay in Safari: "Hey Jarvis". Then open Jarvis and say it again | The seconds. It should not hear you the first time, and hear you the second |
| 7 | While it listens: record a video with sound, send a voice message, use dictation, type | Which app does not get the microphone, or takes it for good? Does the keyboard still give its small knocks? |
| 8 | While it listens: do calls ring, and do notifications make a sound? | |
| 9 | Half an hour of talk or television beside it, then a day of normal use | How often it woke up for nothing |
| 10 | Eight hours off the charger with listening on, and another day without | Battery at the beginning and the end of both |

Pass (PLAN.md S4): it hears you over eight hours with other apps in front, and comes back after a call. If it cannot survive, the Action Button and a Vocal Shortcut take its place (PLAN.md section 2.4).

## What depends on it

- 1 and 9 set the two thresholds (`core/jarvis-wake/train/export.py`, `--default` and `--strict`).
- 2: a word missing or too many in front means that the recogniser's sound begins too late or too early (`KeywordWakeWord.disarm`, `MicrophoneRoute`).
- 4 and 5 are the test of the one engine that never stops (`MicrophoneKeeper`, `docs/ARCHITECTURE.md`, *One microphone for every listen*). When it does not hear the second "Hey Jarvis" behind Safari, or the dot goes between two of them, taking the tap off is what iOS does not like: then the tap has to stay in and its sound be dropped (`PhoneMicrophone.rest`).
- 5: what does not come back by itself is told by a notification (`ListeningNotice`).
- 6: more than a few seconds: a way to hear of the lock sooner than the protected-data notification.
- 10: above what you accept, listening could stop by itself when the phone is not on a charger.
