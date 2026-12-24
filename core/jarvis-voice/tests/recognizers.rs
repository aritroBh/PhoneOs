//! What people say and do around the phone, each scene played with every kind of recogniser
//! (`common::phone`): one that starts its text over after a pause, one that keeps everything,
//! one that sends a closing repeat first, and a keyword engine that gives no text at all.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::phone::{with_every_recognizer, Phone};
use common::*;
use jarvis_voice::phrases::TOO_LONG;
use jarvis_voice::{AppScene, CueKind, TaskEvent, VoiceEffect, MAX_PARSE_CHARS};

/// Long enough for every recogniser to close an utterance, and for the session to act on it.
const SILENCE: u64 = 3_000;

/// "Hey Jarvis" is heard now: the request starts.
fn hey_jarvis_works(p: &mut Phone) {
    let before = p.started_by_voice().len();
    p.say("Hey Jarvis, open Settings");
    p.pause(SILENCE);
    let started = p.started_by_voice();
    assert_eq!(started.len(), before + 1, "{started:?}");
    assert_eq!(started.last().unwrap(), "open Settings");
}

/// "Jarvis, stop!" stops the task that runs now.
fn jarvis_stop_works(p: &mut Phone) {
    assert!(p.task_runs());
    p.say("Jarvis, stop!");
    p.pause(SILENCE);
    assert!(!p.task_runs(), "the task goes on");
}

// ---- "Jarvis, stop" and "Hey Jarvis" are heard every time ------------------------------------------

/// Three typed tasks, one after the other: each is stopped by the same words. Then "Hey
/// Jarvis" works.
#[test]
fn jarvis_stop_stops_every_typed_task() {
    with_every_recognizer(wake_on(), |p| {
        for _ in 0..3 {
            p.types_a_task();
            p.pause(2_000);
            jarvis_stop_works(p);
        }
        hey_jarvis_works(p);
    });
}

/// Somebody speaks, then a task is typed: what was said before it does not keep Jarvis from
/// hearing "Jarvis, stop!", nor "Hey Jarvis" once the task is over.
#[test]
fn talk_before_a_task_does_not_make_jarvis_deaf() {
    for before in [200, 500, 2_500, 10_000] {
        with_every_recognizer(wake_on(), |p| {
            p.say("What time does the match start tonight");
            p.pause(before);
            p.types_a_task();
            p.pause(1_000);
            jarvis_stop_works(p);
            hey_jarvis_works(p);
        });
    }
}

/// The same with a task that ends by itself.
#[test]
fn hey_jarvis_works_after_a_task_that_ran_while_somebody_spoke() {
    with_every_recognizer(wake_on(), |p| {
        p.say("What time does the match start tonight");
        p.types_a_task();
        p.say("I think it starts at eight");
        p.pause(500);
        p.task_reports(TaskEvent::FinishedOk { answer: None });
        p.pause(SILENCE);
        hey_jarvis_works(p);
    });
}

/// People talk in the room, with pauses. After any of them "Hey Jarvis" works.
#[test]
fn hey_jarvis_is_heard_after_talk_in_the_room() {
    with_every_recognizer(wake_on(), |p| {
        for talk in ["What shall we eat tonight", "Soup", "Or we order something"] {
            p.say(talk);
            p.pause(SILENCE);
        }
        assert_eq!(p.started(), vec![]);
        hey_jarvis_works(p);
    });
}

/// "Jarvis, stop!" at any moment after a typed task has started, with talk just before it:
/// there is no pause and no length of a pause at which it is lost.
#[test]
fn jarvis_stop_is_heard_at_every_moment_of_a_task() {
    for wait in (0..=4_000).step_by(100) {
        with_every_recognizer(wake_on(), |p| {
            p.say("I will be there at eight");
            p.types_a_task();
            p.pause(wait);
            jarvis_stop_works(p);
        });
        with_every_recognizer(wake_on(), |p| {
            p.types_a_task();
            p.say("I will be there at eight");
            p.pause(wait);
            jarvis_stop_works(p);
        });
    }
}

