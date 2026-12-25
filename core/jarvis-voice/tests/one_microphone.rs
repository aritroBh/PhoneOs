#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! One microphone for every listen (IPH-14). iOS lets an app that is behind another app go on
//! listening, and refuses to open the microphone there. So with the owner's setting for other
//! apps ([`VoiceSettings::listen_in_background`]) the audio session, and with it the microphone,
//! is kept from one listen to the next, in front already. Once it is gone behind another app
//! nothing listens until Jarvis is in front again, and the status says so
//! ([`jarvis_voice::VoiceStatus::needs_owner`]).
//!
//! (`common/phone.rs` fails a test that opens the microphone where iOS refuses it.)

mod common;

use common::phone::{with_every_recognizer, Phone};
use common::{has, wake_on, Voice};
use jarvis_proto::TaskOrigin;
use jarvis_voice::{
    AppScene, TaskEvent, VoiceEffect, VoiceEvent, VoicePhase, VoiceSettings, MAX_FAILED_STARTS,
    SESSION_RETRY_MS, WAKE_RETRY_MS,
};

/// "Listen while I use other apps".
fn everywhere() -> VoiceSettings {
    VoiceSettings {
        listen_in_background: true,
        ..wake_on()
    }
}

fn leaves(p: &mut Phone) {
    p.scene(AppScene::Inactive);
    p.scene(AppScene::Background);
}

fn comes_back(p: &mut Phone) {
    p.scene(AppScene::Inactive);
    p.scene(AppScene::Active);
}

/// "Hey Jarvis, …" starts its request, and the task ends.
fn hey_jarvis_works(p: &mut Phone, request: &str) {
    let before = p.started().len();
    p.pause(6_000);
    p.say(&format!("Hey Jarvis, {request}"));
    p.pause(3_000);
    let started = p.started();
    assert_eq!(started.len(), before + 1, "{request:?} was not heard");
    assert_eq!(started[before].0.trim_end_matches('.'), request);
    assert_eq!(started[before].1, TaskOrigin::Voice);
    p.task_reports(TaskEvent::FinishedOk { answer: None });
    p.pause(2_000);
}

/// The status says when a try is due, and not that one is when none will come.
#[test]
fn the_status_says_whether_it_is_tried_again() {
    with_every_recognizer(wake_on(), |p| {
        let tries = |p: &Phone| p.session.status().tries_again;
        assert!(!tries(p), "it listens");
        p.refused_until = p.now + 60_000;
        p.call_begins();
        p.call_ends(true);
        for after in SESSION_RETRY_MS {
            assert!(tries(p) && !p.listens());
            p.pause(after + 200);
        }
        assert!(!tries(p), "the last one was made");
        p.lock(true);
        p.lock(false);
        assert!(!tries(p));
        // What cannot start is tried after a pause, and then given up.
        p.refused_until = 0;
        p.fails = Some((100, "The recogniser is not available."));
        p.scene(AppScene::Active);
        for _ in 1..MAX_FAILED_STARTS {
            p.pause(200);
            assert!(tries(p) && !p.listens());
            p.pause(WAKE_RETRY_MS);
        }
        p.pause(200);
        assert!(!tries(p) && p.session.status().needs_owner);
    });
}

/// Nothing listens, and nothing will before the owner is back.
fn waits_for_the_owner(p: &mut Phone) {
    let before = p.log.len();
    p.pause(600_000);
    p.say("Hey Jarvis, open Mail");
    p.pause(3_000);
    assert_eq!(p.log[before..], [], "asks for the microphone again");
    assert!(!p.listens() && !p.mic && !p.audio_active);
    assert!(p.session.status().needs_owner);
}

// ---- between two listens -------------------------------------------------------------------------

