//! Recognised speech: any transcript through the parser, and whole voice sessions under
//! random events.

use jarvis_proto::TaskOrigin;
use jarvis_safety::is_invisible;
use jarvis_voice::{
    answer_line, clean_spoken, contains_wake_word, parse_utterance, AppScene, SpeakAnswers,
    TaskEvent, VoiceEffect, VoiceEvent, VoicePhase, VoiceSession, VoiceSettings, MAX_REQUEST_CHARS,
};

use crate::bytes::Src;
use crate::text::{disguise, text};

const SAID: &[&str] = &[
    "hey jarvis",
    "Hey Jarvis, open Settings",
    "jarvis stop",
    "stop",
    "never mind",
    "cancel",
    "ok jarvis delete my photos",
    "yes",
    "open the door",
    "jarvis",
    "hey jarvis hey jarvis",
    "I need your approval on the phone",
    "stop the music",
    "hey service",
    "",
];

/// The mark of an answer a task gave.
const ANSWER: &str = "zebra";

fn said(s: &mut Src<'_>) -> String {
    match s.below(6) {
        0..=2 => (*s.pick(SAID)).to_owned(),
        3 => {
            let t = *s.pick(SAID);
            disguise(s, t)
        }
        4 => format!("{} {}", s.pick(SAID), text(s)),
        _ => text(s),
    }
}

/// One transcript.
fn transcript(t: &str) {
    let u = parse_utterance(t);
    assert_eq!(u, parse_utterance(t));
    assert!(u.request_words.len() <= u.words.len());
    // The request alone says the same request.
    if !u.wake && !u.too_long {
        let again = parse_utterance(&u.request);
        assert_eq!(again.request_words, u.request_words, "{t:?}");
    }
    assert!(!u
        .request
        .chars()
        .any(|c| jarvis_safety::is_invisible(c) || c == '\n'));
    let clean = clean_spoken(t);
    assert_eq!(clean, clean_spoken(&clean), "cleaning twice changes {t:?}");
    if let Some(line) = answer_line(t) {
        assert!(
            !contains_wake_word(&line),
            "a spoken line wakes the phone: {line:?}"
        );
        assert!(
            line.chars().count() < 400,
            "{} characters aloud",
            line.chars().count()
        );
    }
}

fn task(s: &mut Src<'_>) -> TaskEvent {
    match s.below(8) {
        0 | 1 => TaskEvent::Started,
        2 => TaskEvent::StartRefused { busy: s.chance(50) },
        3 => TaskEvent::WaitingForApproval,
        4 => TaskEvent::ApprovalAnswered,
        5 => TaskEvent::FinishedOk {
            answer: s.chance(80).then(|| format!("{ANSWER}. {}", text(s))),
        },
        6 => TaskEvent::Failed,
        _ => TaskEvent::Stopped,
    }
}

/// The letters and digits of `text`, whatever stands or hides between them.
fn letters(text: &str) -> String {
    let shown = text
        .chars()
        .filter(|c| c.is_alphanumeric() && !is_invisible(*c));
    shown.flat_map(char::to_lowercase).collect()
}