/// The voice task needs no wake phrase: "Stop!" said alone, after talk in the room.
#[test]
fn stop_alone_after_talk_in_the_room_stops_the_voice_task() {
    for wait in [2_100, 3_000, 10_000] {
        with_every_recognizer(wake_on(), |p| {
            hey_jarvis_works(p);
            p.say("What shall we eat tonight");
            p.pause(wait);
            p.say("Stop!");
            p.pause(SILENCE);
            assert!(!p.task_runs(), "the task goes on");
            // Inside other speech it is no stop.
            hey_jarvis_works(p);
            p.say("And then I told him to stop");
            p.pause(SILENCE);
            assert!(p.task_runs(), "other speech stopped the task");
        });
    }
}

/// The first talk of the day is followed by "Hey Jarvis" after a pause of any length that
/// every recogniser takes for the end of an utterance.
#[test]
fn hey_jarvis_is_heard_after_every_length_of_a_pause() {
    for wait in (2_100..=5_000).step_by(100) {
        with_every_recognizer(wake_on(), |p| {
            p.say("I will be there at eight");
            p.pause(wait);
            hey_jarvis_works(p);
        });
    }
}

/// A radio talks without a pause until the text is longer than what is read of it. "Jarvis,
/// stop!" in the middle of it stops the task: the typed one, and the one voice started.
#[test]
fn jarvis_stop_is_heard_however_long_somebody_talks_without_a_pause() {
    let radio = "somebody talks about everything ".repeat(MAX_PARSE_CHARS / 32 + 2);
    for voice_task in [false, true] {
        with_every_recognizer(wake_on(), |p| {
            if voice_task {
                hey_jarvis_works(p);
            } else {
                p.types_a_task();
            }
            p.say(&radio);
            p.say("Jarvis, stop!");
            p.say("and now the weather for tomorrow");
            assert!(!p.task_runs(), "the task goes on");
        });
    }
}

// ---- nothing that was cancelled, refused or discarded starts later ------------------------------------

/// "Hey Jarvis, order a pizza", and Control Centre comes down before Jarvis has started it:
/// the request is discarded. When Control Centre has gone nothing of it comes back.
#[test]
fn a_request_cut_by_control_centre_never_starts() {
    with_every_recognizer(wake_on(), |p| {
        p.say("Hey Jarvis, order a pizza");
        p.pause(800);
        p.scene(AppScene::Inactive);
        assert_eq!(p.row, None);
        p.pause(600);
        p.scene(AppScene::Active);
        p.pause(500);
        p.say("Right, where were we");
        p.pause(10_000);
        assert_eq!(p.started(), vec![]);
        hey_jarvis_works(p);
    });
}

/// "Hey Jarvis, never mind." ends the exchange, with one end sound. What is said to somebody
/// else right after it starts nothing.
#[test]
fn never_mind_is_the_end_of_it() {
    for pause in [1_900, 2_100, 2_500, 4_000] {
        with_every_recognizer(wake_on(), |p| {
            p.say("Hey Jarvis, never mind.");
            p.pause(pause);
            p.say("What shall we eat tonight");
            p.pause(10_000);
            assert_eq!(p.started(), vec![]);
            assert_eq!(p.count(&VoiceEffect::PlayCue(CueKind::Ended)), 1);
            hey_jarvis_works(p);
        });
    }
}

/// Stop words said twice, with nothing to stop: they are no request.
#[test]
fn stop_words_said_twice_start_nothing() {
    for words in [
        "Jarvis, stop! Stop!",
        "Hey Jarvis, stop. Jarvis, stop.",
        "Jarvis, never mind, never mind.",
        "Hey Jarvis, cancel, cancel!",
    ] {
        with_every_recognizer(wake_on(), |p| {
            p.say(words);
            p.pause(10_000);
            assert_eq!(p.started(), vec![]);
            hey_jarvis_works(p);
        });
    }
}

/// "Jarvis, stop the music and order a pizza for me" stops the task that runs. The rest of
/// the breath starts nothing, however soon the task has ended.
#[test]
fn what_is_said_in_one_breath_with_a_stop_starts_nothing() {
    with_every_recognizer(wake_on(), |p| {
        p.types_a_task();
        p.say("Jarvis, stop the music and order a pizza for me");
        assert!(!p.task_runs());
        p.pause(10_000);
        assert_eq!(p.started(), vec![]);
        hey_jarvis_works(p);
    });
}