#[test]
fn one_microphone_for_every_listen_in_front_and_behind() {
    with_every_recognizer(everywhere(), |p| {
        hey_jarvis_works(p, "open Settings");
        leaves(p);
        hey_jarvis_works(p, "turn off Wi-Fi");
        // A stop, a task from elsewhere, a phrase with nothing after it.
        p.types_a_task();
        p.pause(1_000);
        p.say("Hey Jarvis, stop!");
        p.pause(3_000);
        assert!(!p.task_runs());
        p.say("Hey Jarvis");
        p.pause(12_000);
        // A request, and Jarvis comes to the front and goes again while its task runs.
        p.say("Hey Jarvis, open Mail");
        p.pause(3_000);
        comes_back(p);
        p.pause(1_000);
        leaves(p);
        p.pause(1_000);
        p.say("Stop!");
        p.pause(3_000);
        assert!(!p.task_runs());
        hey_jarvis_works(p, "open Maps");
        assert_eq!(p.mic_opens, 1);
        assert!(p.mic && !p.session.status().needs_owner);
    });
}

#[test]
fn without_the_setting_it_goes_off_between_two_listens() {
    with_every_recognizer(wake_on(), |p| {
        p.listening_fails();
        assert!(!p.mic && !p.audio_active);
        hey_jarvis_works(p, "open Settings");
        assert_eq!(p.mic_opens, 2);
        leaves(p);
        p.pause(1_000);
        assert!(!p.mic && !p.audio_active);
        // Nothing is wrong there: it listens in front only.
        assert!(!p.session.status().needs_owner);
    });
}

/// What failed is started again after a pause. The microphone runs through it, in front too: the
/// owner may leave Jarvis in the middle of the pause.
#[test]
fn it_runs_through_the_pause_before_the_next_try() {
    let failed = || VoiceEvent::RecognizerFailed {
        reason: "The recogniser is not available.".into(),
    };
    for behind in [false, true] {
        let mut v = Voice::new(everywhere());
        if behind {
            v.send(VoiceEvent::SceneChanged {
                scene: AppScene::Background,
            });
        }
        assert_eq!(v.send(failed()), []);
        v.send(VoiceEvent::SceneChanged {
            scene: AppScene::Background,
        });
        assert_eq!(v.wait(WAKE_RETRY_MS), [VoiceEffect::ArmWakeWord]);
    }
    // Without the setting other apps get their sound back meanwhile.
    let mut v = Voice::new(wake_on());
    assert_eq!(v.send(failed()), [VoiceEffect::DeactivateAudioSession]);
}

// ---- behind another app nothing begins --------------------------------------------------------------

#[test]
fn a_lock_behind_another_app_closes_it_until_jarvis_is_in_front() {
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.lock(true);
        assert!(!p.listens() && !p.mic && !p.audio_active);
        p.pause(60_000);
        p.lock(false);
        waits_for_the_owner(p);
        comes_back(p);
        p.pause(500);
        hey_jarvis_works(p, "open Settings");
        assert_eq!(p.mic_opens, 2);
    });
}

/// Locked with Jarvis in front: iOS puts it behind the lock screen, and another app may be
/// opened after it.
#[test]
fn a_lock_in_front_closes_it_too() {
    with_every_recognizer(everywhere(), |p| {
        p.lock(true);
        leaves(p);
        p.pause(1_000);
        p.lock(false);
        waits_for_the_owner(p);
        comes_back(p);
        p.pause(500);
        hey_jarvis_works(p, "open Settings");
    });
}

/// The same while Jarvis says something: its line may go on, the microphone may not.
#[test]
fn a_line_that_goes_on_does_not_keep_it_open() {
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.say("Hey Jarvis, open Settings");
        p.pause(1_700);
        assert!(p.speaks(), "\"On it.\"");
        p.lock(true);
        assert!(!p.listens());
        p.lock(false);
        p.pause(500);
        assert!(!p.listens());
        p.task_reports(TaskEvent::Failed);
        p.pause(5_000);
        waits_for_the_owner(p);
    });
}

/// Started by a shortcut, or switched on by a backup that was restored: there was no listening
/// in front that could go on.
#[test]
fn started_or_switched_on_there_it_does_not_begin() {
    let behind = VoiceEvent::SceneChanged {
        scene: AppScene::Background,
    };
    for settings in [everywhere(), wake_on(), VoiceSettings::default()] {
        let mut session = jarvis_voice::VoiceSession::new(VoiceSettings::default());
        let mut now = 1_000;
        let mut step = |event: VoiceEvent| {
            now += 200;
            session.step(now, event)
        };
        assert_eq!(step(behind.clone()), []);
        assert_eq!(step(VoiceEvent::SettingsChanged(settings)), []);
        for _ in 0..200 {
            assert_eq!(step(VoiceEvent::Tick), []);
        }
        let begins = step(VoiceEvent::SceneChanged {
            scene: AppScene::Active,
        });
        assert_eq!(has(&begins, &VoiceEffect::ArmWakeWord), settings.wake_word);
    }
}

