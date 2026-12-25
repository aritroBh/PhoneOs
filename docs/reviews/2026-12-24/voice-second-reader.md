# Voice: second reader, 2026-12-24

Somebody who did not write `voice.md` ran or traced each of its findings and looked for what was missed. Corrections to a proposed fix count more than the fix in `voice.md`.

## Found in addition

| Id | Severity | Finding | State |
|---|---|---|---|
| VOICE-15 | medium | A request said while Jarvis is covered starts when it is uncovered | fixed in `c0b927e` |
| VOICE-16 | medium | A request heard in the 5 seconds after a read answer starts after them | fixed in `c0b927e` |
| VOICE-17 | medium | A request said while another task runs starts when that task ends | fixed in `c0b927e` |
| VOICE-18 | medium | A recogniser failure during push to talk throws away words already shown | fixed in `b19667b4` |
| VOICE-19 | medium | Push to talk with a blank final result clears the whole request | fixed in `b19667b4` |
| VOICE-20 | medium | Every lasting recogniser failure loops in silence, with 693 audio activations an hour | fixed in `3a30fbcd` |
| VOICE-21 | low | A dictated or edited request is lost when its start is refused or another task starts | fixed in `b19667b4` |
| VOICE-22 | low | "I am busy." is not said when a task started elsewhere runs | fixed in `b19667b4` |
| VOICE-23 | low | The two permission dialogs count against the 20 seconds of the first press | fixed in `3a30fbcd` |
| VOICE-24 | low | Listening can be switched on although recognition is refused or has no model, and nothing says why it does not listen | fixed in `3a30fbcd` |
| VOICE-25 | low | Ask says nothing when the microphone button cannot start the audio session | fixed in `3a30fbcd` |

**VOICE-15.** core/jarvis-voice/src/session.rs:440-453 (medium): a request said while Jarvis is covered starts when it is uncovered. Wake word on, Control Centre open, somebody or a video says "Hey Jarvis, order a pizza", and it is closed 0.5 or 1.5 s after the last word: StartTask comes (run on the unmodified core). With a recogniser that keeps everything it comes at the next words, any time later. Rule 10 (ARCHITECTURE.md:681) says nothing starts. The proposed fix for discarded requests does not cover it, because no exchange was open. Fix: in Idle, words heard while Jarvis is not active are marked read and that recognition is replaced; the reviewer's prototype does this, but no finding says so.

**VOICE-16.** core/jarvis-voice/src/session.rs:440-453 (medium): the same hole in the 5 s after a read answer, where rule 4 (ARCHITECTURE.md:675) says heard text can only stop. "Hey Jarvis, order a pizza" is heard in the window, either from an owner who speaks too early or from the answer itself in a disguised spelling when the recogniser misses its first word "Done.". If the room talks on without a pause, StartTask "order a pizza well that is what I said ..." comes after the window (run). With a recogniser that keeps everything it came even 60 s later. Fix: as for the covered case.

**VOICE-17.** core/jarvis-voice/src/session.rs:436-438 with 1011-1016 (medium): a request said while another task runs starts when that task ends. A typed task runs, somebody says "Hey Jarvis, delete my photos", and the task ends 0.3, 1.0 or 1.8 s after the last word: StartTask "delete my photos" (run). Rule 8 (ARCHITECTURE.md:679) says nothing starts. The reviewer's prototype still starts it for 1.0 and 1.8 s. Fix: other_ended() replaces a recognition that has heard words (tried, passes).

**VOICE-18.** core/jarvis-voice/src/session.rs:708-712 with Shell/App/Jarvis/Platform/VoiceAdapters.swift:82-86 (medium): a recogniser failure during push to talk throws away words already shown. The owner dictates "Send a message to Bob that I will be late" and plugs in a headset; the adapter reports "The audio input changed."; the row is cleared and Jarvis says "I did not catch that." (the core part was run). Fix: if there is a last partial, put it on the row and wait for Start; a failure never starts anything (tried, no existing test breaks).

**VOICE-19.** core/jarvis-voice/src/session.rs:601-607, from on_final (medium, depends on the recogniser like the first finding): push to talk, second tap more than about 2 s after the last word. If the final is then blank, as reported for on-device recognition on iOS 26, the whole request on the row is cleared with "I did not catch that." (run with a blank final). A final that never comes does fall back to the last partial (827-832). Fix: a push-to-talk final without words uses last_partial (tried).

