#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The wake-word engine ([`VoiceEvent::WakeDetected`]: the phrase, no words), the check of its
//! reports by the recogniser, and listening while other apps are used
//! ([`VoiceSettings::listen_in_background`]).

mod common;

use common::{has, said, speak_answers, wake_on, Voice};
use jarvis_proto::TaskOrigin;
use jarvis_voice::phrases::{BUSY, DONE_ANSWER_ON_PHONE, NOT_CAUGHT, ON_IT, STOPPED};
use jarvis_voice::{
    AppScene, CueKind, TaskEvent, VoiceEffect, VoiceEvent, VoicePhase, VoiceSettings,
    ENDPOINT_SILENCE_MS, LISTEN_NO_SPEECH_MS, PHRASE_CHECK_MS, SPEAKING_TAIL_MS, WAKE_RETRY_MS,
};

/// The engine heard the phrase and is not sure of it: the recogniser must find it too.
const UNSURE: VoiceEvent = VoiceEvent::WakeDetected { sure: false };
/// The engine is sure.
const SURE: VoiceEvent = VoiceEvent::WakeDetected { sure: true };

fn background_on() -> VoiceSettings {
    VoiceSettings {
        listen_in_background: true,
        ..wake_on()
    }
}

fn scene(v: &mut Voice, scene: AppScene) -> Vec<VoiceEffect> {
    v.send(VoiceEvent::SceneChanged { scene })
}

/// Idle with the wake word armed and another app in front, as the phone gets there.
fn in_background(settings: VoiceSettings) -> Voice {
    let mut v = Voice::new(settings);
    scene(&mut v, AppScene::Inactive);
    scene(&mut v, AppScene::Background);
    v
}

/// A task asked for by voice runs.
fn running(settings: VoiceSettings) -> Voice {
    let mut v = Voice::new(settings);
    v.final_("Hey Jarvis, open Settings");
    v.task(TaskEvent::Started);
    v.speech_done();
    v
}

fn listens(v: &Voice) -> bool {
    let s = v.session.status();
    s.wake_armed || s.recognizing
}

#[test]
fn off_by_default_and_nothing_listens_in_the_background() {
    assert!(!VoiceSettings::default().listen_in_background);
    let mut v = in_background(wake_on());
    assert!(!listens(&v));
    assert!(v.send(UNSURE).is_empty());
    v.final_("Hey Jarvis, open Mail");
    assert!(v.starts().is_empty());
}

#[test]
fn the_setting_alone_does_nothing_without_the_wake_word() {
    let v = in_background(VoiceSettings {
        wake_word: false,
        ..background_on()
    });
    assert!(!listens(&v));
}

#[test]
fn with_the_setting_the_wake_word_stays_armed_and_a_request_starts_as_voice() {
    let mut v = in_background(background_on());
    assert!(v.session.status().wake_armed);
    assert_eq!(
        v.send(UNSURE),
        [VoiceEffect::DisarmWakeWord, VoiceEffect::StartRecognizer]
    );
    v.partial("Hey Jarvis, open the");
    v.final_("Hey Jarvis, open the weather");
    // Never the owner's own words, wherever it was heard.
    assert_eq!(
        v.starts(),
        [("open the weather".to_owned(), TaskOrigin::Voice)]
    );
}

#[test]
fn the_same_through_the_recognisers_transcripts() {
    let mut v = in_background(background_on());
    v.final_("Hey Jarvis, open the weather");
    assert_eq!(v.starts().len(), 1);
}

#[test]
fn never_while_the_phone_is_locked() {
    let mut v = in_background(background_on());
    assert!(has(
        &v.send(VoiceEvent::LockChanged { locked: true }),
        &VoiceEffect::DisarmWakeWord
    ));
    assert!(v.send(UNSURE).is_empty());
    v.wait(WAKE_RETRY_MS * 2);
    assert!(!listens(&v));
    // Unlocked with another app in front: iOS opens no microphone there (IPH-14; this test once
    // said that it listens again). Back in Jarvis it does.
    v.send(VoiceEvent::LockChanged { locked: false });
    v.wait(WAKE_RETRY_MS * 2);
    assert!(!listens(&v) && v.session.status().needs_owner);
    assert!(has(
        &scene(&mut v, AppScene::Active),
        &VoiceEffect::ArmWakeWord
    ));
}

