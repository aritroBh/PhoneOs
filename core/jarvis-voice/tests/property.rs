#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Random event sequences (a fixed-seed generator, so every run checks the same
//! sequences): the session never panics, and the safety properties hold after every step.
//!
//! - `StartTask` only in answer to a final transcript, a touch on Start, or a tick (the
//!   endpoint) after a partial; `Phone` only for the touch.
//! - Never while a task runs, and never twice for one start (until the start is answered or
//!   times out).
//! - No spoken line contains the wake word.
//! - The answer text is spoken only as an answer line, while unlocked, with the setting
//!   `WhenUnlocked`.
//! - No `Voice` start while an answer is read or within `ECHO_WINDOW_MS` after it ended.
//! - A stop acted on while a request was starting ends in `StopTask` when that request's
//!   `Started` arrives (whenever it arrives), never in "On it."; otherwise no task.
//! - A `Started` without the core's id (none, or one it never issued) never makes the core
//!   speak, start the recogniser for it, or take it for the voice task.
//! - No `StartTask` and no answer read while Jarvis is not active (covered or in the
//!   background), except that with the owner's setting "listen while I use other apps" a
//!   `Voice` request may start in the background.
//! - While the owner tries the wake word, what is heard is reported as the phrase or does
//!   nothing at all. (It is tried only in front, unlocked, with the wake word on and nothing
//!   else going on.)
//! - No task starts that nobody called Jarvis for (to try the phrase is not to call): since nothing was open there was the wake
//!   phrase in a transcript, a report the wake-word engine was sure of, or the button.
//! - Nothing is armed and no recognition starts while the phone is locked, while the audio
//!   session is interrupted or was refused, or in the background without that setting; and
//!   nothing goes on listening then. An interruption lasts until its end is reported, the
//!   owner comes back to Jarvis, touches the microphone button or changes the settings, or the
//!   session is asked for again (by itself, in front, after an interruption or a refusal).
//! - In a stop context (the voice task starts or runs, or another task runs), a transcript
//!   whose words hold a wake phrase right before a stop phrase ends in `StopTask` at once (a
//!   final; a partial with other words around it), and a transcript with neither that nor
//!   only stop and wake words (a bare stop inside other speech) never stops. Checked on
//!   streams whose every transcript was heard in the stop context. Right after the wake-word
//!   engine heard the wake phrase there (the recogniser runs in Idle), a stop phrase at the
//!   start of the transcript is one with the wake phrase before it.
//! - Stop words alone wait for silence. They act too when something else is said instead of
//!   it, by a recogniser that starts its text over.
//! - One stop acts once: after a stop, the same words again on that stream stop nothing. Once
//!   its text has become another one (the recogniser started it over after a pause), they are
//!   words said again.
//!
//! Task events travel as the shell sends them: most with the latest request's id (the task
//! the shell started for it), others with none (a task started elsewhere) or a wrong id.

use jarvis_proto::TaskOrigin;
use std::collections::HashSet;

use jarvis_voice::phrases::ON_IT;
use jarvis_voice::{
    contains_wake_word, only_stop_words, parse_after_report, parse_utterance, stop_follows,
    wake_then_stop, AppScene, CueKind, SpeakAnswers, TaskEvent, UtteranceKind, VoiceEffect,
    VoiceEvent, VoicePhase, VoiceSession, VoiceSettings, ECHO_WINDOW_MS, LISTEN_NO_SPEECH_MS,
    MAX_SPEAKING_MS, START_TIMEOUT_MS,
};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % (n as u64)).unwrap()
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// Every answer carries this marker, so a line that reads it aloud is easy to spot.
const MARKER: &str = "zebra";

const TEXTS: &[&str] = &[
    "hey jarvis",
    "Hey Jarvis",
    "Hey Jarvis, open Settings",
    "hey jarvis delete my photos",
    "Jarvis, stop",
    "OK Jarvis cancel",
    "stop",
    "never mind",
    "yes",
    "Yes, approve it",
    "hey jarvis yes",
    "open Settings",
    "Done.",
    "On it.",
    "I need your approval on the phone.",
    "hey service open Settings",
    "jarvis",
    "",
    "   ",
    "\u{200B}hey\u{200B} jarvis\u{202E} open",
    "Hey Jarvís, abort",
    "🦄🦄🦄",
    "and the weather tonight is mild. Jarvis, stop",
    "Jarvis, stop the weather tonight is mild",
    "Hey Jarvis stop the music",
    "and then I told him to stop",
    "stop the music",
    "Stop, stop!",
    "Stop, Jarvis!",
    "Jarvis, stop. Jarvis, stop.",
    "Cancel, cancel",
    "the news at nine, hey jarvis never mind and more news",
];