**VOICE-20.** Shell/App/Jarvis/Platform/VoiceAdapters.swift:226-228 and 322-327 with VoiceService.swift:326-329 and 344-347 (medium): every lasting recogniser failure loops in silence, not only a refused microphone. With Siri and Dictation off, recognition fails with error 201 (Apple's error table), reportedly while isAvailable stays true. The core re-arms every 5 s, 693 audio activations an hour (run), and nothing shows the reason. The proposed isAvailable() check does not end this. Fix: after a few failures in a row without a transcript, show the reason and stop retrying until the owner acts.

**VOICE-21.** core/jarvis-voice/src/session.rs:941-950, 687-688 and 629-631 (low): the dictated or edited row is lost when its Start is refused, or when another task (a workflow, a paired device) starts while the owner dictates. Jarvis says "I could not do that." or "I am busy." and the text is gone (run). Fix: say the line and keep or restore the row with its text (tried, no existing test breaks).

**VOICE-22.** core/jarvis-voice/src/session.rs:436-438 with 580-595 (low): "I am busy." is not said when a task started elsewhere runs and somebody says "Hey Jarvis, <request>". It is said only on a final, which a running on-device recognition does not give; it was not said in any of 8 runs. Rule 8 promises that answer. Fix: say it at the partial endpoint, only for a task started elsewhere, because the test a_partial_request_during_the_task_starts_nothing in review_fixes.rs wants silence during the voice task (tried).

**VOICE-23.** core/jarvis-voice/src/session.rs:824 with Shell/Sources/JarvisKit/Voice/VoiceService.swift:473-476 (low): on the first tap of the microphone button the two permission dialogs count against the 20 s limit. If they are answered after 21 s, Jarvis says "That was too long." before a word was spoken (run with the events held back as the service holds them). Fix: ask for the permission before the press reaches the core, or count from the recogniser's real start.

**VOICE-24.** Shell/Sources/JarvisKit/Voice/VoiceService.swift:178-180 with Shell/App/Jarvis/Views/ControlView.swift:125-128 and AskView.swift:165 (low, by reading): if speech recognition was refused or has no on-device model at launch, the switch "Listen for Hey Jarvis" can still be turned on and stays on, nothing ever listens, the microphone button is missing, and no text says why. Availability is read once, so a model installed later helps only after a restart. Fix: set the reason at start() and in setSettings(), and read availability again when Jarvis becomes active.

**VOICE-25.** Shell/Sources/JarvisKit/Voice/VoiceService.swift:512-517 with Shell/App/Jarvis/Views/AskView.swift:165-178 (low, by reading): when a tap on the microphone button cannot start the audio session, for example during a phone call, Ask shows and says nothing; the reason appears only on Control (ControlView.swift:154). Fix: show voiceError next to the button on Ask.

## The findings in `voice.md`

**VOICE-1. Push to talk keeps only the words spoken after the last pause** plausible, high.

Our side is certain; the recogniser's side cannot be checked here. VoiceAdapters.swift:219-230 passes every text on unchanged, session.rs:461 replaces last_partial, and on_final (475-514) reads the final alone. Nothing joins utterances, and no test shows the opposite. Run on the unmodified core: if the recogniser starts its text over after a pause of about 2 s, the row holds only "That I will be late". If it keeps everything, as docs/ARCHITECTURE.md:674 says, the row holds both parts. Reports from others (iPhone 16 with iOS 27.0.1 on-device, macOS 27.3) say it starts over; one developer says an iOS 26 release candidate no longer lost text. On the reviewer's open question: with a blank final the core clears the whole request (see missed).

Fix: As proposed, with three corrections. (1) Join only while a request is listened for, never during barge-in: with a text that keeps growing, a bare "Stop." after room talk is no longer only stop words, and in my run it stopped nothing. (2) Do not rely on speechRecognitionMetadata alone, because it is reported as nil before the final on some versions. Also treat a partial that is much shorter and does not continue the previous one as a new utterance. (3) In the core, a push-to-talk final without words falls back to last_partial. First log one recognition with a 3 s pause on the phone.

**VOICE-2. "Jarvis, stop" works once; later typed tasks cannot be stopped by voice, and "Hey Jarvis" can stay deaf** confirmed, high.

Traced: session.rs:335-339 -> consume_stream (353-356) keeps a word count; read_stop_partial (543-544) reads only words beyond it; 445 refuses a stream with read words. Only a new arming, a final or a failure resets the count, and none of these comes while Jarvis stays in front. Run on the unmodified core: two typed tasks gave one StopTask; seven words 0.5 s or 10 s before the task gave none; afterwards "Hey Jarvis, open Settings" three times, 30 s apart, started nothing. The lost stop needs a recogniser that starts its text over (the published behaviour). With one that keeps everything both stops work, but "Hey Jarvis" is still deaf afterwards, so a defect remains either way. ARCHITECTURE.md:674 says a stream with read words starts nothing, but neither it nor the residuals say this lasts until Jarvis leaves the front. The Stop button works. For anyone re-running tests: copies of this workspace that share one CARGO_TARGET_DIR link each other's library unless the sources are touched first; my results come from forced rebuilds.

Fix: As proposed; the reviewer's prototype passes my scenarios with either recogniser behaviour. Also replace the recognition in other_ended() (1011-1016) when it has heard words (see missed). Measured cost: with a 0.3-0.6 s start gap, a "Jarvis, stop!" within about 0.4 s of a task's start is lost if somebody spoke less than 2 s before; I find that acceptable. Adapt review_fixes2.rs:269 and 290. The core corrections I name in this report, except those I mark as untried or by reading, are in (scratch copy) There 126 of the 129 existing tests pass; the three failures are the same as in the reviewer's prototype. My scenarios are in (scratch copy) and refute2.rs to refute5.rs beside it.

**VOICE-3. A hands-free request that was cancelled, refused or discarded starts a few seconds later** confirmed, high.

Traced: end_exchange (759-773) calls stop_recognizer (775-780), which acts only on Mic::Recognizer. The armed stream keeps its words, stop_from stays 0, and 445-457 opens the exchange again. Run on the unmodified core. A: covered 0.8 s after the last word, active 0.6 s later -> StartTask "order a pizza" 3.4 s after the last word. B: talk 1.7 s after "never mind." starts "never mind. What shall we eat tonight"; talk 3 s after it starts "What shall we eat tonight" alone, so room talk without a wake phrase becomes a task, which is worse than reported. C: refused at 21.4 s, started at 26.2 s. 75 s of talk made Jarvis say "That was too long." 35 times. With a recogniser that keeps everything, the discarded words start at the next words, however late. Discarding by lock, background, interruption or switching the wake word off is safe (run), because those disarm.

Fix: As proposed: end_exchange also retires the wake word's recognition. With it A, B and C start nothing with either recogniser behaviour, and "That was too long." is said once. It does not cover words that never opened an exchange: said while covered, in the window after a read answer, or while another task runs (see missed). One rule covers all three: words heard while they may start nothing are never read later, and that recognition is replaced.

**VOICE-4. "Stop" does not end an answer that is being read aloud** confirmed, medium.

Traced: in Idle without another task stop_context() is false (564-570), and 440 returns on quiet(), so no partial reaches read_stop_partial. Only a final works (497-500), and a recognition that keeps running gives none. ARCHITECTURE.md:668 promises the partial endpoint. Run on the unmodified core: no StopSpeaking for "Stop.", "Jarvis, stop!", "Hey Jarvis, stop!" or "Stop, stop!", with headphones or loudspeaker, with either recogniser behaviour. The existing tests that stop a read answer all send finals. The microphone button and locking the phone do end the reading.

Fix: The proposed fix is incomplete for a bare "Stop." over the loudspeaker. The answer goes on after it, so the unread text is never only stop words; in the prototype only the forms with "Jarvis" worked there. When nothing runs, leave out every word of a line Jarvis is saying or has just said, not only those at the start, before calling only_stop_words. With that all cases stop. Ship it with the recognition restart of the "works once" finding, otherwise the read words leave "Hey Jarvis" deaf.

**VOICE-5. After an audio interruption whose end is never reported, voice stays off until the app is restarted** confirmed, medium.

Traced: 1181 sets interrupted and only 1175 clears it; 397 ignores the press; 1146-1149 clears only resume_blocked; 1045 mutes every line. The app never calls voice.stop(), so nothing else resets the core. Run with and without a background phase: the press returns [] and the status stays interrupted: true. The missing end is documented. Apple's guide: "There is no guarantee that a begin interruption will have a corresponding end interruption." Apple's page on the iOS 27 notifications says that, unlike with the legacy one used here (VoiceAdapters.swift:543), an app does not stay stuck in an interrupted state. How often this happens is unknown.

Fix: The proposed text alone breaks a case that works today. If the owner comes back or taps during the call, activation fails and the shell reports began + ended(false) (VoiceService.swift:512-517). That sets resume_blocked, and the call's real end with "resume" then no longer re-arms the wake word (run: fails with exactly the proposed change, works on the original). Also write self.resume_blocked = !should_resume at 1176-1178, as the reviewer's prototype does. Ship it with the reset of lastError, because each such return during a call sets the red message. Later, move to the iOS 27 notifications.

**VOICE-6. "Stop listening" does nothing when "Hey Jarvis" opened the exchange, and the request starts** confirmed, medium.

Traced: AskView.swift:168-177 shows "Stop listening" for any Listening phase, AppModel.swift:601-603 sends pressed: false, and session.rs:383-393 acts only if l.ptt && l.pressed. Run: a tap 0.7 s after the last word does nothing, and StartTask comes 0.8 s after the tap. After "Hey Jarvis" alone the tap does nothing either, and "I did not catch that." comes 8 s after listening began. I found no test for a release in a hands-free exchange. The Stop button and the approval questions still guard the started task.

Fix: As proposed: in the release branch, a hands-free exchange ends with end_exchange(out, None). It must ship with the retired recognition from the finding about discarded requests, otherwise the words come back. In the prototype both cases pass.

**VOICE-7. Without the microphone permission Jarvis says "I did not catch that." and takes the audio session every 5 seconds** confirmed, medium.

Traced: isAvailable() (VoiceAdapters.swift:322-327) looks at speech recognition only and is read once (VoiceService.swift:178). authorize() (35-41) then fails every start, and session.rs:304 drops the reason. Run on the unmodified core: 12 armings and 12 audio activations a minute, 693 an hour, with nothing said; nothing writes the reason to lastError. Push to talk says "I did not catch that.". The same loop follows when the owner refuses the speech dialog on first use, because the status was "not determined" and voice counts as available until the next launch. That each activation interrupts another app's audio follows from the category; I did not hear it on a phone.

Fix: As proposed, but asking isAvailable() again is not enough. With Siri and Dictation switched off, recognition fails with error 201 (in Apple's error table), and a developer reports that isAvailable stays true then. So show the recogniser's own reason in lastError after a few failures in a row without a transcript, and stop retrying until the owner acts (tap, setting, coming back to Jarvis). Also set the reason when availability is false at start() and in setSettings(). Not tried in code.

**VOICE-8. With Bluetooth headphones connected Jarvis speaks out of the loudspeaker** confirmed, medium.

Confirmed by Apple's documentation, not heard on a phone. VoiceAdapters.swift:573 is the only place that sets the category, and the repository has no Bluetooth option. Apple on allowBluetoothA2DP: apps using playAndRecord "may also allow routing output to paired Bluetooth A2DP devices. To enable this behavior, pass this category option"; without it such devices "don't show up as available audio output routes". With defaultToSpeaker the speech then goes to the loudspeaker. With "Read answers aloud" on, people nearby hear a private answer although the owner wears headphones.

Fix: As proposed: options [.defaultToSpeaker, .allowBluetoothA2DP]. On the phone, check that the output is .bluetoothA2DP, that the input stays the phone's microphone, and that connecting headphones while the wake word is armed costs at most the 5 s retry.

**VOICE-9. A row edited to more than 300 characters is thrown away by Start** confirmed, low.

Traced: AskView.swift:409-411 disables Start only for empty text or a running task; session.rs:685-686 -> end_exchange 766-767 clears the row. Run: TranscriptConfirmed with 301 characters gives [ActivateAudioSession, ClearTranscript, Speak "That was too long."] and phase Idle. The text the owner dictated and edited is gone.

Fix: Make the core change the main fix: in on_confirmed say TOO_LONG and stay in Confirming without ClearTranscript. Tried: no existing test breaks. Do the same for the very long text at 677-680 (not tried). In the view, disable Start over the limit and count unicodeScalars for both the shown count (now text.count, AskView.swift:399-403) and the limit, because the core counts scalars.

**VOICE-10. "Jarvis, stop" is no longer heard once one recognition holds 2,000 characters** confirmed, low.

Traced: parse_utterance cuts the text at MAX_PARSE_CHARS and marks it too_long; session.rs:434-439 looks only at the words, so read_stop_partial never sees the end. Run: with 2,099 and 2,299 characters of talk before "Jarvis, stop!" no StopTask comes. With a recogniser that starts over this needs minutes of talk without a pause of about 2 s. With one that keeps everything, any talk adds up until the next arming. The Stop button works.

Fix: As proposed: in the stop context, replace the recognition when heard.too_long. The prototype passes. Do the same in plain Idle, as the prototype does.

**VOICE-11. A bare "Stop" right after "On it." is not heard** confirmed, low.

Traced: the unread words [on, it, stop] are not only stop words (546), so 558-560 drops the pending stop. Run with the loudspeaker heard: "Stop." 0.6, 1.0 and 1.5 s after "On it." stops nothing; 3 s after it works; with headphones it always works. The same happens after "I need your approval on the phone." (run). By the rule at 555-557, "Jarvis, stop" still acts at once.

Fix: As proposed, but skip Jarvis's lines repeatedly. The prototype's own_words removes one line only, so with two lines in a row before the owner's word (for example "On it." and then the approval line) the stop is still lost. I saw this in a run with the heard text "I am busy. On it. Stop.". The repeated skipping itself is not tried.

**VOICE-12. The red "Voice is paused." error stays after voice works again** confirmed, low.

Traced: VoiceService.swift:513 and 528 are the only writers of lastError and nothing resets it. AppModel.swift:626 mirrors it and ControlView.swift:154-159 shows it in red. The trigger was run on the core: in the background it emits [ActivateAudioSession, Speak] not only for "I need your approval on the phone." but also for "Done. The answer is on your phone.", so a hands-free task that ends while another app is in front can leave the message too. Apple's text for cannotInterruptOthers is "an attempt to make a nonmixable audio session active while the app was in the background". The only harm is a false message.

Fix: As proposed: lastError = nil after a successful activate(). Not run, because this is Swift. Whether Jarvis should stay silent in the background is a separate decision: ARCHITECTURE.md:698 says it does not speak there, while rule 5 (676) names a line for it.

**VOICE-13. The sound that says "I am listening" is muted while the microphone is on** confirmed, low.

Confirmed by Apple's documentation and the order of effects, not heard on a phone. Run: [ActivateAudioSession, StartRecognizer, PlayCue(Listening)]. VoiceService.swift:473-476 awaits the start, which starts the engine, before 482-483 plays system sound 1113. The option is set nowhere. Apple describes allowHapticsAndSystemSoundsDuringRecording as "whether system sounds and haptics play while recording from audio input", default false. By the same rule the end sound of a hands-free exchange is muted too, because the wake word's recognition still runs then.

Fix: As proposed, set in activate(). Use try? for this one call, so that a failure to set it does not make the whole activation fail. Check on the phone with the ringer on.

**VOICE-14. After iOS restarts its audio service, voice stays dead until the app is restarted** confirmed, low.

Confirmed by documentation and reading only. VoiceAdapters.swift:543 and 557 are the only audio session observers; the engine (69) and the synthesiser (477) are constants for the app's life. Apple's QA1749 says that after the reset such objects are orphaned and "none of them will function as expected", and that the app must create new ones. Recognition would then fail again and again, in the 5 s loop of the permission finding. Rare outside the developer switch.

Fix: As proposed, with three corrections. (1) Report interruptionEnded(shouldResume: false), because Apple says not to restart recording until a user action; the next tap or return to Jarvis then re-arms. (2) Register the AVAudioEngineConfigurationChange observer again for the new engine, because the one at 82-83 is bound to the old object. (3) Clear the old synthesiser's utterance ids (481). Not tried, because this is Mac-only code.