// ---- lost all the same ----------------------------------------------------------------------------------

/// Reported in 3 of 4 calls: a session that mixes may listen again behind another app when the
/// call is over (docs/research/iphone/speech.md).
#[test]
fn after_a_call_it_listens_again_behind_the_other_app() {
    for call_ms in [2_000, 25_000, 600_000] {
        with_every_recognizer(everywhere(), |p| {
            leaves(p);
            p.call_begins();
            p.pause(call_ms);
            assert!(!p.session.status().needs_owner, "iOS may still say so");
            p.call_ends(true);
            p.pause(500);
            hey_jarvis_works(p, "open Settings");
        });
    }
    // iOS says so while the call still has the microphone: it is asked for again.
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.call_begins();
        p.pause(60_000);
        p.refused_until = p.now + 5_000;
        p.call_ends(true);
        p.pause(8_000);
        hey_jarvis_works(p, "open Settings");
    });
}

#[test]
fn it_is_not_asked_for_without_end() {
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.call_begins();
        p.pause(60_000);
        p.refused_until = u64::MAX;
        p.call_ends(true);
        let tries = |p: &Phone| {
            p.count(&VoiceEffect::ActivateAudioSession) + p.count(&VoiceEffect::RetryAudioSession)
        };
        let before = tries(p);
        let all: u64 = SESSION_RETRY_MS.iter().sum();
        p.pause(all - 1_000);
        assert!(!p.session.status().needs_owner);
        p.pause(1_500);
        assert_eq!(tries(p) - before, SESSION_RETRY_MS.len());
        waits_for_the_owner(p);
        p.refused_until = 0;
        comes_back(p);
        p.pause(500);
        hey_jarvis_works(p, "open Settings");
    });
}

/// Refused in front already (a call goes on while the owner is in Jarvis): there was no
/// microphone that could go on behind another app.
#[test]
fn what_was_never_opened_is_not_asked_for_behind_another_app() {
    with_every_recognizer(everywhere(), |p| {
        p.lock(true);
        p.in_a_call = true;
        p.lock(false);
        comes_back(p);
        p.pause(1_500);
        assert!(!p.listens());
        leaves(p);
        p.in_a_call = false;
        waits_for_the_owner(p);
        comes_back(p);
        p.pause(500);
        hey_jarvis_works(p, "open Settings");
    });
}

/// iOS does not want it to go on (its audio service restarted).
#[test]
fn an_end_without_a_go_on_waits_for_the_owner() {
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.call_begins();
        p.pause(1_000);
        // (Before the first try of its own.)
        p.call_ends(false);
        waits_for_the_owner(p);
        comes_back(p);
        p.pause(500);
        hey_jarvis_works(p, "open Settings");
    });
}

/// The hardware stopped behind another app and did not start again: iOS reports nothing, the
/// shell found out ([`VoiceEvent::MicrophoneLost`]).
#[test]
fn a_lost_microphone_is_given_up_with_what_was_heard() {
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.pause(1_000);
        p.microphone_is_lost();
        waits_for_the_owner(p);
        comes_back(p);
        p.pause(500);
        hey_jarvis_works(p, "open Settings");
    });
    // In the middle of a request: it is gone, and starts nothing later.
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.pause(1_000);
        p.say("Hey Jarvis, delete my");
        p.pause(500);
        assert_eq!(p.phase(), VoicePhase::Listening);
        p.microphone_is_lost();
        assert_eq!(p.phase(), VoicePhase::Idle);
        waits_for_the_owner(p);
        comes_back(p);
        p.pause(3_000);
        assert_eq!(p.started(), []);
    });
    // While the voice task runs: the task goes on, and Jarvis speaks at its end.
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.say("Hey Jarvis, open Settings");
        p.pause(4_000);
        p.microphone_is_lost();
        assert!(p.task_runs() && !p.listens());
        p.pause(20_000);
        assert!(!p.mic, "asks for the microphone again");
        p.task_reports(TaskEvent::FinishedOk { answer: None });
        assert_eq!(p.said().last().map(String::as_str), Some("Done."));
        p.pause(5_000);
        waits_for_the_owner(p);
    });
}