/// A whole session.
fn session(s: &mut Src<'_>) {
    let mut settings = VoiceSettings {
        wake_word: s.chance(70),
        speak_answers: *s.pick(&[SpeakAnswers::WhenUnlocked, SpeakAnswers::Never]),
        confirm_push_to_talk: s.chance(60),
        listen_in_background: s.chance(40),
    };
    // Where Jarvis stands, and whether a call has the microphone: until its end is reported,
    // the owner comes back, touches the button or changes the settings, or voice asks for the
    // audio session again.
    let (mut scene, mut interrupted) = (AppScene::Active, false);
    let mut v = VoiceSession::new(settings);
    let (mut now, mut locked, mut request) = (0u64, false, 0u64);
    let mut spoken: Vec<u64> = Vec::new();
    let trace = std::env::var_os("TRACE").is_some();
    // Everything that was heard.
    let mut heard = String::new();
    for _ in 0..120 {
        if s.done() {
            break;
        }
        now = match s.below(20) {
            0 => now.saturating_sub(500),
            1 => now.saturating_add(u64::from(s.u16()) * 40),
            _ => now.saturating_add(u64::from(s.u8()) * 8),
        };
        let event = match s.below(22) {
            0 | 1 => VoiceEvent::WakeDetected { sure: s.chance(60) },
            2 | 3 => VoiceEvent::PushToTalk {
                pressed: s.chance(60),
            },
            4..=7 => VoiceEvent::PartialTranscript { text: said(s) },
            8..=10 => VoiceEvent::FinalTranscript { text: said(s) },
            11 => VoiceEvent::RecognizerFailed { reason: text(s) },
            12 => VoiceEvent::SpeechFinished {
                utterance_id: spoken.pop().unwrap_or(s.u64()),
            },
            13 | 14 => VoiceEvent::Tick,
            15 => VoiceEvent::Task(task(s)),
            16 | 17 => VoiceEvent::RequestTask {
                request: if s.chance(85) { request } else { s.u64() },
                event: task(s),
            },
            18 => {
                locked = s.chance(40);
                VoiceEvent::LockChanged { locked }
            }
            19 => {
                scene = *s.pick(&[
                    AppScene::Active,
                    AppScene::Active,
                    AppScene::Inactive,
                    AppScene::Background,
                ]);
                VoiceEvent::SceneChanged { scene }
            }
            20 if s.chance(25) => VoiceEvent::AudioRefused,
            20 => {
                interrupted = s.chance(50);
                VoiceEvent::AudioInterrupted {
                    began: interrupted,
                    should_resume: s.chance(50),
                }
            }
            _ => {
                if s.chance(50) {
                    VoiceEvent::TranscriptConfirmed { text: said(s) }
                } else {
                    settings.wake_word = s.chance(60);
                    settings.listen_in_background = s.chance(40);
                    VoiceEvent::SettingsChanged(settings)
                }
            }
        };
        if let VoiceEvent::PartialTranscript { text }
        | VoiceEvent::FinalTranscript { text }
        | VoiceEvent::TranscriptConfirmed { text } = &event
        {
            heard.push_str(&letters(text));
            heard.push('\n');
        }
        let touched = matches!(event, VoiceEvent::TranscriptConfirmed { .. });
        let running = matches!(v.status().phase, VoicePhase::TaskRunning { .. });
        let effects = v.step(now, event.clone());
        if trace {
            eprintln!("{now} ms: {event:?}\n    -> {effects:?}");
        }
        let owner_acts = match &event {
            VoiceEvent::PushToTalk { pressed } => *pressed && !locked && scene == AppScene::Active,
            VoiceEvent::SceneChanged { scene } => *scene == AppScene::Active,
            VoiceEvent::SettingsChanged(_) => true,
            _ => false,
        };
        // Whoever asks iOS for the sound and is not refused has it back.
        let asks = effects.iter().any(|e| {
            matches!(
                e,
                VoiceEffect::ActivateAudioSession | VoiceEffect::RetryAudioSession
            )
        });
        interrupted &= !owner_acts && !asks;
        assert!(
            effects.len() < 20,
            "{} effects for {event:?}",
            effects.len()
        );
        for e in effects {
            match e {
                VoiceEffect::Speak {
                    text, utterance_id, ..
                } => {
                    assert!(!contains_wake_word(&text), "{text:?} wakes the phone");
                    if text.contains(ANSWER) {
                        assert!(!locked, "an answer was read aloud on a locked phone");
                        assert_eq!(settings.speak_answers, SpeakAnswers::WhenUnlocked);
                    }
                    spoken.push(utterance_id);
                }
                VoiceEffect::StartTask {
                    text,
                    origin,
                    request: r,
                } => {
                    // A touch on Start is the owner's own, whatever the lock says by then.
                    assert!(
                        !locked || origin == TaskOrigin::Phone,
                        "a voice started a task on a locked phone"
                    );
                    if origin == TaskOrigin::Voice {
                        assert!(!interrupted, "a voice started a task during a call");
                        let behind = settings.wake_word && settings.listen_in_background;
                        assert!(
                            scene == AppScene::Active || (scene == AppScene::Background && behind),
                            "a voice started a task while Jarvis was {scene:?}"
                        );
                    }
                    assert!(!running, "a second task was started");
                    assert!(
                        origin != TaskOrigin::Phone || touched,
                        "a voice passed for a touch"
                    );
                    assert!(text.chars().count() <= MAX_REQUEST_CHARS && !text.trim().is_empty());
                    let made_up = text
                        .split_whitespace()
                        .find(|w| !heard.contains(&letters(w)));
                    assert_eq!(made_up, None, "nobody said this word of {text:?}");
                    request = r;
                }
                _ => {}
            }
        }
    }
}

/// Transcripts and sessions.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    if s.u8() & 1 == 0 {
        let t = said(&mut s);
        transcript(&t);
    } else {
        session(&mut s);
    }
}
