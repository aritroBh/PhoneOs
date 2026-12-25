# Voice: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| VOICE-1 | high | Push to talk keeps only the words spoken after the last pause | fixed in `b19667b4` |
| VOICE-2 | high | "Jarvis, stop" works once; later typed tasks cannot be stopped by voice, and "Hey Jarvis" can stay deaf | fixed in `c0b927e` |
| VOICE-3 | high | A hands-free request that was cancelled, refused or discarded starts a few seconds later | fixed in `c0b927e` |
| VOICE-4 | medium | "Stop" does not end an answer that is being read aloud | fixed in `72b56a5f` |
| VOICE-5 | medium | After an audio interruption whose end is never reported, voice stays off until the app is restarted | fixed in `3a30fbcd` |
| VOICE-6 | medium | "Stop listening" does nothing when "Hey Jarvis" opened the exchange, and the request starts | fixed in `c0b927e` |
| VOICE-7 | medium | Without the microphone permission Jarvis says "I did not catch that." and takes the audio session every 5 seconds | fixed in `3a30fbcd` |
| VOICE-8 | medium | With Bluetooth headphones connected Jarvis speaks out of the loudspeaker | fixed in `ba16eba8` |
| VOICE-9 | low | A row edited to more than 300 characters is thrown away by Start | fixed in `b19667b4` |
| VOICE-10 | low | "Jarvis, stop" is no longer heard once one recognition holds 2,000 characters | fixed in `c0b927e` |
| VOICE-11 | low | A bare "Stop" right after "On it." is not heard | fixed in `72b56a5f` |
| VOICE-12 | low | The red "Voice is paused." error stays after voice works again | fixed in `3a30fbcd` |
| VOICE-13 | low | The sound that says "I am listening" is muted while the microphone is on | fixed in `e00ae43e` |
| VOICE-14 | low | After iOS restarts its audio service, voice stays dead until the app is restarted | fixed in `ba16eba8` |

## VOICE-1. Push to talk keeps only the words spoken after the last pause

`Shell/App/Jarvis/Platform/VoiceAdapters.swift:225`, high

**Scenario.** Default settings (wake word off), iPhone on iOS 27. 1. The owner taps the microphone button on Ask and says "Send a message to Bob Smith". 2. The owner thinks for 3 seconds. 3. The owner says "That I will be late". 4. The owner taps the button again.

**What happens.** The row shows only "That I will be late"; the first part is lost without a message. About 1.9 s after the last word the on-device recogniser sends the whole utterance once more (not final, but with speechRecognitionMetadata), then starts its text again from empty inside the same recognition. Its final holds only the last utterance. The adapter passes each text on unchanged and the core replaces its last partial each time. If the owner taps Start without noticing, half a request runs as the owner's own words. The only guard is the owner reading the row before Start.

**What should happen.** The row holds everything said between the two taps: "Send a message to Bob Smith That I will be late".

**Proposed fix.** In the result handler of Recognition.start (VoiceAdapters.swift:219-230) keep, under `lock`, the text of an utterance that a non-final result closes (result.speechRecognitionMetadata != nil), and put it in front of later partials and of the final. A final that is empty or repeats the closed utterance adds nothing. Join only for the recogniser, not for the wake word's stream, and ship it together with the restarts of the next finding, because a joined text also grows during barge-in. Correct docs/ARCHITECTURE.md:674 and session.rs:207-209, which say a recognition keeps everything heard.

**Test.** Put the joining into a small value type in JarvisKit/Voice so it runs on Linux, and feed it the measured sequence: partial "Send a message to Bob Smith", the same text with metadata, partial "That", partial "That I will be late", final "That I will be late". Expect the final text to hold both utterances. Today nothing joins them.

**Trace.** Path: AppModel.swift:601-603 -> VoiceService.swift:256-259 -> session.rs:397-427 (StartRecognizer) -> VoiceAdapters.swift:216 (requiresOnDeviceRecognition is always true) and 219-230 (222 final, 225 partial: both forward bestTranscription.formattedString as it is; speechRecognitionMetadata is used nowhere in the repository) -> VoiceService.swift:317-325 -> session.rs:459-462 (last_partial replaced) and 475-514 (the final is read alone) -> 643-648 (the row).