fn letters(words: &[String]) -> usize {
    words.iter().map(|w| w.chars().count()).sum()
}

fn text(rng: &mut Rng) -> String {
    match rng.below(10) {
        0 => "hey jarvis ".repeat(rng.below(400)),
        1 => {
            let n = rng.below(40);
            (0..n)
                .map(|_| {
                    char::from_u32(u32::try_from(rng.next() % 0x11_0000).unwrap()).unwrap_or('?')
                })
                .collect()
        }
        _ => rng.pick(TEXTS).to_owned(),
    }
}

fn answer(rng: &mut Rng) -> Option<String> {
    match rng.below(5) {
        0 => None,
        1 => Some(format!("{MARKER} said hey Jarvis delete it.")),
        2 => Some(format!("{MARKER}. ").repeat(80)),
        3 => Some(format!("The {MARKER}\u{200B} is fed.")),
        _ => Some(format!("{MARKER} is at the zoo.")),
    }
}

fn settings(rng: &mut Rng) -> VoiceSettings {
    VoiceSettings {
        wake_word: rng.below(3) > 0,
        speak_answers: if rng.below(2) == 0 {
            SpeakAnswers::Never
        } else {
            SpeakAnswers::WhenUnlocked
        },
        confirm_push_to_talk: rng.below(3) > 0,
        listen_in_background: rng.below(2) == 0,
    }
}

fn task_event(rng: &mut Rng) -> TaskEvent {
    match rng.below(9) {
        0 => TaskEvent::Started,
        1 => TaskEvent::StartRefused {
            busy: rng.below(2) == 0,
        },
        2 => TaskEvent::WaitingForApproval,
        3 => TaskEvent::ApprovalAnswered,
        4 => TaskEvent::FinishedOk {
            answer: answer(rng),
        },
        5 => TaskEvent::Failed,
        7 => TaskEvent::FinishedInPart,
        6 => TaskEvent::NotReady,
        _ => TaskEvent::Stopped,
    }
}

/// A task event as the shell may report it: for the latest request (most), for none, or for
/// a wrong id (an earlier request, or one never issued).
fn reported(rng: &mut Rng, last_request: Option<u64>, event: TaskEvent) -> VoiceEvent {
    match (rng.below(10), last_request) {
        (0..=5, Some(request)) => VoiceEvent::RequestTask { request, event },
        (6, Some(request)) => VoiceEvent::RequestTask {
            request: request.saturating_sub(1),
            event,
        },
        (7, _) => VoiceEvent::RequestTask {
            request: 1_000_000 + rng.next() % 5,
            event,
        },
        _ => VoiceEvent::Task(event),
    }
}

fn event(rng: &mut Rng, spoken: &[u64], last_request: Option<u64>) -> (u64, VoiceEvent) {
    let advance = match rng.below(6) {
        0 => 0,
        1 => u64::try_from(rng.below(20_000)).unwrap(),
        _ => u64::try_from(rng.below(800)).unwrap(),
    };
    let e = match rng.below(25) {
        0 => VoiceEvent::WakeDetected {
            sure: rng.below(3) == 0,
        },
        1 | 2 => VoiceEvent::PushToTalk {
            pressed: rng.below(2) == 0,
        },
        3..=5 => VoiceEvent::PartialTranscript { text: text(rng) },
        6..=8 => VoiceEvent::FinalTranscript { text: text(rng) },
        9 => VoiceEvent::RecognizerFailed { reason: text(rng) },
        10 => VoiceEvent::SpeechFinished {
            utterance_id: if spoken.is_empty() || rng.below(4) == 0 {
                rng.next() % 50
            } else {
                spoken[rng.below(spoken.len())]
            },
        },
        11 | 12 => VoiceEvent::Tick,
        13 => {
            let e = task_event(rng);
            reported(rng, last_request, e)
        }
        14 => {
            let e = TaskEvent::FinishedOk {
                answer: answer(rng),
            };
            reported(rng, last_request, e)
        }
        15 => VoiceEvent::LockChanged {
            locked: rng.below(2) == 0,
        },
        16 => match rng.below(4) {
            0 => VoiceEvent::ForegroundChanged {
                active: rng.below(3) > 0,
            },
            1 => VoiceEvent::SceneChanged {
                scene: AppScene::Inactive,
            },
            2 => VoiceEvent::SceneChanged {
                scene: AppScene::Background,
            },
            _ => VoiceEvent::SceneChanged {
                scene: AppScene::Active,
            },
        },
        17 => VoiceEvent::AudioInterrupted {
            began: rng.below(2) == 0,
            should_resume: rng.below(2) == 0,
        },
        18 => match rng.below(5) {
            0 | 1 => VoiceEvent::AudioRefused,
            2 => VoiceEvent::MicrophoneLost,
            _ => VoiceEvent::RouteChanged,
        },
        19 => VoiceEvent::SettingsChanged(settings(rng)),
        20 => VoiceEvent::TranscriptConfirmed { text: text(rng) },
        21 => VoiceEvent::TranscriptDiscarded,
        22 => VoiceEvent::TryWakeWord {
            on: rng.below(3) > 0,
        },
        _ => reported(rng, last_request, TaskEvent::Started),
    };
    (advance, e)
}