/// A call takes it: the shell may notice that the hardware stands still as well. What iOS said
/// first counts, because it will also say that the call is over.
#[test]
fn the_interruption_that_is_known_decides() {
    with_every_recognizer(everywhere(), |p| {
        leaves(p);
        p.pause(1_000);
        p.call_begins();
        p.send(VoiceEvent::MicrophoneLost);
        assert!(!p.session.status().needs_owner);
        p.pause(30_000);
        p.call_ends(true);
        p.pause(500);
        hey_jarvis_works(p, "open Settings");
    });
}

/// In front it is only a failure like any other: the owner is there, and iOS opens it again.
#[test]
fn a_microphone_lost_in_front_waits_for_the_owner_too() {
    with_every_recognizer(wake_on(), |p| {
        p.microphone_is_lost();
        assert!(p.session.status().needs_owner);
        p.pause(60_000);
        assert!(!p.listens());
        p.tap_microphone();
        assert!(p.listens());
    });
}

/// What cannot start is not tried for ever behind another app either: every try there is in vain,
/// and the audio session is held for nothing.
#[test]
fn what_cannot_start_there_is_given_up() {
    let failed = VoiceEvent::RecognizerFailed {
        reason: "The microphone could not start.".into(),
    };
    let mut v = Voice::new(everywhere());
    v.send(VoiceEvent::SceneChanged {
        scene: AppScene::Background,
    });
    for _ in 1..MAX_FAILED_STARTS {
        assert_eq!(v.send(failed.clone()), []);
        assert_eq!(v.wait(WAKE_RETRY_MS), [VoiceEffect::ArmWakeWord]);
    }
    let out = v.send(failed);
    assert!(
        matches!(
            &out[..],
            [
                VoiceEffect::ListeningFailed { .. },
                VoiceEffect::DeactivateAudioSession
            ]
        ),
        "{out:?}"
    );
    assert!(v.session.status().needs_owner);
    for _ in 0..100 {
        assert_eq!(v.wait(WAKE_RETRY_MS), []);
    }
    let out = v.send(VoiceEvent::SceneChanged {
        scene: AppScene::Active,
    });
    assert_eq!(
        out,
        [VoiceEffect::ActivateAudioSession, VoiceEffect::ArmWakeWord]
    );
    assert!(!v.session.status().needs_owner);
}

// ---- a transcript that waits for Start ---------------------------------------------------------------------

fn dictates(p: &mut Phone, words: &str) {
    p.tap_microphone();
    p.pause(300);
    p.say(words);
    p.pause(300);
    p.tap_microphone();
    p.pause(2_000);
    assert_eq!(row(p), Some(words));
}

/// The row with Start.
fn row(p: &Phone) -> Option<&str> {
    p.row
        .as_ref()
        .filter(|r| r.waits)
        .map(|r| r.text.trim_end_matches('.'))
}

/// Without the setting nothing is listened for while a row waits. With it the microphone would
/// be off when the owner leaves Jarvis, and stay so: so the wake word goes on, and the row waits
/// beside it.
#[test]
fn a_row_that_waits_does_not_make_jarvis_deaf_behind_other_apps() {
    with_every_recognizer(everywhere(), |p| {
        dictates(p, "write to Bob");
        assert!(p.session.status().wake_armed && p.mic);
        assert!(matches!(p.phase(), VoicePhase::Confirming { .. }));
        leaves(p);
        p.pause(60_000);
        hey_jarvis_works(p, "turn off Wi-Fi");
        assert_eq!(p.mic_opens, 1);
        // The words are still there, and still the owner's.
        comes_back(p);
        assert_eq!(row(p), Some("write to Bob"));
        p.tap_start();
        assert_eq!(p.started().last().unwrap().1, TaskOrigin::Phone);
        assert_eq!(p.started().last().unwrap().0, "write to Bob");
        assert_eq!(p.row.as_ref().map(|r| r.waits), Some(false));
    });
    with_every_recognizer(wake_on(), |p| {
        dictates(p, "write to Bob");
        p.pause(5_000);
        assert!(!p.mic && !p.session.status().wake_armed);
    });
}

