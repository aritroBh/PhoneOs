# S4: Wake word on the phone

Question: does Jarvis hear "Hey Jarvis" on the owner's iPhone, in front and behind other apps, how often is it wrong, and what does listening cost in battery?

The engine is in the app (`core/jarvis-wake`; what it does on a computer: `core/jarvis-wake/measure/README.md`). No harness is needed: Control > Voice > "Listen for “Hey Jarvis”", and with it on, "Listen while I use other apps".

What is known without the phone: iOS lets a microphone go on behind another app when it was started in front and refuses to start one there (`docs/research/iphone/speech.md`). So listening ends when the phone is locked and starts again when Jarvis is opened.

## Steps

Quiet room, iPhone on the table, wake word on, Jarvis in front.

1. **Does it hear you?** Say "Hey Jarvis" ten times from half a metre, ten times from three metres. Count the listening sounds. Then ten times with music playing from the phone.
2. **One breath.** Say "Hey Jarvis, what's the weather tomorrow?" five times without a pause. Is the first word of the request ever missing in the text on Ask?
3. **Pause.** Say "Hey Jarvis", wait for the sound, count to three, then ask. Is the request complete?
4. **Behind another app.** Switch on "Listen while I use other apps". Open Safari. Say "Hey Jarvis, turn off Wi-Fi". Is the orange dot on the whole time? Does music from another app go on, also in AirPods, and is it as loud and clear as before?
5. **What ends it.** In Safari: connect and disconnect AirPods; ask Siri something; let a timer ring; take a call. After each: does "Hey Jarvis" still work without opening Jarvis? Then lock the phone, unlock it, stay in Safari: it should not. Open Jarvis: it should again.
6. **The other apps.** With it on, record a video with Camera, a voice message in a messenger, and use the keyboard's dictation. Do they work? Does "Hey Jarvis" work afterwards? Does the keyboard still give its small knocks?
7. **False alarms.** A day of normal use with it on, and an evening with the television on. Count the listening sounds nobody asked for.
8. **Battery.** From a full charge: two hours of normal use with it on, another day two hours with it off. Note the difference (Settings > Battery).

## Results

| Item | Result |
|---|---|
| iPhone, iOS version | |
| Heard at 0.5 m / 3 m / with music, of ten each | |
| First word of the request lost, of five | |
| Request complete after a pause | |
| Orange dot and other apps' sound behind Safari | |
| Still listens after AirPods / Siri / timer / call | |
| Camera, voice message, dictation, keyboard feedback | |
| False alarms in a day / in an evening with television | |
| Battery in two hours, on / off, percent | |

## What depends on it

- Steps 1 and 7 set the two thresholds (`train/export.py`, `--default` and `--strict`).
- Step 2: when words are missing, `KeywordWakeWord.lead` or the recogniser's start is at fault; the text shows which.
- Step 5: what does not come back by itself needs a notice ("Listening has stopped. Open Jarvis to go on.").
- Step 8: above what the owner accepts, listening could stop by itself when the phone is not on a charger.