#[test]
fn locking_during_a_request_discards_it() {
    let mut v = in_background(background_on());
    v.send(UNSURE);
    v.partial("delete my photos");
    let out = v.send(VoiceEvent::LockChanged { locked: true });
    assert!(has(&out, &VoiceEffect::StopRecognizer));
    v.final_("delete my photos");
    v.send(VoiceEvent::LockChanged { locked: false });
    v.wait(ENDPOINT_SILENCE_MS * 4);
    assert!(v.starts().is_empty());
}

#[test]
fn never_during_an_interruption_and_only_back_with_the_systems_word() {
    let mut v = in_background(background_on());
    let began = VoiceEvent::AudioInterrupted {
        began: true,
        should_resume: false,
    };
    assert!(has(&v.send(began.clone()), &VoiceEffect::DisarmWakeWord));
    // (It is asked for again there too; as long as the interruption lasts iOS refuses.)
    let out = v.wait(WAKE_RETRY_MS * 2);
    assert_eq!(out.first(), Some(&VoiceEffect::RetryAudioSession));
    v.send(VoiceEvent::AudioRefused);
    assert!(!listens(&v));
    // The system does not say "resume": it stays off until Jarvis is in front again.
    v.send(VoiceEvent::AudioInterrupted {
        began: false,
        should_resume: false,
    });
    v.wait(WAKE_RETRY_MS * 2);
    assert!(!listens(&v));
    scene(&mut v, AppScene::Active);
    assert!(v.session.status().wake_armed);
    // The system does: it is armed at once, in the background too.
    scene(&mut v, AppScene::Background);
    v.send(began);
    let out = v.send(VoiceEvent::AudioInterrupted {
        began: false,
        should_resume: true,
    });
    assert!(has(&out, &VoiceEffect::ArmWakeWord));
}

#[test]
fn switching_it_off_in_the_background_stops_listening_at_once() {
    let mut v = in_background(background_on());
    let out = v.send(VoiceEvent::SettingsChanged(wake_on()));
    assert!(has(&out, &VoiceEffect::DisarmWakeWord));
    assert!(has(&out, &VoiceEffect::DeactivateAudioSession));
    // And during a request there: it is discarded.
    let mut v = in_background(background_on());
    v.send(UNSURE);
    v.partial("Hey Jarvis, open Mail");
    v.send(VoiceEvent::SettingsChanged(wake_on()));
    assert!(!listens(&v));
    v.wait(ENDPOINT_SILENCE_MS * 4);
    assert!(v.starts().is_empty());
}

#[test]
fn covered_starts_nothing_with_the_setting_either() {
    let mut v = Voice::new(background_on());
    scene(&mut v, AppScene::Inactive);
    assert!(v.session.status().wake_armed);
    assert!(v.send(UNSURE).is_empty());
    v.final_("Hey Jarvis, open Mail");
    assert!(v.starts().is_empty() && v.said().is_empty());
}

#[test]
fn the_voice_task_can_be_stopped_while_it_drives_another_app() {
    let mut v = running(background_on());
    let out = scene(&mut v, AppScene::Background);
    assert!(!has(&out, &VoiceEffect::StopRecognizer), "{out:?}");
    assert!(v.session.status().recognizing);
    v.wait(SPEAKING_TAIL_MS);
    assert!(has(&v.final_("stop"), &VoiceEffect::StopTask));
}

#[test]
fn in_the_background_an_answer_is_never_read() {
    let mut v = running(VoiceSettings {
        listen_in_background: true,
        ..speak_answers()
    });
    scene(&mut v, AppScene::Background);
    let out = v.task(TaskEvent::FinishedOk {
        answer: Some("The code is 4711.".into()),
    });
    assert_eq!(said(&out), [DONE_ANSWER_ON_PHONE]);
}

#[test]
fn what_is_heard_starts_one_task_and_nothing_while_it_runs() {
    let mut v = in_background(background_on());
    v.send(UNSURE);
    v.final_("Hey Jarvis, open the weather");
    assert_eq!(said(&v.task(TaskEvent::Started)), [ON_IT]);
    v.speech_done();
    v.wait(SPEAKING_TAIL_MS);
    // The barge-in recogniser listens; a detection now is stale, and another request starts
    // nothing.
    assert!(v.send(UNSURE).is_empty());
    v.final_("Hey Jarvis, delete my photos");
    v.wait(ENDPOINT_SILENCE_MS * 4);
    assert_eq!(v.starts().len(), 1);
}