/// Somebody dictates for more than 20 seconds: refused, said once, and what is said after it
/// is no request either.
#[test]
fn a_request_that_took_too_long_never_starts() {
    with_every_recognizer(wake_on(), |p| {
        p.say("Hey Jarvis,");
        p.say(&"so I go on ".repeat(18));
        assert_eq!(p.said(), vec![TOO_LONG]);
        p.say("and on and on and on");
        p.pause(2_100);
        p.say("and that was it");
        p.pause(10_000);
        assert_eq!(p.said(), vec![TOO_LONG]);
        assert_eq!(p.started(), vec![]);
        hey_jarvis_works(p);
    });
}

/// The same for a request with too many characters.
#[test]
fn a_request_with_too_many_characters_never_starts() {
    with_every_recognizer(wake_on(), |p| {
        p.say("Hey Jarvis,");
        p.say(&"internationalisation ".repeat(17));
        p.pause(10_000);
        assert_eq!(p.said(), vec![TOO_LONG]);
        assert_eq!(p.started(), vec![]);
        hey_jarvis_works(p);
    });
}

/// "Stop listening" (the microphone button) after "Hey Jarvis, …": the exchange ends with the
/// end sound and nothing starts.
#[test]
fn stop_listening_ends_what_hey_jarvis_opened() {
    for regret in [200, 700, 1_300] {
        with_every_recognizer(wake_on(), |p| {
            p.say("Hey Jarvis, delete the photos of Anna");
            p.pause(regret);
            p.tap_microphone();
            assert_eq!(p.row, None);
            assert_eq!(p.count(&VoiceEffect::PlayCue(CueKind::Ended)), 1);
            p.pause(10_000);
            assert_eq!(p.started(), vec![]);
            assert_eq!(p.count(&VoiceEffect::PlayCue(CueKind::Ended)), 1);
            hey_jarvis_works(p);
        });
    }
}

/// A request while another task runs is not taken. It does not start when that task has ended
/// either, whenever that is.
#[test]
fn a_request_during_another_task_does_not_start_after_it() {
    for ends_after in [1_800, 2_000, 5_000] {
        with_every_recognizer(wake_on(), |p| {
            p.types_a_task();
            p.say("Hey Jarvis, order a pizza");
            p.pause(ends_after);
            p.task_reports(TaskEvent::FinishedOk { answer: None });
            p.pause(500);
            p.say("Now it is done");
            p.pause(10_000);
            assert_eq!(p.started(), vec![]);
            hey_jarvis_works(p);
        });
    }
}

/// While Jarvis is covered the wake phrase gets no exchange. The words do not start when it is
/// in front again.
#[test]
fn a_request_said_while_jarvis_is_covered_does_not_start_after_it() {
    for covered_for in [200, 1_000, 1_800, 4_000] {
        with_every_recognizer(wake_on(), |p| {
            p.scene(AppScene::Inactive);
            p.pause(1_000);
            p.say("Hey Jarvis, order a pizza");
            p.pause(covered_for);
            p.scene(AppScene::Active);
            p.pause(500);
            p.say("There we are");
            p.pause(10_000);
            assert_eq!(p.started(), vec![]);
            hey_jarvis_works(p);
        });
    }
}

/// While an answer echoes, heard text only stops. What was said then does not start when the
/// echo window is over.
#[test]
fn a_request_said_while_an_answer_echoes_does_not_start_after_it() {
    for after_the_answer in [500, 2_000, 3_000] {
        with_every_recognizer(speak_answers(), |p| {
            hey_jarvis_works(p);
            p.task_answers("It is 21 degrees.");
            while p.speaks() {
                p.pause(100);
            }
            p.pause(after_the_answer);
            p.say("Hey Jarvis, order a pizza");
            p.pause(500);
            p.say("with cheese");
            p.pause(10_000);
            assert_eq!(p.started_by_voice(), ["open Settings"]);
            hey_jarvis_works(p);
        });
    }
}