Run on the unmodified core with a recogniser that behaves as published: t=1.8 s partial "Send a message to Bob Smith"; t=3.8 s the same again; t=4.8 s partial "That I will be late"; t=5.2 s release and final -> ShowTranscript { text: "That I will be late", is_final: true, needs_confirm: true }.

The recogniser's behaviour is measured by others, not by me on a phone: [on-device timeline, macOS 27.3](https://github.com/rudrankriyam/Foundation-Models-Framework-Lab/pull/246); [iPhone 16, iOS 27.0.1, on-device: "formattedString restarts from empty and the earlier text is lost"](https://github.com/adelbeke/react-native-speech-to-text/issues/36); [metadata at each pause with isFinal=0, macOS 27](https://github.com/woosublee/quill/issues/449); [the final holds only the last utterance](https://github.com/jerryfane/herdrup/pull/342). One developer's post says an iOS 26 release candidate no longer lost text: [Apple forum](https://developer.apple.com/forums/thread/762952?page=3). So check it on the phone first: one recognition with a 3 s pause, logging each result.

Open: what the final holds when the owner ends after a silent pause of more than 2 s. If it is empty, the core would say "I did not catch that." and clear the shown request.

## VOICE-2. "Jarvis, stop" works once; later typed tasks cannot be stopped by voice, and "Hey Jarvis" can stay deaf

`core/jarvis-voice/src/session.rs:354`, high

**Scenario.** Wake word on, and Jarvis stays in front (the model is thinking, an approval is open, or the task needs no other app). 1. The owner types a task and says "Jarvis, stop!". It stops and Jarvis says "Stopped." 2. The owner types a second task. 3. The owner says "Jarvis, stop!" again. The first task is affected too when somebody spoke before it, for example "What time does the match start tonight" (7 words).

**What happens.** The second "Jarvis, stop!" does nothing. After the 7 words, "Jarvis, stop!", "Hey Jarvis, stop!" and "Jarvis, stop the task!" one after the other gave no StopTask at all. When such a task has ended, "Hey Jarvis, open Settings" said once a minute for 5 minutes started nothing. This lasts until Jarvis leaves the front, the phone locks or the recogniser fails. The Stop button still works.

Cause: words already read are remembered as a position in the text (stop_from). The recogniser starts its text over after each pause, so new words lie before that position and are never read; and a stream with read words may not start anything (445).

**What should happen.** Rule 3 in docs/ARCHITECTURE.md:662, "Stop always works": every "Jarvis, stop" stops the task that runs, and "Hey Jarvis" works again when the task is over.

**Proposed fix.** Replace the recognition instead of remembering a position. A small helper pushes DisarmWakeWord or StopRecognizer for what listens and sets mic to Off; reconcile then starts a fresh recognition with a new id, and VoiceService.swift:339 and 342 drop late results of the old one. Call it (a) at session.rs:335-339 when a stop context begins and stream_words > 0, and (b) in the Idle arm of on_tick (856) once the words have not changed for ENDPOINT_SILENCE_MS. This holds whether the recogniser starts over or keeps everything.

Two existing tests must be adapted, review_fixes2.rs:269 and 290: they keep feeding the old recognition's text after the core has re-armed, which the app drops by id.

**Test.** Wake word on: another task Started; partial "Jarvis, stop!"; 1.6 s -> StopTask; Stopped; SpeechFinished. Then the text starts over: another task Started; partial "Jarvis, stop!"; 1.6 s. Expect a second StopTask, then "Hey Jarvis, open Settings" to start. Today the second StopTask never comes.

**Trace.** Path: the task's start sets other_task -> session.rs:335-339 -> consume_stream 353-356 (stop_from = 7) -> next partial "Jarvis, stop!" has 2 words -> read_stop_partial 543: from = min(7, 2) = 2, so the unread part is empty -> 558-560, no pending stop. After the task: 445 `opens` is false because stop_from != 0 -> 451 returns.

Run on the unmodified core: two typed tasks give StopTask 1 instead of 2; words 0.5 s or 10 s before the task give 0 StopTask. Controls: with nothing heard before the task StopTask comes at t=15.6 s, and without the typed task the wake phrase starts its task.

The start-over is the published behaviour from the first finding. If the recogniser instead kept everything, as docs/ARCHITECTURE.md:674 says, it would be worse: the wake phrase counts only at the start of the text, so "Hey Jarvis" would be deaf after the first words anybody says (also run). All 129 existing voice tests pass on the unmodified core, so none shows the opposite. This is not the documented residual about a wake phrase before and a stop phrase after a task's start.

The fix was run in a scratch prototype ((scratch copy)): all these cases pass. Of the 129 existing tests 126 pass; the other three are the two named above and one that belongs to the interruption finding.

## VOICE-3. A hands-free request that was cancelled, refused or discarded starts a few seconds later

`core/jarvis-voice/src/session.rs:761`, high

**Scenario.** Wake word on, Jarvis in front.
A: the owner says "Hey Jarvis, order a pizza" (t = 1.0 s), pulls down Control Centre at 1.8 s, so Jarvis discards the request with the end sound, and closes it at 2.4 s.
B: the owner says "Hey Jarvis, never mind." (1.0 s), Jarvis ends the exchange (2.6 s), and at 2.7 s the owner says to somebody in the room "What shall we eat tonight".
C: the owner dictates a request for more than 20 s after "Hey Jarvis" and Jarvis says "That was too long."

**What happens.** A: at 3.0 s the recogniser repeats the closed utterance, the request is shown again, and at 4.6 s the task "order a pizza" starts.
B: at 4.3 s the task "never mind. What shall we eat tonight" starts.
C: refused at 21.0 s, started anyway at 25.6 s.
Also: one "never mind" plays the end sound twice, and talk that goes on after "That was too long." made Jarvis say it 31 times in 71 s.

**What should happen.** Nothing starts. docs/ARCHITECTURE.md:683: such an exchange "is discarded, never started later"; over the limits it is "refused" (677).

**Proposed fix.** In end_exchange (session.rs:761) also retire the wake word's recognition, with the helper of the finding before (DisarmWakeWord, mic = Off; reconcile arms a new one). stop_recognizer acts only on Mic::Recognizer, so today the wake word's stream keeps the discarded words.

**Test.** Wake word on: partial "Hey Jarvis, order a pizza"; 0.8 s; SceneChanged(Inactive) -> ClearTranscript; 0.6 s; SceneChanged(Active); 0.6 s; the same partial again; 2 s of ticks. Expect a DisarmWakeWord at the discard and no StartTask (a harness that models ids drops the late partial). Today StartTask { text: "order a pizza", origin: Voice } comes.

**Trace.** Path: end_exchange 759-773 -> stop_recognizer 775-780 does nothing for Mic::Wake -> phase Idle, stop_from stays 0 -> the closing repeat arrives as a partial on the same arming (VoiceService.swift:338-340, same id) -> session.rs:445-457 opens Listening again -> on_tick endpoint (819 ff.) -> StartTask.

Run on the unmodified core, case A: t=1800 [ClearTranscript, PlayCue(Ended)]; t=3000 ShowTranscript "order a pizza"; t=4600 [ShowTranscript, StartTask { text: "order a pizza", origin: Voice, request: 1 }, ...]. Cases B and C gave the times above.

The closing repeat about 1.9 s after the last word is the published behaviour from the first finding: [timeline](https://github.com/rudrankriyam/Foundation-Models-Framework-Lab/pull/246). With a recogniser that keeps everything, the discarded words start at any later time instead (also run). Case B needs only that the words follow within the recogniser's own pause.

With the fix in the scratch prototype all of these pass.

## VOICE-4. "Stop" does not end an answer that is being read aloud

`core/jarvis-voice/src/session.rs:440`, medium

**Scenario.** Wake word on, "Read answers aloud" set to when unlocked. 1. A task ends and Jarvis reads "You have an appointment with Doctor Meyer at 3 pm about your test results ...". 2. Somebody comes into the room. 3. The owner says "Stop.", then "Jarvis, stop!", then "Hey Jarvis, stop!".

**What happens.** The answer is read to its end. While Jarvis speaks and no task runs, every partial is thrown away; stop words are read only from a final, and on-device no final comes while the recognition runs. The microphone button and locking the phone do end the reading.

**What should happen.** docs/ARCHITECTURE.md:668: while Jarvis speaks, the stop words alone act "at the partial endpoint, or on the final".

**Proposed fix.** In on_partial (session.rs:440): when the phase is Idle and quiet() holds, call read_stop_partial instead of returning; in on_tick (813) let the pending stop act when stop_context() || quiet(). Skip Jarvis's own words at the start of the heard text (see the finding about "On it."), because the loudspeaker is heard too.

**Test.** Wake word and read answers on: a voice task ends with that answer, and Speak { kind: Answer } is out. Partial "Stop.", then 1.6 s of ticks. Expect StopSpeaking. Today nothing comes; only a final "Stop." gives StopSpeaking.

**Trace.** Path: session.rs:436 stop_context() is false in Idle without another task (567) -> 440 quiet() is true -> return, so nothing reaches read_stop_partial (542-561). The final's path (497-500) works, but VoiceAdapters.swift:221-222 reports a final only for isFinal, which the on-device recogniser sends only after the audio ends (sources in the first finding).

Run on the unmodified core with headphones and with the loudspeaker heard: no StopSpeaking for any of the three phrases; the control with a final gives StopSpeaking. The existing tests that stop a read answer all use finals (review_fixes.rs:198-202, voice_breakit2.rs:380-391).

With the fix in the scratch prototype both cases pass and no existing test breaks because of it.

## VOICE-5. After an audio interruption whose end is never reported, voice stays off until the app is restarted

`core/jarvis-voice/src/session.rs:397`, medium

**Scenario.** 1. Jarvis is in front with the wake word on; a phone call comes in and the owner answers it, so the interruption begins. 2. The Phone app comes to the front and iOS suspends Jarvis; the end of the interruption is not delivered. 3. Five minutes later the owner is back in Jarvis. 4. The owner taps the microphone button, says "Hey Jarvis", and changes a voice setting.

**What happens.** Nothing happens at any of these: no sound, no message, no recognition, and Jarvis says nothing any more. The core stays at interrupted = true, which only the missing end event clears. Only restarting the app helps.

**What should happen.** Coming back to the front or tapping the microphone button makes voice work again, as docs/ARCHITECTURE.md:683 promises for an end without "resume".

**Proposed fix.** Clear `interrupted` on a press (take it out of the guard at 397) and in on_scene when Active (1146-1149). If the call still runs, activation fails and the existing handling takes over (VoiceService.swift:512-517). The random test in voice_breakit.rs:838-899 models an interruption as ending only by its end event and must learn the two new ends; it is the only existing test that this change breaks.

**Test.** Wake word on: AudioInterrupted(began), Inactive, Background, five minutes, Active, then PushToTalk { pressed: true }. Expect StartRecognizer. Today every one of these steps returns [].

**Trace.** Path: session.rs:1181 sets interrupted; 1175 is the only place that clears it; the guard at 397 ignores the press; on_scene(Active) 1146-1149 clears only resume_blocked; can_listen() and say() stay off while interrupted.

Run on the unmodified core: Active -> [], Tick -> [], SettingsChanged -> [], PushToTalk { pressed: true } -> []; status { phase: Idle, wake_armed: false, recognizing: false, speaking: false, interrupted: true }.

Apple says the end may be missing: "There is no guarantee that a begin interruption will have a corresponding end interruption. Your app needs to be aware of a switch to a foreground running state or the user pressing a Play button" ([Audio Session Programming Guide](https://developer.apple.com/library/ios/documentation/Audio/Conceptual/AudioSessionProgrammingGuide/HandlingAudioInterruptions/HandlingAudioInterruptions.html)). [Apple's newer page](https://developer.apple.com/documentation/avfaudio/handling-audio-interruptions) says the iOS 27 notifications no longer get out of sync this way, but the adapter uses the older interruptionNotification (VoiceAdapters.swift:543). How often iOS 27 leaves the end out I could not measure.

Checked in the prototype: with this change exactly that one test fails; without it all 129 pass.

## VOICE-6. "Stop listening" does nothing when "Hey Jarvis" opened the exchange, and the request starts

`core/jarvis-voice/src/session.rs:385`, medium

**Scenario.** Wake word on, Jarvis in front on Ask. 1. The owner says "Hey Jarvis, delete the photos of Anna" and regrets it. 2. The microphone button is now filled and labelled "Stop listening". 3. The owner taps it 0.7 s after the last word.

**What happens.** The tap has no effect. 1.5 s after the last word the task "delete the photos of Anna" starts. The approval question still guards the deletion itself, but the task runs although the owner told Jarvis to stop listening.

**What should happen.** The exchange ends with the end sound and nothing starts.

**Proposed fix.** In the release branch (session.rs:383-392) add: if the exchange is not push to talk, call end_exchange(out, None), with the retired recognition from the finding about discarded requests, so that the words do not come back.

**Test.** Wake word on: partial "Hey Jarvis, delete the photos of Anna" (phase Listening), 0.7 s, PushToTalk { pressed: false }, 2 s of ticks. Expect ClearTranscript and no StartTask. Today StartTask comes at 1.5 s.

**Trace.** Path: AskView.swift:168-177 (button shown as listening for any Listening phase, label "Stop listening", enabled because no task runs) -> AppModel.swift:601-603 sends pressed: false -> session.rs:383-392 acts only on `l.ptt && l.pressed` -> return -> on_tick endpoint -> StartTask.

Run on the unmodified core: PushToTalk { pressed: false } -> []; t=2500 [ShowTranscript { ... endpointed: true }, StartTask { text: "delete the photos of Anna", origin: Voice, request: 1 }, DisarmWakeWord, StartRecognizer]. With the fix in the scratch prototype it passes.

## VOICE-7. Without the microphone permission Jarvis says "I did not catch that." and takes the audio session every 5 seconds

`Shell/App/Jarvis/Platform/VoiceAdapters.swift:325`, medium

**Scenario.** Speech recognition is allowed but the microphone is refused. A: the owner taps the microphone button. B: the wake word is on, Jarvis is in front, and music plays from another app.

**What happens.** A: Jarvis says "I did not catch that." as if it had listened; the permission is not mentioned anywhere.
B: each arming fails and is tried again after 5 s for as long as Jarvis is in front: 12 times a minute the audio session is activated and released, which interrupts the other app's audio each time. The switch stays on and the reason is shown nowhere.

**What should happen.** Voice is shown as not available with the reason, and it stops trying until the permission changes.

**Proposed fix.** isAvailable() (VoiceAdapters.swift:322-327) also returns false when AVAudioApplication.shared.recordPermission is .denied. In VoiceService, on .failed (326-329 and 344-347) ask isAvailable() again (today it is read once, at 178); if it is false, set lastError to the reason and send the effective settings, so that the wake word goes off in the core.

**Test.** Service test: a wake word port that fails each arming with "Speech recognition or the microphone is not allowed." and a recogniser that reports not available from then on (FakeRecognizer's `available` must become changeable). After 60 s of ticks expect one arming and lastError with the reason. Today there are 12 armings and lastError is nil.

**Trace.** Path: VoiceAdapters.swift:322-327 checks speech recognition only -> VoiceService.swift:178 available -> arming -> authorize() 35-41 fails -> 342 / 424 .failed(reason) -> VoiceService.swift:328-329, 346-347 -> session.rs:304 drops the reason -> on_recognizer_failed 697-721 -> retried after WAKE_RETRY_MS. lastError has only two writers, VoiceService.swift:513 and 528.

Run on the unmodified core: t=6000 [ActivateAudioSession, ArmWakeWord], failed -> [DeactivateAudioSession], t=11000 the same, and so on: 12 activations in one minute.

That the other app's audio stops each time follows from the category (playAndRecord does not mix by default); I did not hear it on a phone.

## VOICE-8. With Bluetooth headphones connected Jarvis speaks out of the loudspeaker

`Shell/App/Jarvis/Platform/VoiceAdapters.swift:573`, medium

**Scenario.** Bluetooth headphones are connected and in the owner's ears; "Read answers aloud" is set to when unlocked. 1. The owner asks for the next appointment by voice. 2. The task ends and Jarvis reads the answer.

**What happens.** The answer comes out of the phone's loudspeaker, so the people around hear it. The session uses playAndRecord with only .defaultToSpeaker; Bluetooth outputs become available to this category only with .allowBluetoothA2DP (or the hands-free option), and both are off by default.

**What should happen.** Spoken lines and answers come out of the headphones. The code states this aim itself: "Headphones unplugged: speech must not carry on out of the speaker." (line 560).

**Proposed fix.** VoiceAdapters.swift:573: options: [.defaultToSpeaker, .allowBluetoothA2DP]. The phone's own microphone stays the input.

**Test.** Device check (not possible on Linux): with Bluetooth headphones connected, after activate(), AVAudioSession.sharedInstance().currentRoute.outputs must contain .bluetoothA2DP. By Apple's documentation it is .builtInSpeaker today.

**Trace.** Read, not run. Path: any Speak effect -> VoiceService.swift:484-487 -> the synthesiser plays through the shared session set at VoiceAdapters.swift:571-575. The repository sets no Bluetooth option anywhere.

Apple on the option: "If you clear it, paired Bluetooth A2DP devices don't show up as available audio output routes." ([allowBluetoothA2DP](https://developer.apple.com/documentation/avfaudio/avaudiosession/categoryoptions-swift.struct/allowbluetootha2dp)). The SDK header AVAudioSessionTypes.h says for playAndRecord "AllowBluetoothA2DP defaults to false". Wired headphones are not affected: defaultToSpeaker acts only when no other route is connected.

## VOICE-9. A row edited to more than 300 characters is thrown away by Start

`core/jarvis-voice/src/session.rs:686`, low

**Scenario.** 1. The owner dictates a request by push to talk. 2. On the row the owner adds text until it has 320 characters; the count says "320 of 300 characters". 3. Start is still enabled and the owner taps it.

**What happens.** Jarvis says "That was too long." and the row disappears with the whole text. The owner has to dictate and type everything again.

**What should happen.** Nothing starts, and the text stays on the row so that it can be shortened.

**Proposed fix.** AskView.swift:411: also disable Start while text.unicodeScalars.count > maxChars (the core counts scalars). As the backstop, in on_confirmed (session.rs:685-686) say TOO_LONG but keep the Confirming phase and do not clear the row.

**Test.** Push to talk with final "Send a message to Bob", then TranscriptConfirmed with 301 characters. Expect no StartTask, no ClearTranscript, and phase Confirming. Today the phase is Idle and the row is cleared.

**Trace.** Path: AskView.swift:399-403 (only the count warns) -> 409-411 (disabled only for an empty text or a running task) -> session.rs:685-686 -> end_exchange 766-767 pushes ClearTranscript -> the row goes.

Run on the unmodified core: TranscriptConfirmed(301 characters) -> [ActivateAudioSession, ClearTranscript, Speak "That was too long."], phase Idle. The existing tests (review_fixes.rs:288-297, voice_breakit.rs:606-608) check only that nothing starts and that the line is said, so none wants the clearing.

## VOICE-10. "Jarvis, stop" is no longer heard once one recognition holds 2,000 characters

`core/jarvis-voice/src/session.rs:437`, low

**Scenario.** Wake word on. A task runs while Jarvis is in front, for example with an approval open. A radio or video talks for two to three minutes without a pause of about 2 s, which gives one transcript of more than 2,000 characters. The owner says "Jarvis, stop!".

**What happens.** Nothing stops, and every later stop in the same recognition is lost too. The parser cuts the text at 2,000 characters before the stop words are looked for, and the stop context ignores the mark that says so. The Stop button still works.

**What should happen.** docs/ARCHITECTURE.md:666: a wake phrase followed by a stop phrase acts at once, also inside other speech.

**Proposed fix.** In on_partial, in the stop context (session.rs:436-439): when heard.too_long, restart the recognition with the helper from the finding about stop_from, so that the next words are read from an empty text.

**Test.** Another task runs: a partial of 2,046 characters of talk, then the same with " Jarvis, stop!" added, then more talk and "Jarvis, stop!" again on whatever recognition is current. Expect a StopTask. Today there is none; the same test with 1,900 characters passes.

**Trace.** Path: parse.rs:145-148 (`bounded` cuts at MAX_PARSE_CHARS = 2000, sets too_long) -> session.rs:434-439: only heard.words is looked at, too_long is not -> read_stop_partial 542-561 never sees the last words.

Run on the unmodified core for a voice task and for a typed task: no StopTask at 2,046 characters; the control at 1,900 characters stops. With the fix in the scratch prototype both pass.

## VOICE-11. A bare "Stop" right after "On it." is not heard

`core/jarvis-voice/src/session.rs:546`, low

**Scenario.** Wake word on, sound on the loudspeaker. 1. "Hey Jarvis, open Settings" starts a task and Jarvis says "On it.", which the microphone hears. 2. Less than two seconds later the owner says "Stop."

**What happens.** The transcript is "On it. Stop.", which is not only stop words, so nothing stops. A second "Stop." after a pause works, and "Jarvis, stop" works at once.

**What should happen.** docs/ARCHITECTURE.md:668: during the voice task a bare "stop" acts at the partial endpoint. The first seconds after the start are when the owner most likely wants it.

**Proposed fix.** In read_stop_partial (session.rs:543-546) skip the words of a line that Jarvis is saying or has just said (`speaking`, `recent`) when the unread words begin with them.

**Test.** Voice task started, "On it." spoken and finished; partial "On it.", then partial "On it. Stop.", then 1.6 s of ticks. Expect StopTask. Today there is none.

**Trace.** Path: session.rs:434-438 -> read_stop_partial: the unread words are [on, it, stop] -> only_stop_words (546) is false, wake_stop is false -> 558-560 drops the pending stop.

Run on the unmodified core: t=3000 partial "On it."; t=3800 partial "On it. Stop."; nothing; t=6800 partial "Stop."; t=8400 [StopTask]. With the fix in the scratch prototype the first "Stop." works and no existing test breaks because of it.

## VOICE-12. The red "Voice is paused." error stays after voice works again

`Shell/Sources/JarvisKit/Voice/VoiceService.swift:513`, low

**Scenario.** 1. A voice task works in another app, so Jarvis is in the background, and it needs an approval. 2. The core activates the audio session to say "I need your approval on the phone."; iOS refuses that in the background. 3. The owner approves in Jarvis and later dictates another request without any problem.

**What happens.** Control keeps showing in red "The audio session could not start (...). Voice is paused." until the app is restarted, although voice works. The same happens after any other single failed activation.

**What should happen.** The message goes when the audio session starts again.

**Proposed fix.** Set lastError = nil after a successful activate() (VoiceService.swift:511).

**Test.** Service test with FakeAudioSession.failActivation set for the first press and cleared for the second: after the second press lastError must be nil. Today it still holds the text.

**Trace.** Path: VoiceService.swift:509-518 sets lastError when activation throws; `rg lastError` shows only two writers (513 and 528) and no reset -> AppModel.swift:626 mirrors it -> ControlView.swift:154-159 shows it in red.

Run on the unmodified core in the background: WaitingForApproval -> [ActivateAudioSession, Speak "I need your approval on the phone."], so the failing activation is asked for. That iOS refuses it is from Apple's text, not measured: "an attempt to make a nonmixable audio session active while the app was in the background" ([cannotInterruptOthers](https://developer.apple.com/documentation/coreaudiotypes/avaudiosession/errorcode/cannotinterruptothers)). docs/ARCHITECTURE.md says Jarvis does not speak in the background; staying silent there would be a second, separate fix.

## VOICE-13. The sound that says "I am listening" is muted while the microphone is on

`Shell/App/Jarvis/Platform/VoiceAdapters.swift:510`, low

**Scenario.** 1. The owner says "Hey Jarvis" without looking at the phone, or taps the microphone button. 2. Jarvis starts the recogniser and then plays the begin sound. 3. The owner waits for the sound before speaking.

**What happens.** The begin sound is a system sound, and iOS mutes system sounds while a session uses audio input unless the app allows them. The owner hears nothing, and after 8 s of silence the exchange ends.

**What should happen.** The begin sound is heard, as docs/ARCHITECTURE.md:676 lists the listening cue among what is said to the room.

**Proposed fix.** In activate() (VoiceAdapters.swift:573-574) add: try session.setAllowHapticsAndSystemSoundsDuringRecording(true).

**Test.** Device check: tap the microphone button with the ringer on and listen for the sound. Not testable on Linux or by a fake.

**Trace.** Read, not run on a phone. Order from the core: session.rs:423-426 pushes StartRecognizer before PlayCue(Listening) (run: [ActivateAudioSession, StartRecognizer, PlayCue(Listening)]) -> VoiceService.swift:473-476 awaits the start, 482-483 plays the cue -> VoiceAdapters.swift:508-511 AudioServicesPlaySystemSound(1113). The option is set nowhere in the repository.

Apple: the default of [allowHapticsAndSystemSoundsDuringRecording](https://developer.apple.com/documentation/avfaudio/avaudiosession/allowhapticsandsystemsoundsduringrecording) is NO; the header says to set it "in order to allow system sounds and haptics to play while the session is actively using audio input".

## VOICE-14. After iOS restarts its audio service, voice stays dead until the app is restarted

`Shell/App/Jarvis/Platform/VoiceAdapters.swift:539`, low

**Scenario.** Jarvis is open. 1. iOS restarts its media services (a crash of the audio service, or Settings > Developer > Reset Media Services). 2. The owner taps the microphone button or says "Hey Jarvis".

**What happens.** Nobody listens for the reset. The audio engine, and the speech synthesiser too, live as long as the app and are never made again. Apple says such objects must be reinitialised after the reset, so recognition fails again and again until the app is restarted.

**What should happen.** Voice recovers by itself, at the latest with the next tap.

**Proposed fix.** In the audio session adapter (VoiceAdapters.swift:539-563) also observe AVAudioSession.mediaServicesWereResetNotification; make a new AVAudioEngine (69) and AVSpeechSynthesizer (477); report interruptionBegan followed by interruptionEnded(shouldResume: true), so that the core drops what listened and starts again.

**Test.** Device check with Settings > Developer > Reset Media Services while the wake word is armed: "Hey Jarvis" must work again without a restart. The core's part (began, then ended with resume, re-arms) is already covered by tests.

**Trace.** Read, not run (Mac-only code). VoiceAdapters.swift:543 and 557 are the only observers (interruption, route change); the engine is a `let` at 69, the synthesiser a `let` at 477; `mediaServices` appears nowhere in the repository.

Apple: "Respond to these events by reinitializing your app's audio objects ... and resetting your audio session's category, options, and mode configuration" ([mediaServicesWereResetNotification](https://developer.apple.com/documentation/avfaudio/avaudiosession/mediaserviceswereresetnotification)). Rare outside the developer switch.

## Suspicions that turned out to be handled

- Late results of a stopped recognition or arming: dropped by ids that are never reused (VoiceService.swift:317-349).
- Start and stop races of the service: the cleanup of stop() is tracked and the next start() waits for it.
- A stop or disarm during the permission question wins over the start that waits for it.
- A lost end of speech: MAX_SPEAKING_MS (60 s) frees the microphone again.
- A failed activation of the audio session: treated as an interruption that ended without resume, so nothing listens without a session.
- A late final after the endpoint already acted: dropped, the microphone is off by then.
- Answers are never started or continued while locked, covered or in the background.
- Old or repeated ends of tasks: recognised as stale by the request id; workflow steps count as one task.
- A panic in the core ends all voice input and output instead of leaving the microphone on.
- Another task starting during a hands-free exchange: "I am busy.", nothing starts.
- A stop said for one task cannot hit a later one through the queue: events are handled in order.
- No usable microphone format: the start fails with a reason instead of crashing.
- The engine stopping under a recognition: ends in a failure that is retried.
- The microphone is on during a push-to-talk task even with the wake word off: documented (barge-in).
- A push-to-talk request that repeats a line Jarvis said less than 5 s ago can be ignored as an echo: documented.
- Hands-free requests are not cut by the recogniser starting over: the 1.5 s endpoint comes first.
- Suspension reported as an interruption: no longer happens since iOS 16 (SDK header).
- Headphones being unplugged as an interruption: by default only for Now Playing apps; the route change stops speech.
- A question abandoned because the phone locked still completes its effect, so voice does not stay at "waiting for approval".
- Seen, not reported: when Start is refused because the owner's rules cannot be read, the words stay visible as plain text but cannot be started again by touch; rare, and Start is disabled while a task runs.
- Seen, not reported: a first permission question left open for more than 20 s ends in "That was too long."
- Could not be settled on Linux: a deadlock of the engine's configuration change with the lock held during engine.start(), and an old tap format after a route change.