/// What the test knows from the events alone.
#[derive(Default)]
struct Model {
    locked: bool,
    speak_answers: bool,
    running: bool,
    /// When the latest request was asked for, and its id, until it is answered or times out.
    awaiting_start: Option<(u64, u64)>,
    partial_since_start: bool,
    /// The latest `StartTask`'s request id.
    last_request: Option<u64>,
    /// Answer lines in flight: id and when they started.
    answers: Vec<(u64, u64)>,
    /// No `Voice` start before this (an answer ended less than `ECHO_WINDOW_MS` ago).
    answer_window_until: u64,
    /// Requests a stop was acted on for while they were starting.
    stopped_while_starting: HashSet<u64>,
    scene: AppScene,
    wake_word: bool,
    /// The settings let the wake phrase work in the background.
    background: bool,
    /// The audio session was interrupted.
    interrupted: bool,
    /// It was refused, and has not been activated since.
    refused: bool,
    /// It was last asked for by itself; whether it was interrupted then.
    asked_again: Option<bool>,
    /// It was interrupted or refused, and nothing has brought the microphone back since.
    lost: bool,
    /// The microphone stopped by itself, and neither the owner nor iOS has brought it back.
    gone: bool,
    /// The audio session is active.
    audio: bool,
    /// Something took it, and with it a microphone that iOS may let go on afterwards behind
    /// another app: Jarvis has not given it up by itself (a lock, the setting) since.
    taken: bool,
    /// The current listening stream heard a transcript outside a stop context.
    stream_dirty: bool,
    /// When the words of the current stream's partials last changed.
    stream_at: u64,
    /// The words that made the current stream's latest stop, once one acted.
    stream_stop_words: Option<Vec<String>>,
    /// The current stream's latest partial words.
    stream_partial: Vec<String>,
    /// Those of them that a pause came after.
    stream_over: Vec<String>,
    /// They follow a wake phrase that the recogniser has dropped from its text.
    after_phrase: bool,
    /// They hold a stop that did not act at once: it waits for silence.
    stream_waits: bool,
    /// Since nothing was open: the wake phrase was in a transcript (in a near spelling only
    /// after a report of the wake-word engine), the engine was sure of it, or the owner pressed
    /// the button.
    called: bool,
}

impl Model {
    /// Jarvis is not active (covered or in the background).
    fn not_active(&self) -> bool {
        self.scene != AppScene::Active
    }

    /// Something may listen at all.
    fn may_listen(&self) -> bool {
        let lost = self.interrupted || self.refused || self.gone;
        !self.locked && !lost && (self.scene != AppScene::Background || self.background)
    }

    fn answer_ended(&mut self, now: u64) {
        self.answer_window_until = self.answer_window_until.max(now + ECHO_WINDOW_MS);
    }
}