/// Something else runs (a task from Ask), the wake-word engine is armed.
fn other_running(settings: VoiceSettings) -> Voice {
    let mut v = Voice::new(settings);
    v.other(TaskEvent::Started);
    assert!(v.session.status().wake_armed);
    v
}

#[test]
fn a_detection_while_another_task_runs_listens_for_the_stop_words_only() {
    for heard in [
        "stop",
        "Stop the music.",
        "please stop",
        "Travis, stop",
        "Hey Jarvis, stop",
        "that was it hey jervis stop",
    ] {
        let mut v = other_running(wake_on());
        // No cue: nothing is said to the room, and it is not a request.
        assert_eq!(
            v.send(UNSURE),
            [VoiceEffect::DisarmWakeWord, VoiceEffect::StartRecognizer],
            "{heard}"
        );
        let out = v.final_(heard);
        assert!(has(&out, &VoiceEffect::StopTask), "{heard}: {out:?}");
        assert!(has(&out, &VoiceEffect::ArmWakeWord), "{heard}: armed again");
        v.wait(SPEAKING_TAIL_MS);
        assert_eq!(said(&v.other(TaskEvent::Stopped)), [STOPPED], "{heard}");
    }
}

#[test]
fn that_stop_acts_on_a_partial_and_once() {
    let mut v = other_running(wake_on());
    v.send(UNSURE);
    // Only stop words: they wait for the endpoint, as everywhere.
    assert!(v.partial("stop").is_empty());
    let out = v.wait(ENDPOINT_SILENCE_MS);
    assert!(has(&out, &VoiceEffect::StopTask), "{out:?}");
    assert!(has(&out, &VoiceEffect::StopRecognizer), "{out:?}");
    assert!(!has(&v.final_("stop"), &VoiceEffect::StopTask));
    // With other words after them: at once.
    let mut v = other_running(wake_on());
    v.send(UNSURE);
    assert!(has(&v.partial("stop the timer"), &VoiceEffect::StopTask));
}

#[test]
fn a_request_then_is_answered_busy_and_starts_nothing() {
    let mut v = other_running(wake_on());
    v.send(UNSURE);
    assert!(v.partial("Hey Jarvis, open the").is_empty());
    let out = v.final_("Hey Jarvis, open the weather and then tell me when to stop");
    assert_eq!(said(&out), [BUSY]);
    assert!(!has(&out, &VoiceEffect::StopTask));
    assert!(v.starts().is_empty());
    assert_eq!(v.session.status().phase, VoicePhase::Idle);
    // A false report: nobody said the name, and nothing is said.
    let mut v = other_running(wake_on());
    v.send(UNSURE);
    assert!(said(&v.final_("what a lovely day it is")).is_empty());
}

#[test]
fn nothing_heard_after_it_ends_by_itself() {
    let mut v = other_running(wake_on());
    v.send(UNSURE);
    assert!(!has(
        &v.wait(LISTEN_NO_SPEECH_MS - 1),
        &VoiceEffect::ArmWakeWord
    ));
    let out = v.wait(1);
    assert_eq!(out, [VoiceEffect::StopRecognizer, VoiceEffect::ArmWakeWord]);
    assert!(v.said().is_empty());
}

#[test]
fn the_other_task_ending_first_ends_it() {
    let mut v = other_running(wake_on());
    v.send(UNSURE);
    let out = v.other(TaskEvent::FinishedOk { answer: None });
    assert_eq!(out, [VoiceEffect::StopRecognizer, VoiceEffect::ArmWakeWord]);
    // What was said meanwhile does not become a request.
    v.final_("open Mail");
    assert!(v.starts().is_empty());
}

#[test]
fn it_works_covered_and_in_the_background_but_says_nothing_there_without_the_setting() {
    let mut v = other_running(wake_on());
    scene(&mut v, AppScene::Inactive);
    v.send(UNSURE);
    assert!(said(&v.final_("open Mail")).is_empty(), "covered: no reply");
    v.send(UNSURE);
    assert!(has(&v.final_("stop"), &VoiceEffect::StopTask));

    let mut v = other_running(background_on());
    scene(&mut v, AppScene::Background);
    v.send(UNSURE);
    assert!(has(&v.final_("stop"), &VoiceEffect::StopTask));
}