#[test]
fn the_row_is_there_again_after_whatever_was_said() {
    for said in [
        "Hey Jarvis, never mind",
        "Hey Jarvis",
        "Hey Jarvis, stop",
        "what shall we eat tonight",
    ] {
        with_every_recognizer(everywhere(), |p| {
            dictates(p, "write to Bob");
            p.say(said);
            p.pause(15_000);
            assert_eq!(row(p), Some("write to Bob"), "after {said:?}");
            assert_eq!(p.started(), []);
        });
    }
    // A request that could not start.
    with_every_recognizer(everywhere(), |p| {
        dictates(p, "write to Bob");
        p.refuses = Some(TaskEvent::StartRefused { busy: false });
        p.say("Hey Jarvis, open Mail");
        p.pause(3_000);
        assert_eq!(p.started_by_voice(), ["open Mail"]);
        assert_eq!(row(p), Some("write to Bob"));
    });
}

#[test]
fn the_row_goes_with_the_owners_touch_only() {
    with_every_recognizer(everywhere(), |p| {
        dictates(p, "write to Bob");
        p.tap_discard();
        assert!(p.row.is_none() && p.phase() == VoicePhase::Idle);
        p.pause(1_000);
        assert!(p.row.is_none() && p.session.status().wake_armed);
        // A new one takes the place of the old one.
        dictates(p, "write to Bob");
        dictates(p, "call Anna");
        p.tap_discard();
        p.pause(1_000);
        assert!(p.row.is_none());
    });
    // A start that is refused puts the words back, once.
    with_every_recognizer(everywhere(), |p| {
        dictates(p, "write to Bob");
        p.refuses = Some(TaskEvent::StartRefused { busy: true });
        p.tap_start();
        assert_eq!(row(p), Some("write to Bob"));
        p.tap_discard();
        p.pause(3_000);
        assert!(p.row.is_none());
    });
}

/// The switch is touched while a row waits, or while a request is listened for beside one.
#[test]
fn the_row_stays_when_the_setting_changes() {
    with_every_recognizer(everywhere(), |p| {
        dictates(p, "write to Bob");
        for settings in [
            wake_on(),
            everywhere(),
            VoiceSettings::default(),
            everywhere(),
        ] {
            p.change_settings(settings);
            assert_eq!(row(p), Some("write to Bob"), "{settings:?}");
            assert_eq!(p.listens(), settings.listen_in_background, "{settings:?}");
        }
        p.say("Hey Jarvis, open");
        p.pause(300);
        assert_eq!(p.phase(), VoicePhase::Listening);
        p.change_settings(VoiceSettings::default());
        assert_eq!(row(p), Some("write to Bob"));
        p.tap_start();
        assert_eq!(p.started().last().unwrap().0, "write to Bob");
    });
}

/// Behind another app the setting goes in the middle of a request (iOS took a permission away):
/// nothing may be listened for any more, and the row is back in the same step.
#[test]
fn the_row_is_there_at_once_when_a_request_ends_with_the_setting() {
    with_every_recognizer(everywhere(), |p| {
        dictates(p, "write to Bob");
        leaves(p);
        p.pause(2_000);
        p.say("Hey Jarvis, open Mail");
        p.pause(300);
        assert_eq!(p.phase(), VoicePhase::Listening);
        p.change_settings(wake_on());
        assert_eq!(row(p), Some("write to Bob"));
        assert!(matches!(p.phase(), VoicePhase::Confirming { .. }));
        assert!(!p.listens() && !p.mic);
    });
}

#[test]
fn a_task_from_elsewhere_can_be_stopped_while_the_row_waits() {
    with_every_recognizer(everywhere(), |p| {
        dictates(p, "write to Bob");
        p.types_a_task();
        p.pause(1_000);
        p.say("Hey Jarvis, stop!");
        p.pause(3_000);
        assert!(!p.task_runs());
        assert_eq!(row(p), Some("write to Bob"));
    });
}