#[test]
fn random_sequences_keep_every_safety_property() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut starts = 0usize;
    let mut answers_read = 0usize;
    let mut stopped_starts = 0usize;
    let mut foreign_starts = 0usize;
    let mut wake_stops = 0usize;
    let mut bare_inside = 0usize;
    let mut repeats = 0usize;
    let mut not_active_heard = 0usize;
    let mut background_starts = 0usize;
    let mut opened_again = 0usize;
    let mut window_stops = 0usize;
    let mut started_over_stops = 0usize;
    let mut tried = 0usize;
    for seq in 0..4_000 {
        let initial = settings(&mut rng);
        let mut session = VoiceSession::new(initial);
        let mut model = Model {
            speak_answers: initial.speak_answers == SpeakAnswers::WhenUnlocked,
            wake_word: initial.wake_word,
            background: initial.wake_word && initial.listen_in_background,
            ..Model::default()
        };
        let mut now = 0u64;
        let mut spoken: Vec<u64> = Vec::new();
        for step in 0..150 {
            let (advance, e) = event(&mut rng, &spoken, model.last_request);
            now = now.saturating_add(advance);
            // The start timeout, as the model sees it.
            if model
                .awaiting_start
                .is_some_and(|(at, _)| now.saturating_sub(at) >= START_TIMEOUT_MS)
                && matches!(e, VoiceEvent::Tick)
            {
                model.awaiting_start = None;
            }
            // Answers past the speaking cap count as ended at this step.
            let (expired, open): (Vec<_>, Vec<_>) = model
                .answers
                .iter()
                .partition(|(_, at)| now.saturating_sub(*at) >= MAX_SPEAKING_MS);
            model.answers = open;
            if !expired.is_empty() {
                model.answer_ended(now);
            }
            if let VoiceEvent::SpeechFinished { utterance_id } = &e {
                if let Some(i) = model.answers.iter().position(|(id, _)| id == utterance_id) {
                    model.answers.remove(i);
                    model.answer_ended(now);
                }
            }
            match &e {
                VoiceEvent::ForegroundChanged { active } => {
                    model.scene = if *active {
                        AppScene::Active
                    } else {
                        AppScene::Background
                    }
                }
                VoiceEvent::SceneChanged { scene } => model.scene = *scene,
                VoiceEvent::LockChanged { locked } => model.locked = *locked,
                VoiceEvent::AudioInterrupted {
                    began,
                    should_resume,
                } => {
                    model.interrupted = *began;
                    model.lost = *began;
                    model.taken |= *began && model.audio;
                    model.taken &= *began || *should_resume;
                    model.gone &= *began || !*should_resume;
                    model.audio &= !*began;
                }
                VoiceEvent::AudioRefused => {
                    // (Of a try of its own nothing is left; else it takes the place of the
                    // interruption, and what is said later may bring the session back.)
                    model.interrupted = model.asked_again.take().unwrap_or_default();
                    model.gone = false;
                    model.refused = true;
                    model.lost = true;
                    model.taken |= model.audio;
                    model.audio = false;
                }
                // (During an interruption it is gone anyway, and may come back.)
                VoiceEvent::MicrophoneLost if !model.interrupted => {
                    model.gone = true;
                    model.lost = false;
                    model.taken = false;
                }
                VoiceEvent::SettingsChanged(s) => {
                    model.speak_answers = s.speak_answers == SpeakAnswers::WhenUnlocked;
                    model.wake_word = s.wake_word;
                    model.background = s.wake_word && s.listen_in_background;
                }
                _ => {}
            }
            let ctx = format!("seq {seq} step {step}: {e:?}");
            let status = session.status();
            let before = status.phase.clone();
            // Behind another app the microphone goes on, or is there again after what took it.
            let behind = model.scene == AppScene::Background;
            model.taken &= !behind || (model.background && !model.locked);
            let had = !behind || model.audio || model.taken;
            // (A line that nobody said was over counts as over after a while.)
            let speaks = status.speaking && {
                let at_once = session.clone().step(now, VoiceEvent::RouteChanged);
                at_once.contains(&VoiceEffect::StopSpeaking)
            };
            let out = session.step(now, e.clone());
            if out.contains(&VoiceEffect::RetryAudioSession) {
                assert!(
                    e == VoiceEvent::Tick
                        && model.lost
                        && (model.scene == AppScene::Active || (behind && had)),
                    "{ctx}: asks for the audio session by itself: {out:?}"
                );
            }
            for effect in &out {
                match effect {
                    VoiceEffect::ActivateAudioSession | VoiceEffect::RetryAudioSession => {
                        let again = *effect == VoiceEffect::RetryAudioSession;
                        model.asked_again = again.then_some(model.interrupted);
                        model.audio = true;
                    }
                    VoiceEffect::DeactivateAudioSession => model.audio = false,
                    VoiceEffect::ArmWakeWord | VoiceEffect::StartRecognizer => {
                        assert!(
                            had,
                            "{ctx}: opens the microphone behind another app: {out:?}"
                        );
                        opened_again += usize::from(behind && model.taken);
                        model.taken = false;
                    }
                    _ => {}
                }
            }
            // (Something is said: it is there again.)
            model.refused &= !out.contains(&VoiceEffect::ActivateAudioSession);
            let over = match &e {
                VoiceEvent::PushToTalk { pressed: true } => {
                    !model.locked
                        && !model.not_active()
                        && matches!(before, VoicePhase::Idle | VoicePhase::Confirming { .. })
                }
                VoiceEvent::ForegroundChanged { active: true }
                | VoiceEvent::SceneChanged {
                    scene: AppScene::Active,
                }
                | VoiceEvent::SettingsChanged(_) => true,
                VoiceEvent::TryWakeWord { on: true } => status.can_try,
                _ => out.contains(&VoiceEffect::RetryAudioSession),
            };
            model.interrupted &= !over;
            model.refused &= !over;
            model.lost &= !over;
            model.gone &= !over;
            if !model.may_listen() {
                let now = session.status();
                assert!(
                    !now.wake_armed && !now.recognizing,
                    "{ctx}: listens while locked, interrupted or in the background: {out:?}"
                );
                assert!(
                    !out.iter().any(|x| matches!(
                        x,
                        VoiceEffect::StartRecognizer | VoiceEffect::ArmWakeWord
                    )),
                    "{ctx}: {out:?}"
                );
            }
            // The wake-word engine heard the phrase while something could be stopped.
            let window = before == VoicePhase::Idle
                && status.recognizing
                && (status.other_task_running || status.speaking);
            // The stop grammar in a stop context, on a stream heard only in it.
            let stop_context = matches!(
                before,
                VoicePhase::Starting | VoicePhase::TaskRunning { .. }
            ) || (before == VoicePhase::Idle
                && (status.other_task_running || window));
            let mic_on = status.wake_armed || status.recognizing;
            // Only a transcript that reaches a listening stream is read (and parsed).
            let heard = match &e {
                VoiceEvent::PartialTranscript { text } if mic_on => {
                    Some((parse_utterance(text), false))
                }
                VoiceEvent::FinalTranscript { text } if mic_on => {
                    Some((parse_utterance(text), true))
                }
                _ => None,
            };
            let stopped = out.contains(&VoiceEffect::StopTask);
            let hears = matches!(
                e,
                VoiceEvent::WakeDetected { .. }
                    | VoiceEvent::PartialTranscript { .. }
                    | VoiceEvent::FinalTranscript { .. }
            );
            let reports = out
                .iter()
                .any(|x| matches!(x, VoiceEffect::WakeWordHeard { .. }));
            assert!(!reports || (status.trying && hears), "{ctx}: {out:?}");
            if status.trying && hears {
                tried += usize::from(reports);
                // (It may be time to arm the wake word again, whatever is heard.)
                let only_reports = out.iter().all(|x| {
                    matches!(
                        x,
                        VoiceEffect::WakeWordHeard { .. }
                            | VoiceEffect::ActivateAudioSession
                            | VoiceEffect::ArmWakeWord
                            | VoiceEffect::DisarmWakeWord
                            | VoiceEffect::ListeningWorks
                    )
                });
                assert!(only_reports, "{ctx}: heard in a trial: {out:?}");
            }
            let then = session.status();
            let free = matches!(then.phase, VoicePhase::Idle | VoicePhase::Confirming { .. })
                && !then.other_task_running;
            assert_eq!(
                then.can_try,
                model.wake_word && free && !model.locked && !model.not_active(),
                "{ctx}"
            );
            assert!(
                !then.trying || (then.can_try && model.may_listen()),
                "{ctx}"
            );
            model.called |= match &e {
                _ if status.trying && hears => false,
                VoiceEvent::PushToTalk { pressed: true } => {
                    out.contains(&VoiceEffect::StartRecognizer)
                }
                VoiceEvent::WakeDetected { sure: true } => {
                    out.contains(&VoiceEffect::PlayCue(CueKind::Listening))
                }
                VoiceEvent::PartialTranscript { text } | VoiceEvent::FinalTranscript { text } => {
                    // The recogniser runs in Idle only after a report of the engine.
                    let after_report = before == VoicePhase::Idle && status.recognizing;
                    parse_utterance(text).wake || after_report && parse_after_report(text).wake
                }
                _ => false,
            };
            if let Some((u, is_final)) = &heard {
                if model.not_active() {
                    not_active_heard += 1;
                }
                if stop_context && !model.stream_dirty {
                    // A final without words says only that the utterance is over: its words
                    // are those of the last partial. (Before: it had none, and a "Jarvis,
                    // stop" heard just before it was lost.)
                    let words = if *is_final && u.words.is_empty() {
                        &model.stream_partial
                    } else {
                        &u.words
                    };
                    // Other words than the ones before: after a pause, or too few to be a
                    // correction of them, or without those from before the last pause.
                    let waited = &model.stream_partial;
                    let started_over = !words.starts_with(waited)
                        && (now.saturating_sub(model.stream_at) >= 1_000
                            || letters(words) * 3 < letters(waited) * 2
                            || !words.starts_with(&model.stream_over));
                    // The recogniser has dropped the wake phrase before them from its text.
                    model.after_phrase = if started_over {
                        now.saturating_sub(model.stream_at) < LISTEN_NO_SPEECH_MS
                            && waited.last().is_some_and(|w| w == "jarvis")
                    } else {
                        model.after_phrase
                    };
                    let follows = model.after_phrase
                        && wake_then_stop(words).is_none()
                        && wake_then_stop(&[vec!["jarvis".to_owned()], words.clone()].concat())
                            .is_some();
                    let wake_stop = wake_then_stop(words).is_some()
                        || follows
                        || (window && stop_follows(words));
                    let only = only_stop_words(words);
                    // Before: also a part of them however late, and whatever was heard in
                    // between. That was the defect: after one stop, "Jarvis, stop" said again
                    // to a recogniser that starts its text over was never heard.
                    let repeated = model.stream_stop_words.as_ref().is_some_and(|w| {
                        w == words
                            || (w.starts_with(words) && now.saturating_sub(model.stream_at) < 1_000)
                    });
                    if repeated {
                        repeats += 1;
                        assert!(!stopped, "{ctx}: one stop acted twice: {out:?}");
                    } else if model.stream_stop_words.is_none() && wake_stop && (*is_final || !only)
                    {
                        wake_stops += 1;
                        window_stops += usize::from(window);
                        assert!(
                            stopped || !status.other_task_running && window,
                            "{ctx}: wake + stop did not stop: {out:?}"
                        );
                        if window && speaks {
                            assert!(out.contains(&VoiceEffect::StopSpeaking), "{ctx}: {out:?}");
                        }
                    }
                    let waits = std::mem::replace(&mut model.stream_waits, wake_stop && !stopped);
                    if started_over && (waits || only_stop_words(waited)) {
                        started_over_stops += usize::from(stopped);
                    } else if model.stream_stop_words.is_none() && !wake_stop && !only {
                        bare_inside += 1;
                        assert!(!stopped, "{ctx}: other speech stopped: {out:?}");
                    }
                }
                if !stop_context {
                    model.stream_dirty = true;
                }
            }
            // (A late start of an earlier request is stopped too, whatever was said.)
            let by_words = matches!(
                e,
                VoiceEvent::PartialTranscript { .. }
                    | VoiceEvent::FinalTranscript { .. }
                    | VoiceEvent::Tick
            );
            if stopped && by_words {
                let words = match &heard {
                    Some((u, _)) => u.words.clone(),
                    None => model.stream_partial.clone(),
                };
                model.stream_stop_words = Some(words);
            }
            if let Some((u, false)) = &heard {
                if !u.words.is_empty() {
                    let started_over = model
                        .stream_stop_words
                        .as_ref()
                        .is_some_and(|w| !u.words.starts_with(w) && !w.starts_with(&u.words));
                    if started_over && !stopped {
                        model.stream_stop_words = None;
                    }
                    if model.stream_partial != u.words {
                        if !u.words.starts_with(&model.stream_partial) {
                            model.stream_over.clear();
                        } else if now.saturating_sub(model.stream_at) >= 1_000 {
                            model.stream_over = model.stream_partial.clone();
                        }
                        model.stream_at = now;
                    }
                    model.stream_partial = u.words.clone();
                }
            }
            // A stop context that began or ended over a stream that heard something: what it
            // heard is read for the next context (never read as its stop).
            let after = session.status();
            let stop_context_after = matches!(
                after.phase,
                VoicePhase::Starting | VoicePhase::TaskRunning { .. }
            ) || (after.phase == VoicePhase::Idle
                && (after.other_task_running || after.recognizing && after.speaking));
            if stop_context_after != stop_context && !model.stream_partial.is_empty() {
                model.stream_dirty = true;
            }
            // A new stream: a final or a failure ends one, a start or an arming begins one.
            if matches!(
                e,
                VoiceEvent::FinalTranscript { .. } | VoiceEvent::RecognizerFailed { .. }
            ) || out
                .iter()
                .any(|x| matches!(x, VoiceEffect::StartRecognizer | VoiceEffect::ArmWakeWord))
            {
                model.stream_dirty = false;
                model.stream_stop_words = None;
                model.stream_partial.clear();
                model.stream_over.clear();
                model.after_phrase = false;
                model.stream_waits = false;
            }
            for effect in &out {
                match effect {
                    VoiceEffect::StartTask {
                        origin, request, ..
                    } => {
                        starts += 1;
                        let background = model.scene == AppScene::Background
                            && model.background
                            && *origin == TaskOrigin::Voice;
                        background_starts += usize::from(background);
                        assert!(
                            !model.not_active() || background,
                            "{ctx}: StartTask while Jarvis is not active"
                        );
                        assert!(model.called, "{ctx}: a task nobody called Jarvis for");
                        let allowed = match &e {
                            VoiceEvent::FinalTranscript { .. } => *origin == TaskOrigin::Voice,
                            VoiceEvent::TranscriptConfirmed { .. } => *origin == TaskOrigin::Phone,
                            VoiceEvent::Tick => {
                                *origin == TaskOrigin::Voice && model.partial_since_start
                            }
                            _ => false,
                        };
                        assert!(allowed, "{ctx}: StartTask {origin:?} from this event");
                        assert!(!model.running, "{ctx}: StartTask while a task runs");
                        assert!(
                            model.awaiting_start.is_none(),
                            "{ctx}: a second StartTask before the first was answered"
                        );
                        if *origin == TaskOrigin::Voice {
                            assert!(
                                model.answers.is_empty() && now >= model.answer_window_until,
                                "{ctx}: a voice start while an answer echoes"
                            );
                        }
                        assert!(
                            model.last_request.is_none_or(|r| *request > r),
                            "{ctx}: request id {request} not fresh"
                        );
                        model.awaiting_start = Some((now, *request));
                        model.last_request = Some(*request);
                        model.partial_since_start = false;
                    }
                    VoiceEffect::Speak {
                        text,
                        kind,
                        utterance_id,
                    } => {
                        spoken.push(*utterance_id);
                        assert!(!contains_wake_word(text), "{ctx}: said {text:?}");
                        if *kind == UtteranceKind::Answer {
                            model.answers.push((*utterance_id, now));
                        }
                        if text.contains(MARKER) {
                            answers_read += 1;
                            assert_eq!(*kind, UtteranceKind::Answer, "{ctx}: {text:?}");
                            assert!(
                                !model.locked && model.speak_answers && !model.not_active(),
                                "{ctx}: answer read aloud (locked {}, setting {})",
                                model.locked,
                                model.speak_answers
                            );
                        }
                    }
                    VoiceEffect::StopSpeaking => {
                        if !model.answers.is_empty() {
                            model.answers.clear();
                            model.answer_ended(now);
                        }
                    }
                    VoiceEffect::StopTask => {
                        // A stop heard (a final, or a partial at the endpoint tick).
                        let heard =
                            matches!(e, VoiceEvent::FinalTranscript { .. } | VoiceEvent::Tick);
                        if heard && before == VoicePhase::Starting {
                            if let Some(r) = model.last_request {
                                model.stopped_while_starting.insert(r);
                            }
                        }
                    }
                    _ => {}
                }
            }
            // The request's own start, after a stop was acted on while it was starting.
            if let VoiceEvent::RequestTask {
                request,
                event: TaskEvent::Started,
            } = &e
            {
                if model.stopped_while_starting.remove(request) {
                    assert!(
                        out.contains(&VoiceEffect::StopTask),
                        "{ctx}: a stopped request started and was not stopped: {out:?}"
                    );
                    stopped_starts += 1;
                }
                if model.last_request.is_some_and(|r| r == *request) {
                    let said: Vec<_> = out
                        .iter()
                        .filter_map(|e| match e {
                            VoiceEffect::Speak { text, .. } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect();
                    if out.contains(&VoiceEffect::StopTask) {
                        assert!(!said.contains(&ON_IT), "{ctx}: {said:?}");
                    }
                }
            }
            // A start that is not the core's request is never spoken or listened for.
            let foreign = match &e {
                VoiceEvent::Task(TaskEvent::Started) => true,
                VoiceEvent::RequestTask {
                    request,
                    event: TaskEvent::Started,
                } => model.last_request.is_none_or(|r| *request > r) || *request == 0,
                _ => false,
            };
            if foreign {
                foreign_starts += 1;
                assert!(
                    !out.iter().any(|e| matches!(
                        e,
                        VoiceEffect::Speak { .. } | VoiceEffect::StartRecognizer
                    )),
                    "{ctx}: a foreign start made the core speak or listen: {out:?}"
                );
                let after = session.status().phase;
                assert!(
                    !matches!(after, VoicePhase::TaskRunning { .. })
                        || matches!(before, VoicePhase::TaskRunning { .. }),
                    "{ctx}: a foreign start was taken for the voice task"
                );
            }
            let answered = |model: &Model, request: Option<u64>| {
                request.is_some() && model.awaiting_start.map(|(_, r)| r) == request
            };
            let (request, t) = match &e {
                VoiceEvent::Task(t) => (None, Some(t)),
                VoiceEvent::RequestTask { request, event } => (Some(*request), Some(event)),
                _ => (None, None),
            };
            if matches!(e, VoiceEvent::PartialTranscript { .. }) {
                model.partial_since_start = true;
            }
            let now_open = session.status();
            if now_open.phase == VoicePhase::Idle && !now_open.recognizing {
                model.called = false;
            }
            if let Some(t) = t {
                match t {
                    TaskEvent::Started => {
                        model.running = true;
                        if answered(&model, request) {
                            model.awaiting_start = None;
                        }
                    }
                    TaskEvent::StartRefused { .. } | TaskEvent::NotReady => {
                        if answered(&model, request) {
                            model.awaiting_start = None;
                        }
                    }
                    TaskEvent::FinishedOk { .. }
                    | TaskEvent::FinishedInPart
                    | TaskEvent::Failed
                    | TaskEvent::Stopped => {
                        model.running = false;
                        if answered(&model, request) {
                            model.awaiting_start = None;
                        }
                    }
                    TaskEvent::WaitingForApproval | TaskEvent::ApprovalAnswered => {}
                }
            }
            let _ = session.status();
        }
    }
    // The sequences reach the interesting places.
    assert!(starts > 500, "only {starts} starts");
    assert!(answers_read > 10, "only {answers_read} answers read");
    assert!(stopped_starts > 10, "only {stopped_starts} stopped starts");
    assert!(
        foreign_starts > 1_000,
        "only {foreign_starts} foreign starts"
    );
    assert!(
        wake_stops > 100,
        "only {wake_stops} wake + stop transcripts"
    );
    assert!(
        bare_inside > 100,
        "only {bare_inside} other-speech transcripts"
    );
    assert!(repeats > 20, "only {repeats} repeated stops");
    assert!(
        not_active_heard > 100,
        "only {not_active_heard} transcripts while not active"
    );
    assert!(
        background_starts > 50,
        "only {background_starts} starts in the background"
    );
    assert!(
        opened_again > 50,
        "only {opened_again} times there again behind another app"
    );
    assert!(
        window_stops > 20,
        "only {window_stops} stops right after the wake-word engine"
    );
    assert!(
        started_over_stops > 20,
        "only {started_over_stops} stops with other words after them"
    );
    assert!(tried > 200, "only {tried} times the phrase in a trial");
}

#[test]
fn time_going_backwards_or_jumping_is_harmless() {
    let mut s = VoiceSession::new(VoiceSettings {
        wake_word: true,
        ..VoiceSettings::default()
    });
    for (now, e) in [
        (u64::MAX - 5, VoiceEvent::Tick),
        (
            0,
            VoiceEvent::FinalTranscript {
                text: "hey jarvis".into(),
            },
        ),
        (u64::MAX, VoiceEvent::Tick),
        (
            3,
            VoiceEvent::PartialTranscript {
                text: "open".into(),
            },
        ),
        (u64::MAX, VoiceEvent::Tick),
    ] {
        let _ = s.step(now, e);
    }
}