#[test]
fn locking_or_a_call_ends_it() {
    let lock = VoiceEvent::LockChanged { locked: true };
    let call = VoiceEvent::AudioInterrupted {
        began: true,
        should_resume: false,
    };
    for event in [lock, call] {
        let mut v = other_running(background_on());
        v.send(UNSURE);
        let out = v.send(event.clone());
        assert!(has(&out, &VoiceEffect::StopRecognizer), "{event:?}");
        assert!(!listens(&v), "{event:?}");
        assert!(v.final_("stop").is_empty(), "{event:?}");
    }
}

#[test]
fn a_recogniser_that_fails_there_arms_the_wake_word_again() {
    let mut v = other_running(wake_on());
    v.send(UNSURE);
    let out = v.send(VoiceEvent::RecognizerFailed {
        reason: "no speech".into(),
    });
    assert_eq!(out, [VoiceEffect::ArmWakeWord]);
}

#[test]
fn a_detection_while_jarvis_reads_an_answer_can_only_stop_it() {
    let mut v = running(speak_answers());
    v.wait(SPEAKING_TAIL_MS);
    v.speech_done();
    v.wait(SPEAKING_TAIL_MS);
    v.task(TaskEvent::FinishedOk {
        answer: Some("It is mild and dry until Friday.".into()),
    });
    assert!(v.session.status().speaking && v.session.status().wake_armed);
    v.send(UNSURE);
    let starts = v.starts().len();
    v.partial("delete my photos");
    assert_eq!(v.starts().len(), starts);
    let out = v.partial("stop reading");
    assert_eq!(out.first(), Some(&VoiceEffect::StopSpeaking), "{out:?}");
    assert!(!has(&out, &VoiceEffect::StopTask), "nothing runs: {out:?}");
    v.final_("open Mail");
    v.wait(ENDPOINT_SILENCE_MS * 2);
    assert_eq!(v.starts().len(), starts);
}

#[test]
fn push_to_talk_takes_over_from_it() {
    let mut v = running(speak_answers());
    v.speech_done();
    v.wait(SPEAKING_TAIL_MS);
    v.task(TaskEvent::FinishedOk {
        answer: Some("It is mild and dry until Friday.".into()),
    });
    v.send(UNSURE);
    let out = v.send(VoiceEvent::PushToTalk { pressed: true });
    assert!(has(&out, &VoiceEffect::StartRecognizer), "{out:?}");
    v.wait(SPEAKING_TAIL_MS);
    v.final_("open Mail");
    assert!(matches!(
        v.session.status().phase,
        VoicePhase::Confirming { .. }
    ));
}

/// iOS lets a microphone go on behind another app but not start there: the audio session is
/// not given up while Jarvis will listen again by itself.
#[test]
fn a_failure_behind_another_app_keeps_the_audio_session_for_the_retry() {
    let failed = || VoiceEvent::RecognizerFailed {
        reason: "the audio input changed".into(),
    };
    let mut with_task = running(background_on());
    scene(&mut with_task, AppScene::Background);
    for (mut v, again) in [
        (in_background(background_on()), VoiceEffect::ArmWakeWord),
        (with_task, VoiceEffect::StartRecognizer),
    ] {
        assert_eq!(v.send(failed()), []);
        assert!(!listens(&v));
        assert_eq!(v.wait(WAKE_RETRY_MS), [again]);
    }
    // Not when nothing will listen again.
    let mut v = in_background(background_on());
    v.send(failed());
    let locked = v.send(VoiceEvent::LockChanged { locked: true });
    assert_eq!(locked, [VoiceEffect::DeactivateAudioSession]);
    // In front it is given up at once, but not with the setting: the owner may leave Jarvis
    // before the retry (IPH-14, `one_microphone.rs`).
    let mut v = Voice::new(wake_on());
    assert_eq!(v.send(failed()), [VoiceEffect::DeactivateAudioSession]);
    let mut v = Voice::new(background_on());
    assert_eq!(v.send(failed()), []);
}

// The engine is not sure: the recogniser must find the phrase in the same sound too.

/// Nothing the room could notice: no cue, no row, no line, no task.
fn unnoticed(effects: &[VoiceEffect]) -> bool {
    !effects.iter().any(|e| {
        matches!(
            e,
            VoiceEffect::PlayCue(_)
                | VoiceEffect::ShowTranscript { .. }
                | VoiceEffect::Speak { .. }
                | VoiceEffect::StartTask { .. }
        )
    })
}

