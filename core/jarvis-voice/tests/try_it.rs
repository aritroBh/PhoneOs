#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! "Try it" (GAP-15): the owner sees whether "Hey Jarvis" is heard, and how clearly. Nothing that
//! is said meanwhile starts, stops or shows anything, then or later.

mod common;

use common::phone::{with_every_recognizer, Phone, Recognizer};
use common::wake_on;
use jarvis_proto::TaskOrigin;
use jarvis_voice::{
    AppScene, CueKind, SpeakAnswers, VoiceEffect, VoiceEvent, VoicePhase, VoiceSettings,
    MAX_FAILED_STARTS, TRIAL_MS, WAKE_RETRY_MS,
};

/// Something that happens to the phone, and its name.
type Case = (&'static str, fn(&mut Phone));

/// The engine that is not sure of the phrase says so; whatever writes text has the words.
fn clearly(p: &Phone) -> bool {
    p.kind != Recognizer::KeywordEngine { sure: false }
}

/// Nothing but the reports of the phrase came of what was said since `before`.
fn nothing_else(p: &Phone, before: usize) {
    for (_, effect) in &p.log[before..] {
        assert!(
            matches!(
                effect,
                VoiceEffect::WakeWordHeard { .. }
                    | VoiceEffect::ArmWakeWord
                    | VoiceEffect::DisarmWakeWord
            ),
            "{effect:?}"
        );
    }
}

/// "Hey Jarvis, …" starts its request after the trial, and no word of what was said before.
fn hey_jarvis_works(p: &mut Phone) {
    let before = p.started().len();
    p.pause(3_000);
    p.say("Hey Jarvis, open Mail");
    p.pause(3_000);
    let started = p.started();
    assert_eq!(started.len(), before + 1);
    assert_eq!(started[before].0.trim_end_matches('.'), "open Mail");
    assert_eq!(started[before].1, TaskOrigin::Voice);
}

#[test]
fn the_phrase_is_reported_and_how_clearly() {
    with_every_recognizer(wake_on(), |p| {
        assert!(p.session.status().can_try && !p.session.status().trying);
        p.tries(true);
        assert!(p.session.status().trying && p.session.status().wake_armed);
        let before = p.log.len();
        p.say("Hey Jarvis");
        p.pause(3_000);
        assert_eq!(p.heard_in_trials(), [clearly(p)]);
        p.say("Hey Jarvis");
        p.pause(3_000);
        assert_eq!(p.heard_in_trials(), [clearly(p); 2], "each time");
        nothing_else(p, before);
        assert_eq!(p.phase(), VoicePhase::Idle);
        p.tries(false);
        assert!(!p.session.status().trying && p.session.status().can_try);
        hey_jarvis_works(p);
    });
}

#[test]
fn a_request_in_a_trial_starts_nothing_then_or_later() {
    with_every_recognizer(wake_on(), |p| {
        p.tries(true);
        let before = p.log.len();
        p.say("Hey Jarvis, open Settings");
        p.pause(1_000);
        p.say("and turn on Dark Mode");
        p.pause(1_000);
        nothing_else(p, before);
        assert_eq!(p.heard_in_trials(), [clearly(p)], "once");
        p.tries(false);
        p.pause(12_000);
        assert!(p.started().is_empty() && p.said().is_empty());
        hey_jarvis_works(p);
    });
}

/// Done is touched before the engine has reported the phrase, or in the middle of a sentence.
#[test]
fn what_was_said_in_the_trial_opens_nothing_after_it() {
    for wait in [0, 50, 100, 200, 500] {
        with_every_recognizer(wake_on(), |p| {
            p.tries(true);
            p.say("Hey Jarvis");
            p.pause(wait);
            p.tries(false);
            p.pause(12_000);
            assert_eq!(p.count(&VoiceEffect::PlayCue(CueKind::Listening)), 0);
            assert!(p.started().is_empty() && p.said().is_empty() && p.row.is_none());
            hey_jarvis_works(p);
        });
    }
}

#[test]
fn it_ends_by_itself() {
    with_every_recognizer(wake_on(), |p| {
        p.tries(true);
        p.pause(TRIAL_MS - 5_000);
        p.say("Hey Jarvis");
        p.pause(TRIAL_MS - 5_000);
        assert!(p.session.status().trying, "it began anew with the phrase");
        p.pause(6_000);
        assert!(!p.session.status().trying);
        hey_jarvis_works(p);
    });
}

#[test]
fn other_words_are_not_the_phrase() {
    with_every_recognizer(wake_on(), |p| {
        p.tries(true);
        let before = p.log.len();
        p.say("What a day, I told him to stop");
        p.pause(2_000);
        nothing_else(p, before);
        assert!(p.heard_in_trials().is_empty());
    });
}

#[test]
fn whatever_else_happens_ends_it() {
    let ends: [Case; 7] = [
        ("the phone locks", |p| p.lock(true)),
        ("Jarvis is covered", |p| p.scene(AppScene::Inactive)),
        ("another app comes to the front", |p| {
            p.scene(AppScene::Background);
        }),
        ("the wake word is switched off", |p| {
            p.change_settings(VoiceSettings {
                wake_word: false,
                ..wake_on()
            });
        }),
        ("a task starts elsewhere", Phone::types_a_task),
        ("the microphone button", Phone::tap_microphone),
        ("a call", Phone::call_begins),
    ];
    for (what, end) in ends {
        with_every_recognizer(wake_on(), |p| {
            p.tries(true);
            p.say("Hey Jarvis");
            end(p);
            assert!(!p.session.status().trying, "{what}");
            let heard = p.heard_in_trials().len();
            p.pause(2_000);
            p.say("Hey Jarvis");
            p.pause(500);
            assert_eq!(p.heard_in_trials().len(), heard, "{what}");
        });
    }
}

#[test]
fn it_is_not_offered_where_nothing_could_be_heard() {
    let blocked: [Case; 6] = [
        ("off", |p| {
            p.change_settings(VoiceSettings {
                wake_word: false,
                ..wake_on()
            });
        }),
        ("locked", |p| p.lock(true)),
        ("covered", |p| p.scene(AppScene::Inactive)),
        ("behind", |p| p.scene(AppScene::Background)),
        ("a task", Phone::types_a_task),
        ("listening", Phone::tap_microphone),
    ];
    for (what, begin) in blocked {
        with_every_recognizer(wake_on(), |p| {
            begin(p);
            let before = p.log.len();
            p.tries(true);
            assert!(
                !p.session.status().can_try && !p.session.status().trying,
                "{what}"
            );
            assert_eq!(p.log[before..], [], "{what}");
        });
    }
}

/// The wake word was given up; the touch on "Try it" is the owner's, and it is tried anew.
#[test]
fn it_brings_the_wake_word_back() {
    with_every_recognizer(wake_on(), |p| {
        p.fails = Some((100, "Siri and Dictation are disabled"));
        p.listening_fails();
        p.pause(WAKE_RETRY_MS * u64::from(MAX_FAILED_STARTS) + 5_000);
        assert!(p.session.status().needs_owner && p.problem.is_some());
        p.fails = None;
        p.tries(true);
        p.pause(500);
        assert!(p.session.status().wake_armed && !p.session.status().needs_owner);
        p.say("Hey Jarvis");
        p.pause(500);
        assert_eq!(p.heard_in_trials(), [clearly(p)]);
        assert_eq!(p.problem, None);
    });
}

/// During a call iOS refuses the audio session: the trial is over at once, and is tried again
/// when it can be.
#[test]
fn a_call_keeps_it_from_beginning() {
    with_every_recognizer(wake_on(), |p| {
        p.call_begins();
        p.pause(1_000);
        p.tries(true);
        p.pause(200);
        assert!(!p.session.status().trying && !p.mic);
        p.call_ends(true);
        p.pause(25_000);
        p.tries(true);
        p.pause(500);
        assert!(p.session.status().trying);
        p.say("Hey Jarvis");
        p.pause(500);
        assert_eq!(p.heard_in_trials(), [clearly(p)]);
    });
}

/// A transcript waits for Start on Ask. It neither stands in the way nor goes away.
#[test]
fn a_row_that_waits_is_there_again_afterwards() {
    for behind in [false, true] {
        let settings = VoiceSettings {
            listen_in_background: behind,
            ..wake_on()
        };
        with_every_recognizer(settings, |p| {
            p.tap_microphone();
            p.pause(500);
            p.say("add milk to the list");
            p.pause(500);
            p.tap_microphone();
            p.pause(2_500);
            let row = p.row.clone().expect("the row waits");
            assert!(row.waits);
            p.tries(true);
            p.pause(500);
            p.say("Hey Jarvis, open Mail");
            p.pause(1_000);
            assert_eq!(p.heard_in_trials(), [clearly(p)]);
            p.tries(false);
            p.pause(1_000);
            assert_eq!(p.row, Some(row.clone()));
            assert!(matches!(p.phase(), VoicePhase::Confirming { .. }));
            p.tap_start();
            assert_eq!(p.started(), [(row.text, TaskOrigin::Phone)]);
        });
    }
}

/// An answer that is being read ends: it would drown the phrase.
#[test]
fn it_is_quiet_for_the_trial() {
    let settings = VoiceSettings {
        speak_answers: SpeakAnswers::WhenUnlocked,
        ..wake_on()
    };
    with_every_recognizer(settings, |p| {
        p.say("Hey Jarvis, how warm is it?");
        p.pause(3_000);
        p.task_answers("It is 21 degrees and it will stay like that all day long.");
        p.pause(600);
        assert!(p.reads_an_answer());
        p.tries(true);
        assert!(!p.speaks());
        p.pause(500);
        p.say("Hey Jarvis");
        p.pause(500);
        assert_eq!(p.heard_in_trials(), [clearly(p)]);
    });
}

/// The engine's report comes a moment after the phrase, and Done was touched in between.
#[test]
fn a_late_report_opens_nothing() {
    let mut s = common::Voice::new(wake_on());
    s.send(VoiceEvent::TryWakeWord { on: true });
    s.send(VoiceEvent::TryWakeWord { on: false });
    assert_eq!(s.send(VoiceEvent::WakeDetected { sure: true }), []);
    s.wait(1_000);
    assert_ne!(s.send(VoiceEvent::WakeDetected { sure: true }), []);
}

/// A recogniser that listens in place of the engine may write its text anew at any time, with
/// every word of the trial in it. So another one takes over, and the shell drops what the old one
/// still reports.
#[test]
fn a_recogniser_that_heard_the_trial_is_replaced() {
    let mut s = common::Voice::new(wake_on());
    s.send(VoiceEvent::TryWakeWord { on: true });
    s.partial("Hey Jarvis open the");
    assert_eq!(
        s.send(VoiceEvent::TryWakeWord { on: false }),
        [VoiceEffect::DisarmWakeWord, VoiceEffect::ArmWakeWord]
    );
    s.send(VoiceEvent::TryWakeWord { on: true });
    assert_eq!(
        s.send(VoiceEvent::TryWakeWord { on: false }),
        [],
        "it has heard nothing"
    );
}
