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

use common::phone::{with_every_recognizer, Phone, LATE_FINALS};
use common::*;
use jarvis_proto::TaskOrigin;
use jarvis_voice::phrases::{BUSY, COULD_NOT, NOT_CAUGHT, NOT_READY, TOO_LONG};
use jarvis_voice::{
    AppScene, CueKind, SpeakAnswers, TaskEvent, VoiceEffect, VoicePhase, VoiceSettings,
    ECHO_WINDOW_MS, MAX_PARSE_CHARS, MAX_REQUEST_CHARS,
};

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

/// Whatever is said right after "Jarvis, stop!", and however long the pause before it: the
/// task ends.
#[test]
fn what_follows_jarvis_stop_does_not_undo_it() {
    for pause in (0..=2_500).step_by(50) {
        with_every_recognizer(wake_on(), |p| {
            p.types_a_task();
            p.pause(500);
            p.say("Jarvis, stop!");
            p.pause(pause);
            p.say("Enough");
            p.pause(SILENCE);
            assert!(!p.task_runs(), "{pause}: the task goes on");
        });
    }
}

/// "Jarvis", a pause, "stop!"; and "Hey Jarvis", which gets no answer while a task runs, then
/// "Jarvis, stop!" at any moment after it (but the one, eight seconds later, at which the
/// keyword engine takes the microphone back).
#[test]
fn a_pause_in_jarvis_stop_does_not_matter() {
    for pause in (0..=6_000).step_by(100) {
        with_every_recognizer(wake_on(), |p| {
            p.types_a_task();
            p.pause(500);
            p.say("Jarvis");
            p.pause(pause);
            p.say("stop!");
            p.pause(SILENCE);
            assert!(!p.task_runs(), "{pause}: the task goes on");
        });
    }
    for pause in (0..=13_000).step_by(100) {
        if (7_000..11_000).contains(&pause) {
            continue;
        }
        with_every_recognizer(wake_on(), |p| {
            p.types_a_task();
            p.pause(500);
            p.say("Hey Jarvis");
            p.pause(pause);
            p.say("Jarvis, stop!");
            p.pause(SILENCE);
            assert!(!p.task_runs(), "{pause}: the task goes on");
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

/// "Listen while I use other apps" is switched off while Jarvis hears a request there: the
/// request is discarded. It does not start when Jarvis is opened again.
#[test]
fn a_request_in_the_background_ends_with_the_setting() {
    let everywhere = VoiceSettings {
        listen_in_background: true,
        ..wake_on()
    };
    with_every_recognizer(everywhere, |p| {
        p.scene(AppScene::Background);
        p.pause(500);
        p.say("Hey Jarvis, order a pizza");
        p.pause(300);
        p.change_settings(wake_on());
        assert!(!p.listens());
        p.pause(5_000);
        p.scene(AppScene::Active);
        p.pause(10_000);
        assert_eq!(p.started(), vec![]);
        hey_jarvis_works(p);
    });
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

// ---- a request is all that was said of it, whatever the pauses ----------------------------------------

/// What waits for Start on the row.
fn row(p: &Phone) -> &str {
    let row = p.row.as_ref().expect("a row");
    assert!(row.waits, "{row:?}");
    assert!(matches!(p.phase(), VoicePhase::Confirming { .. }));
    &row.text
}

/// Taps the microphone button, says the parts with a pause after each, and taps again.
fn dictates(p: &mut Phone, parts: &[&str], pauses: &[u64]) {
    p.tap_microphone();
    p.pause(500);
    for (part, pause) in parts.iter().zip(pauses) {
        p.say(part);
        p.pause(*pause);
    }
    p.tap_microphone();
    p.pause(SILENCE);
}

/// The owner dictates, thinks, and dictates on: the row holds everything said between the two
/// taps, however long each pause was and whatever the final result holds.
#[test]
fn the_row_holds_everything_said_between_the_two_taps() {
    for late_final in LATE_FINALS {
        for thinks in [500, 1_000, 1_500, 2_000, 3_000, 6_000] {
            for before_the_tap in [0, 500, 1_000, 2_000, 3_000] {
                with_every_recognizer(VoiceSettings::default(), |p| {
                    p.late_final = late_final;
                    let parts = ["Send a message to Bob Smith", "That I will be late"];
                    dictates(p, &parts, &[thinks, before_the_tap]);
                    assert_eq!(row(p), "Send a message to Bob Smith That I will be late");
                    assert_eq!(p.started(), vec![]);
                    p.tap_start();
                    assert_eq!(p.started()[0].1, TaskOrigin::Phone);
                });
            }
        }
    }
}

/// Parts that begin with the same words, with short and long pauses between them.
#[test]
fn no_part_of_a_dictated_list_is_lost() {
    with_every_recognizer(VoiceSettings::default(), |p| {
        let parts = [
            "Add milk to the shopping list",
            "Add eggs to the shopping list",
            "Add milk to the shopping list",
        ];
        dictates(p, &parts, &[2_500, 2_500, 1_000]);
        assert_eq!(row(p), parts.join(" "));
    });
    with_every_recognizer(VoiceSettings::default(), |p| {
        let parts = [
            "Eggs",
            "and milk for the pancakes on Sunday",
            "Eggs",
            "again for the cake",
        ];
        dictates(p, &parts, &[1_200, 2_500, 1_200, 1_000]);
        assert_eq!(row(p), parts.join(" "));
    });
}

/// A recogniser writes the same words differently in the end ("seven thirty", "7:30"): that is
/// the same request, not another part of it.
#[test]
fn a_request_written_out_in_the_end_stands_there_once() {
    for (said, written) in [
        ("Set an alarm for seven thirty", "Set an alarm for 7:30."),
        ("Timer five minutes", "Timer 5 minutes."),
        (
            "Set the brightness to fifty percent",
            "Set the brightness to 50%.",
        ),
    ] {
        for late_final in LATE_FINALS {
            for before_the_tap in [0, 700, 1_300, 2_500] {
                with_every_recognizer(VoiceSettings::default(), |p| {
                    p.writes_out = true;
                    p.late_final = late_final;
                    dictates(p, &[said], &[before_the_tap]);
                    let row = row(p);
                    assert!(row == said || row == written, "{row}");
                });
            }
        }
    }
}

/// The recogniser fails while the owner dictates (a headset is plugged in): what was heard
/// waits on the row. A failure starts nothing, also when push to talk needs no Start.
#[test]
fn a_failure_while_dictating_keeps_what_was_heard() {
    for confirm_push_to_talk in [true, false] {
        let settings = VoiceSettings {
            confirm_push_to_talk,
            ..VoiceSettings::default()
        };
        with_every_recognizer(settings, |p| {
            p.tap_microphone();
            p.pause(500);
            p.say("Send a message to Bob");
            p.pause(2_500);
            p.say("that I will be late");
            p.pause(500);
            p.listening_fails();
            p.pause(10_000);
            assert_eq!(row(p), "Send a message to Bob that I will be late");
            assert_eq!(p.started(), vec![]);
            assert_eq!(p.said(), Vec::<String>::new());
            p.tap_start();
            assert_eq!(p.started()[0].1, TaskOrigin::Phone);
        });
        // Nothing was heard yet: there is nothing to keep.
        with_every_recognizer(settings, |p| {
            p.tap_microphone();
            p.pause(500);
            p.listening_fails();
            p.pause(SILENCE);
            assert_eq!((p.row.clone(), p.phase()), (None, VoicePhase::Idle));
        });
    }
}

/// A short pause inside a hands-free request.
#[test]
fn a_pause_in_a_hands_free_request_loses_nothing() {
    for pause in [600, 800, 1_000, 1_100] {
        with_every_recognizer(wake_on(), |p| {
            p.say("Hey Jarvis, send a message to Bob");
            p.pause(pause);
            p.say("that I will be late");
            p.pause(SILENCE);
            assert_eq!(
                p.started_by_voice(),
                ["send a message to Bob that I will be late"]
            );
        });
    }
}

/// "Hey Jarvis", a pause of any length, then the request: its first word is not lost, also
/// when it is said just as Jarvis notices that nothing followed.
#[test]
fn a_pause_after_hey_jarvis_loses_nothing() {
    for pause in (0..=5_000).step_by(50) {
        with_every_recognizer(wake_on(), |p| {
            p.say("Hey Jarvis");
            p.pause(pause);
            p.say("open the second page");
            p.pause(SILENCE);
            assert_eq!(p.started_by_voice(), ["open the second page"], "{pause}");
        });
    }
}

/// "Hey Jarvis" alone is answered with one sound, and with "I did not catch that." once when
/// no request follows.
#[test]
fn hey_jarvis_alone_is_answered_once() {
    with_every_recognizer(wake_on(), |p| {
        p.say("Hey Jarvis");
        p.pause(6_000);
        assert_eq!(p.count(&VoiceEffect::PlayCue(CueKind::Listening)), 1);
        assert_eq!(p.phase(), VoicePhase::Listening);
        p.pause(10_000);
        assert_eq!(p.said(), [NOT_CAUGHT]);
        assert_eq!(p.count(&VoiceEffect::PlayCue(CueKind::Listening)), 1);
    });
}

/// "Never mind" after a short pause ends a hands-free request, and "Hey Jarvis" said again
/// begins it again.
#[test]
fn a_hands_free_request_can_be_taken_back_or_begun_again() {
    for pause in [800, 1_000, 1_100] {
        with_every_recognizer(wake_on(), |p| {
            p.say("Hey Jarvis, order a pizza");
            p.pause(pause);
            p.say("never mind");
            p.pause(10_000);
            assert_eq!(p.started(), vec![]);
            p.say("Hey Jarvis, open the");
            p.pause(pause);
            p.say("Hey Jarvis, open Settings");
            p.pause(SILENCE);
            assert_eq!(p.started_by_voice(), ["open Settings"]);
        });
    }
}

/// "Hey Jarvis, order a pizza. Jarvis, cancel!" in one breath takes it back, whatever is
/// said after it.
#[test]
fn a_request_taken_back_in_one_breath_starts_nothing() {
    for words in [
        "Hey Jarvis, order a pizza. Jarvis, cancel!",
        "Hey Jarvis, order a pizza. No, hey Jarvis, never mind.",
        "Hey Jarvis, order a pizza. Jarvis, stop! I will cook.",
    ] {
        with_every_recognizer(wake_on(), |p| {
            p.say(words);
            p.pause(SILENCE);
            assert_eq!(p.started(), vec![], "{words}");
            assert_eq!(p.said(), Vec::<&str>::new());
            hey_jarvis_works(p);
        });
    }
}

/// "Hey Jarvis" again, because the first one seemed to be lost: the request is what follows
/// the last one.
#[test]
fn what_follows_the_last_hey_jarvis_is_the_request() {
    for pause in [0, 100, 500, 1_000, 1_600, 2_500] {
        with_every_recognizer(wake_on(), |p| {
            p.say("Hey Jarvis,");
            p.pause(pause);
            p.say("Hey Jarvis,");
            p.pause(pause);
            p.say("open Mail");
            p.pause(SILENCE);
            assert_eq!(p.started_by_voice(), ["open Mail"], "{pause}");
            // The first one inside other speech. Without a pause after it a recogniser that is
            // the wake word itself reads none of it: a wake phrase counts at the start only.
            p.task_reports(TaskEvent::FinishedOk { answer: None });
            p.pause(SILENCE);
            p.say("Let's see. Hey Jarvis,");
            p.pause(pause);
            p.say("Hey Jarvis,");
            p.pause(pause);
            p.say("open Settings");
            p.pause(SILENCE);
            let started = p.started_by_voice();
            if p.has_engine() || pause >= 1_500 {
                assert_eq!(started, ["open Mail", "open Settings"], "{pause}");
            }
        });
    }
}

// ---- what the owner dictated is never lost ----------------------------------------------------------------

/// Start is refused (a task runs, the rules file is damaged, the runner is missing): the row
/// is back with its text.
#[test]
fn a_refused_start_keeps_the_row() {
    for (refusal, line) in [
        (TaskEvent::StartRefused { busy: true }, BUSY),
        (TaskEvent::StartRefused { busy: false }, COULD_NOT),
        (TaskEvent::NotReady, NOT_READY),
    ] {
        with_every_recognizer(VoiceSettings::default(), |p| {
            p.refuses = Some(refusal.clone());
            dictates(p, &["Send a message to Bob"], &[500]);
            p.row.as_mut().unwrap().text = "Send a message to Rob".into();
            p.tap_start();
            p.pause(SILENCE);
            assert_eq!(row(p), "Send a message to Rob");
            assert_eq!(p.said(), [line]);
            // Once more, and it starts.
            p.refuses = None;
            p.tap_start();
            p.pause(SILENCE);
            assert!(p.task_runs());
            assert!(!p.row.as_ref().unwrap().waits);
        });
    }
}

/// The start never answers: "I could not do that.", and the row is back.
#[test]
fn a_start_that_never_answers_keeps_the_row() {
    with_every_recognizer(VoiceSettings::default(), |p| {
        p.start_hangs = true;
        dictates(p, &["Send a message to Bob"], &[500]);
        p.tap_start();
        p.pause(12_000);
        assert_eq!(row(p), "Send a message to Bob");
        assert_eq!(p.said(), [COULD_NOT]);
    });
}

/// A workflow starts while the owner dictates, or while the row waits: "I am busy.", and the
/// row waits on. "Jarvis, stop!" stops that task and leaves the row.
#[test]
fn another_task_does_not_take_the_row_away() {
    for while_the_row_waits in [true, false] {
        with_every_recognizer(wake_on(), |p| {
            p.tap_microphone();
            p.pause(500);
            p.say("Send a message to Bob");
            if !while_the_row_waits {
                p.types_a_task();
            }
            p.pause(500);
            p.tap_microphone();
            p.pause(1_000);
            if while_the_row_waits {
                p.types_a_task();
                p.tap_start();
            }
            p.pause(SILENCE);
            assert_eq!(row(p), "Send a message to Bob");
            assert_eq!(p.said(), [BUSY]);
            jarvis_stop_works(p);
            assert_eq!(row(p), "Send a message to Bob");
            p.tap_start();
            p.pause(SILENCE);
            assert_eq!(
                p.started(),
                [("Send a message to Bob".to_owned(), TaskOrigin::Phone)]
            );
        });
    }
}

/// The row was edited to more characters than a request may have: Start says so and keeps it.
#[test]
fn a_row_that_is_too_long_stays() {
    for characters in [MAX_REQUEST_CHARS + 1, 25_000] {
        with_every_recognizer(VoiceSettings::default(), |p| {
            dictates(p, &["Send a message to Bob"], &[500]);
            p.row.as_mut().unwrap().text = "a".repeat(characters);
            p.tap_start();
            p.pause(SILENCE);
            assert_eq!(row(p).len(), characters);
            assert_eq!(p.said(), [TOO_LONG]);
            assert_eq!(p.started(), vec![]);
            p.row.as_mut().unwrap().text = "Send a message to Bob".into();
            p.tap_start();
            assert_eq!(p.started().len(), 1);
        });
    }
}

// ---- while another task runs ----------------------------------------------------------------------------

/// "Hey Jarvis, order a pizza" while a task runs that voice did not start: "I am busy.", once.
/// Talk in the room gets no answer.
#[test]
fn a_request_during_another_task_is_answered_once() {
    with_every_recognizer(wake_on(), |p| {
        p.types_a_task();
        p.say("What shall we eat tonight");
        p.pause(SILENCE);
        assert_eq!(p.said(), Vec::<String>::new());
        p.say("Hey Jarvis, order a pizza");
        p.pause(10_000);
        assert_eq!(p.said(), [BUSY]);
        p.say("Then I do it myself");
        p.pause(SILENCE);
        assert_eq!(p.said(), [BUSY]);
        jarvis_stop_works(p);
    });
}

/// A task starts elsewhere while the owner dictates: "Jarvis, stop!" ends it before the
/// button is tapped again. What was dictated before it began is not meant for it.
#[test]
fn jarvis_stop_is_heard_while_the_owner_dictates() {
    for words in [
        "Jarvis, stop!",
        "Jarvis, stop! That is wrong",
        "Send a message Jarvis, stop!",
    ] {
        with_every_recognizer(VoiceSettings::default(), |p| {
            p.tap_microphone();
            p.pause(500);
            p.types_a_task();
            p.say(words);
            p.pause(SILENCE);
            assert!(!p.task_runs(), "{words}: the task goes on");
            assert_eq!(p.row, None);
        });
    }
    with_every_recognizer(VoiceSettings::default(), |p| {
        p.tap_microphone();
        p.pause(500);
        p.say("Write that Jarvis stop is a strange name");
        p.pause(300);
        p.types_a_task();
        p.say("for a band");
        p.pause(500);
        p.tap_microphone();
        p.pause(SILENCE);
        assert!(p.task_runs());
        assert_eq!(
            row(p),
            "Write that Jarvis stop is a strange name for a band"
        );
    });
}

/// "Hey Jarvis" is switched off while Jarvis listens for the stop words: the microphone is
/// off at once.
#[test]
fn hey_jarvis_switched_off_turns_the_microphone_off() {
    for says in ["", "Hey Jarvis", "Hey Jarvis, open"] {
        for task in [false, true] {
            with_every_recognizer(wake_on(), |p| {
                if task {
                    p.types_a_task();
                }
                p.say(says);
                p.pause(500);
                p.change_settings(VoiceSettings::default());
                assert!(!p.listens());
                p.pause(10_000);
                assert!(!p.listens());
                assert_eq!(p.started(), vec![]);
            });
        }
    }
}

/// The microphone button while another task runs, then "Stop": the owner means that task.
#[test]
fn stop_after_the_microphone_button_stops_another_task() {
    for words in ["Stop", "Jarvis, stop!"] {
        with_every_recognizer(VoiceSettings::default(), |p| {
            p.types_a_task();
            dictates(p, &[words], &[500]);
            assert!(!p.task_runs(), "the task goes on");
            assert_eq!(p.row, None);
        });
    }
}

// ---- Jarvis's own voice ------------------------------------------------------------------------------------

/// Fifteen seconds of it.
const ANSWER: &str = "You have an appointment with Doctor Meyer at 3 pm about your test \
                      results, then you meet Tom at the station, and in the evening the \
                      heating at home will be checked by two people from the company who \
                      ring before they come.";

/// Jarvis reads `answer` aloud and has said the first words of it.
fn reads(p: &mut Phone, answer: &str) {
    p.say("Hey Jarvis, what comes next");
    p.pause(SILENCE);
    assert!(p.task_runs());
    p.task_answers(answer);
    p.pause(2_000);
    assert!(p.reads_an_answer());
}

fn answers_aloud() -> VoiceSettings {
    VoiceSettings {
        speak_answers: SpeakAnswers::WhenUnlocked,
        ..wake_on()
    }
}

/// "Stop!" ends an answer that Jarvis reads aloud, with headphones and over the loudspeaker,
/// where Jarvis's own words are heard around it. After the answer's echo "Hey Jarvis" works.
#[test]
fn stop_ends_an_answer_that_is_read_aloud() {
    for loudspeaker in [false, true] {
        for words in ["Stop.", "Stop, stop!", "Jarvis, stop!", "Hey Jarvis, stop!"] {
            with_every_recognizer(answers_aloud(), |p| {
                // The keyword engine hears its phrase only.
                if p.has_engine() && !words.contains("Jarvis") {
                    return;
                }
                p.loudspeaker = loudspeaker;
                reads(p, ANSWER);
                p.say(words);
                p.pause(1_000);
                assert!(!p.speaks(), "{words} {loudspeaker}: Jarvis reads on");
                p.pause(ECHO_WINDOW_MS);
                hey_jarvis_works(p);
            });
        }
    }
}

/// The recogniser makes other words of a name and a number that Jarvis reads: "Stop!" ends
/// the reading all the same.
#[test]
fn stop_ends_an_answer_that_is_heard_wrongly() {
    for words in ["Stop.", "Jarvis, stop!"] {
        with_every_recognizer(answers_aloud(), |p| {
            if p.has_engine() && !words.contains("Jarvis") {
                return;
            }
            p.loudspeaker = true;
            p.mishears = &[
                ("Doctor", "daughter"),
                ("Meyer", "Maya"),
                ("3", "free"),
                ("results", ""),
                ("station", "nation"),
            ];
            reads(p, ANSWER);
            p.pause(1_500);
            p.say(words);
            p.pause(1_000);
            assert!(!p.speaks(), "{words}: Jarvis reads on");
        });
    }
}

/// The answer itself holds a stop word: that is no stop, also when the recogniser makes one
/// of a word like it. The owner's own is.
#[test]
fn a_stop_word_in_the_answer_does_not_end_it() {
    let answer = "The next bus stop is at the shop on Main Street, and tickets that you \
                  cancel before Friday cost nothing.";
    for says_stop in [false, true] {
        with_every_recognizer(answers_aloud(), |p| {
            p.loudspeaker = true;
            p.mishears = &[("shop", "stop")];
            reads(p, answer);
            if says_stop {
                p.pause(1_500);
                p.say("Jarvis, stop!");
                p.pause(1_000);
                assert!(!p.speaks());
            } else {
                p.pause(8_000);
                assert!(!p.speaks());
                assert_eq!(p.count(&VoiceEffect::StopSpeaking), 0);
            }
        });
    }
}

/// "Hey Jarvis, open Settings" starts, Jarvis says "On it." over the loudspeaker, and the
/// owner says "Stop." right after it, also after a second line.
#[test]
fn a_bare_stop_right_after_a_line_stops_the_voice_task() {
    for asks_too in [false, true] {
        for pause in [100, 600, 1_000, 1_500, 3_000] {
            for words in ["Stop.", "Stop, stop!", "Never mind."] {
                with_every_recognizer(wake_on(), |p| {
                    p.loudspeaker = true;
                    p.say("Hey Jarvis, open Settings");
                    p.pause(1_800);
                    assert!(p.task_runs() && p.speaks());
                    if asks_too {
                        p.task_reports(TaskEvent::WaitingForApproval);
                    }
                    while p.speaks() {
                        p.pause(50);
                    }
                    p.pause(pause);
                    p.say(words);
                    p.pause(SILENCE);
                    assert!(!p.task_runs(), "{words} {pause}: the task goes on");
                });
            }
        }
    }
}

/// The owner says "Hey Jarvis, …" right after one of Jarvis's lines, which the microphone has
/// heard too.
#[test]
fn hey_jarvis_right_after_a_line() {
    for pause in [100, 500, 1_000, 1_500, 3_000] {
        with_every_recognizer(wake_on(), |p| {
            p.loudspeaker = true;
            p.say("Hey Jarvis");
            while p.said().is_empty() {
                p.pause(50);
            }
            assert_eq!(p.said(), [NOT_CAUGHT]);
            while p.speaks() {
                p.pause(50);
            }
            p.pause(pause);
            hey_jarvis_works(p);
        });
    }
}

/// The owner speaks over the end of a line of Jarvis's, then says "Hey Jarvis, …": nothing of
/// what was said before it is part of the request.
#[test]
fn hey_jarvis_after_words_said_over_a_line() {
    for after in [0, 150, 300, 450, 600, 900] {
        with_every_recognizer(wake_on(), |p| {
            p.loudspeaker = true;
            p.say("Hey Jarvis");
            while p.said().is_empty() {
                p.pause(50);
            }
            p.pause(after);
            p.say("Never mind.");
            while p.speaks() {
                p.pause(50);
            }
            p.pause(100);
            hey_jarvis_works(p);
        });
    }
}

/// "Hey Jarvis, …" at any moment while Jarvis says a line and after it, with words before it
/// or without: it is lost, or it starts, and then the request is what was said after it and
/// holds none of Jarvis's words.
#[test]
fn hey_jarvis_over_the_end_of_a_line() {
    for before in ["", "Well"] {
        for after in (0..2_600).step_by(50) {
            with_every_recognizer(wake_on(), |p| {
                p.loudspeaker = true;
                p.say("Hey Jarvis");
                while p.said().is_empty() {
                    p.pause(50);
                }
                p.pause(after);
                if !before.is_empty() {
                    p.say(before);
                }
                p.say("Hey Jarvis, open Settings");
                p.pause(SILENCE);
                let started = p.started_by_voice().join("; ");
                assert!(
                    started.is_empty() || started == "open Settings",
                    "{before} {after}: {started}"
                );
                if p.task_runs() {
                    p.task_reports(TaskEvent::FinishedOk { answer: None });
                }
                p.pause(SILENCE);
                hey_jarvis_works(p);
            });
        }
    }
}

/// "Jarvis, stop!" said over a line of Jarvis's: "I am busy.".
#[test]
fn jarvis_stop_is_heard_over_a_line() {
    for loudspeaker in [false, true] {
        for pause in [100, 300, 500] {
            with_every_recognizer(wake_on(), |p| {
                p.loudspeaker = loudspeaker;
                p.types_a_task();
                p.say("Hey Jarvis, order a pizza");
                while !p.speaks() {
                    p.pause(50);
                }
                assert_eq!(p.said(), [BUSY]);
                p.pause(pause);
                jarvis_stop_works(p);
            });
        }
    }
}