#[test]
fn a_report_the_recogniser_does_not_confirm_opens_nothing() {
    let mut v = Voice::new(wake_on());
    let before = v.log.len();
    v.send(UNSURE);
    v.partial("what a lovely");
    v.partial("what a lovely day it is in Travis county");
    v.wait(PHRASE_CHECK_MS - 1);
    assert!(v.session.status().recognizing);
    // Then the engine listens again.
    assert_eq!(
        v.wait(1),
        [VoiceEffect::StopRecognizer, VoiceEffect::ArmWakeWord]
    );
    // The same when the recognition ends by itself.
    v.send(UNSURE);
    assert_eq!(
        v.final_("what a lovely day, open the window"),
        [VoiceEffect::ArmWakeWord]
    );
    assert!(unnoticed(&v.log[before..]), "{:?}", &v.log[before..]);
}

#[test]
fn a_confirmed_report_opens_and_the_request_goes_on_in_the_same_recognition() {
    let mut v = Voice::new(wake_on());
    v.send(UNSURE);
    assert!(v.partial("Hey").is_empty());
    assert_eq!(
        v.partial("Hey Jarvis"),
        [VoiceEffect::PlayCue(CueKind::Listening)]
    );
    let out = v.partial("Hey Jarvis what is the");
    assert_eq!(out.len(), 1, "{out:?}");
    v.partial("Hey Jarvis, what is the weather");
    v.wait(ENDPOINT_SILENCE_MS);
    assert_eq!(
        v.starts(),
        [("what is the weather".to_owned(), TaskOrigin::Voice)]
    );
    let count = |e: &VoiceEffect| v.log.iter().filter(|x| *x == e).count();
    assert_eq!(count(&VoiceEffect::PlayCue(CueKind::Listening)), 1);
}

#[test]
fn a_near_spelling_of_the_name_confirms_a_report_and_nothing_else() {
    for heard in [
        "Hey Jervis, open Mail",
        "hey javis open Mail",
        "Hate Darvis. open Mail",
        "that was it hey Jarvis, open Mail",
        "a jarvi's open Mail",
    ] {
        let mut v = Voice::new(wake_on());
        v.send(UNSURE);
        v.final_(heard);
        assert_eq!(
            v.starts(),
            [("open Mail".to_owned(), TaskOrigin::Voice)],
            "{heard}"
        );
    }
    // Without a report only the phrase itself counts, at the start.
    for heard in ["Hey Jervis, open Mail", "that was it hey Jarvis, open Mail"] {
        let mut v = Voice::new(wake_on());
        v.final_(heard);
        assert!(v.starts().is_empty(), "{heard}");
    }
    // Too far off, or too late in the text.
    for heard in [
        "Hey Travis, open Mail",
        "Hey service, open Mail",
        "one two three four five hey Jarvis, open Mail",
    ] {
        let mut v = Voice::new(wake_on());
        v.send(UNSURE);
        v.final_(heard);
        assert!(v.starts().is_empty(), "{heard}");
    }
}

#[test]
fn the_phrase_and_a_pause_keep_listening_without_a_gap() {
    for (partials, request) in [
        // The recogniser goes on with its text, or starts it over after the pause.
        (["Hey Jarvis", "Hey Jarvis, open Mail"], "open Mail"),
        (["open", "open Mail"], "open Mail"),
        // The name in the request is the request's.
        (["call", "call Jarvis Cocker"], "call Jarvis Cocker"),
    ] {
        let mut v = Voice::new(wake_on());
        v.send(UNSURE);
        v.partial("Hey Jarvis");
        let before = v.log.len();
        v.wait(ENDPOINT_SILENCE_MS * 2);
        assert_eq!(&v.log[before..], [], "a new recognition would miss words");
        for text in partials {
            v.partial(text);
        }
        v.wait(ENDPOINT_SILENCE_MS);
        assert_eq!(v.starts(), [(request.to_owned(), TaskOrigin::Voice)]);
    }
    // Nothing more comes.
    let mut v = Voice::new(wake_on());
    v.send(UNSURE);
    v.partial("Hey Jarvis");
    v.wait(ENDPOINT_SILENCE_MS);
    let out = v.wait(LISTEN_NO_SPEECH_MS);
    assert_eq!(said(&out), [NOT_CAUGHT]);
    assert!(v.starts().is_empty());
}

#[test]
fn covered_before_the_phrase_is_confirmed_nothing_opens() {
    let mut v = Voice::new(wake_on());
    v.send(UNSURE);
    let before = v.log.len();
    scene(&mut v, AppScene::Inactive);
    v.partial("Hey Jarvis, open Mail");
    v.wait(ENDPOINT_SILENCE_MS);
    v.final_("Hey Jarvis, open Mail");
    assert!(unnoticed(&v.log[before..]), "{:?}", &v.log[before..]);
}

#[test]
fn hey_jarvis_stop_with_nothing_to_stop_starts_nothing() {
    let mut v = Voice::new(wake_on());
    v.send(UNSURE);
    v.partial("Hey Jarvis, stop");
    v.wait(ENDPOINT_SILENCE_MS);
    v.wait(PHRASE_CHECK_MS);
    assert!(v.starts().is_empty());
    assert!(v.session.status().wake_armed);
}

// The engine is sure: the exchange opens at once, and the recogniser hears what follows the
// phrase.

#[test]
fn a_sure_report_opens_at_once_and_all_that_follows_is_the_request() {
    for (heard, request) in [
        ("set a timer for ten minutes", "set a timer for ten minutes"),
        ("help", "help"),
        // Said twice.
        ("Hey Jarvis, open Mail", "open Mail"),
        // The name in the request is the request's.
        ("call Jarvis Cocker", "call Jarvis Cocker"),
    ] {
        let mut v = Voice::new(wake_on());
        assert_eq!(
            v.send(SURE),
            [
                VoiceEffect::DisarmWakeWord,
                VoiceEffect::StartRecognizer,
                VoiceEffect::PlayCue(CueKind::Listening)
            ]
        );
        v.partial(heard);
        v.wait(ENDPOINT_SILENCE_MS);
        assert_eq!(
            v.starts(),
            [(request.to_owned(), TaskOrigin::Voice)],
            "{heard}"
        );
    }
}

/// The recogniser confirmed the phrase, in whatever spelling.
#[test]
fn the_confirmed_phrase_alone_is_no_request() {
    for phrase in ["Hey Jarvis", "hay jervis", "a javis"] {
        // The recogniser goes on with its text, or starts it over after the pause.
        for (after, request) in [
            (format!("{phrase} open Mail"), "open Mail"),
            ("open Mail".to_owned(), "open Mail"),
            ("call Jarvis Cocker".to_owned(), "call Jarvis Cocker"),
        ] {
            let mut v = Voice::new(wake_on());
            v.send(UNSURE);
            v.partial(phrase);
            let before = v.log.len();
            v.wait(ENDPOINT_SILENCE_MS * 2);
            v.partial(phrase);
            v.wait(ENDPOINT_SILENCE_MS);
            assert_eq!(&v.log[before..], [], "{phrase}: goes on listening");
            v.partial(&after);
            v.wait(ENDPOINT_SILENCE_MS);
            assert_eq!(
                v.starts(),
                [(request.to_owned(), TaskOrigin::Voice)],
                "{phrase}, {after}"
            );
        }
    }
}

/// "Hey Jarvis" and a pause: the recogniser that was started goes on, and a second "Hey Jarvis"
/// changes nothing.
#[test]
fn after_a_sure_report_there_is_time_and_no_gap() {
    let mut v = Voice::new(wake_on());
    v.send(SURE);
    let before = v.log.len();
    v.wait(ENDPOINT_SILENCE_MS * 2);
    v.partial("Hey Jarvis");
    v.wait(ENDPOINT_SILENCE_MS);
    assert_eq!(&v.log[before..], [], "a new recognition would miss words");
    v.partial("Hey Jarvis open Mail");
    v.wait(ENDPOINT_SILENCE_MS);
    assert_eq!(v.starts(), [("open Mail".to_owned(), TaskOrigin::Voice)]);
}

#[test]
fn a_sure_report_follows_every_other_rule() {
    // Nothing while Jarvis is covered.
    let mut v = Voice::new(wake_on());
    scene(&mut v, AppScene::Inactive);
    assert!(v.send(SURE).is_empty());
    // Only the stop words while another task runs.
    let mut v = other_running(wake_on());
    assert_eq!(
        v.send(SURE),
        [VoiceEffect::DisarmWakeWord, VoiceEffect::StartRecognizer]
    );
    assert_eq!(said(&v.final_("Hey Jarvis, open Mail")), [BUSY]);
    assert!(v.starts().is_empty());
    // Nobody says anything: it ends with a line, and the engine listens again.
    let mut v = Voice::new(wake_on());
    v.send(SURE);
    let out = v.wait(LISTEN_NO_SPEECH_MS);
    assert_eq!(said(&out), [NOT_CAUGHT]);
    v.speech_done();
    assert!(v.session.status().wake_armed);
}
