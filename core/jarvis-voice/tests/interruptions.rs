#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! What takes the microphone from Jarvis: calls, other apps' sound, a recogniser that cannot
//! run. Voice comes back by itself or with the owner's next touch, says why it does not
//! listen, and does not take the audio session again and again.

mod common;

use common::phone::{with_every_recognizer, Phone, Recognizer, NO_SPEECH};
use common::wake_on;
use jarvis_voice::{
    phrases, AppScene, TaskEvent, VoiceEffect, VoiceEvent, VoicePhase, VoiceSettings,
};

/// Wake word off.
fn button_only() -> VoiceSettings {
    VoiceSettings::default()
}

/// "Hey Jarvis, …" starts its request.
fn hey_jarvis_works(p: &mut Phone) {
    p.say("Hey Jarvis, open Settings");
    p.pause(2_500);
    assert_eq!(p.started_by_voice(), ["open Settings"]);
}

/// The microphone button works.
fn the_button_works(p: &mut Phone) {
    p.tap_microphone();
    p.pause(300);
    p.say("open Settings");
    p.pause(300);
    p.tap_microphone();
    p.pause(2_000);
    assert_eq!(
        p.row.as_ref().map(|r| r.text.trim_end_matches('.')),
        Some("open Settings")
    );
}

fn activations(p: &Phone) -> usize {
    p.count(&VoiceEffect::ActivateAudioSession) + p.count(&VoiceEffect::RetryAudioSession)
}

/// VOICE-5. The end of an interruption is not always reported. Before: from then on nothing
/// listened and nothing was said until the app was started again.
#[test]
fn voice_comes_back_with_the_owner() {
    with_every_recognizer(wake_on(), |p| {
        p.call_begins();
        p.scene(AppScene::Inactive);
        p.scene(AppScene::Background);
        p.pause(300_000);
        p.in_a_call = false;
        p.scene(AppScene::Active);
        p.pause(500);
        hey_jarvis_works(p);
    });
    for settings in [wake_on(), button_only()] {
        with_every_recognizer(settings, |p| {
            p.tap_microphone();
            p.pause(500);
            p.call_begins();
            p.pause(60_000);
            p.in_a_call = false;
            p.pause(10_000);
            the_button_works(p);
        });
    }
}

/// Jarvis in front, and nobody touches it.
#[test]
fn hey_jarvis_comes_back_by_itself_after_a_call() {
    for call_ms in [500, 2_000, 5_000, 11_000, 19_000] {
        with_every_recognizer(wake_on(), |p| {
            p.call_begins();
            p.pause(call_ms);
            p.in_a_call = false;
            p.pause(8_500);
            hey_jarvis_works(p);
        });
    }
    // A long one: it is not asked for without end.
    with_every_recognizer(wake_on(), |p| {
        let before = activations(p);
        p.call_begins();
        p.pause(600_000);
        assert_eq!(activations(p) - before, 5);
        // Its end is reported in the end.
        p.call_ends(true);
        p.pause(500);
        hey_jarvis_works(p);
    });
}

/// The system reports the end while the call still has the microphone.
#[test]
fn an_end_that_is_reported_too_early() {
    with_every_recognizer(wake_on(), |p| {
        p.call_begins();
        p.pause(30_000);
        p.refused_until = p.now + 2_500;
        p.call_ends(true);
        p.pause(4_000);
        hey_jarvis_works(p);
    });
}

/// The owner comes back or taps while the call goes on: it is refused. Its real end gives
/// the microphone back, without another touch.
#[test]
fn a_touch_during_a_call_does_not_keep_voice_off_after_it() {
    let touches: [fn(&mut Phone); 2] = [
        |p| {
            p.scene(AppScene::Inactive);
            p.scene(AppScene::Active);
        },
        Phone::tap_microphone,
    ];
    for touch in touches {
        with_every_recognizer(wake_on(), |p| {
            p.call_begins();
            p.pause(30_000);
            touch(p);
            p.pause(60_000);
            assert!(!p.listens());
            assert_eq!(p.phase(), VoicePhase::Idle);
            p.call_ends(true);
            p.pause(500);
            hey_jarvis_works(p);
        });
    }
}

/// "Jarvis, stop" comes back too while the task goes on.
#[test]
fn jarvis_stop_comes_back_by_itself_after_a_call() {
    with_every_recognizer(wake_on(), |p| {
        hey_jarvis_works(p);
        p.pause(3_000);
        p.call_begins();
        p.pause(5_000);
        p.in_a_call = false;
        p.pause(3_000);
        p.say("Jarvis, stop!");
        p.pause(2_500);
        assert_eq!(p.stops(), 1);
    });
}

/// Nobody asked Jarvis for anything: it does not stop the song the owner has just started. The
/// microphone button does.
#[test]
fn a_song_goes_on_until_the_owner_wants_jarvis() {
    with_every_recognizer(wake_on(), |p| {
        p.music_begins();
        p.pause(60_000);
        assert!(p.music && !p.listens());
        the_button_works(p);
        assert!(!p.music);
    });
}

/// The system says that Jarvis should not go on by itself.
#[test]
fn an_end_without_go_on_waits_for_the_owner() {
    with_every_recognizer(wake_on(), |p| {
        let before = activations(p);
        p.call_begins();
        p.pause(500);
        p.call_ends(false);
        p.pause(60_000);
        assert_eq!(activations(p), before);
        assert!(!p.listens());
        p.scene(AppScene::Inactive);
        p.scene(AppScene::Active);
        p.pause(500);
        hey_jarvis_works(p);
    });
}

/// The owner has made voice work again; then the report of the end comes, without "go on".
#[test]
fn a_late_end_says_nothing_about_now() {
    with_every_recognizer(wake_on(), |p| {
        p.call_begins();
        p.pause(30_000);
        p.in_a_call = false;
        p.scene(AppScene::Inactive);
        p.scene(AppScene::Active);
        p.pause(500);
        assert!(p.listens());
        p.call_ends(false);
        p.pause(500);
        hey_jarvis_works(p);
    });
}

/// VOICE-7, VOICE-20. A permission is missing, or Siri and Dictation are switched off. Before:
/// the audio session was taken every five seconds for as long as Jarvis was in front, and
/// nothing said why it did not listen.
#[test]
fn what_cannot_listen_is_not_started_for_ever() {
    let reason = "Siri and Dictation are switched off.";
    with_every_recognizer(wake_on(), |p| {
        p.fails = Some((200, reason));
        p.listening_fails();
        p.pause(300_000);
        assert_eq!(activations(p), 3);
        assert!(!p.listens() && !p.audio_active);
        assert_eq!(p.problem.as_deref(), Some(reason));
        assert_eq!(p.said(), Vec::<String>::new());
        // The owner comes back to Jarvis: it is tried again.
        p.scene(AppScene::Background);
        p.scene(AppScene::Active);
        p.pause(300_000);
        assert_eq!(activations(p), 6);
        p.fails = None;
        p.scene(AppScene::Background);
        p.scene(AppScene::Active);
        p.pause(500);
        hey_jarvis_works(p);
        assert_eq!(p.problem, None);
    });
}

/// A recogniser that listens, hears nothing and gives up after a while is no broken one:
/// "Hey Jarvis" works after a night in a quiet room.
#[test]
fn a_quiet_room_does_not_switch_listening_off() {
    with_every_recognizer(wake_on(), |p| {
        p.fails = Some((10_000, NO_SPEECH));
        p.listening_fails();
        p.pause(1_800_000);
        assert_eq!(p.problem, None);
        p.fails = None;
        p.pause(15_000);
        hey_jarvis_works(p);
    });
}

/// In a quiet room some recognisers give up after a while. Before: Jarvis was deaf for five
/// seconds each time.
#[test]
fn a_recogniser_that_gives_up_in_a_quiet_room_goes_on_at_once() {
    for after in [100, 500, 1_500, 3_000] {
        with_every_recognizer(wake_on(), |p| {
            // (It gives up every six seconds.)
            p.fails = Some((6_000, NO_SPEECH));
            p.listening_fails();
            for _ in 0..3 {
                gives_up(p);
            }
            p.pause(after);
            hey_jarvis_works(p);
            for _ in 0..3 {
                gives_up(p);
            }
            p.pause(after);
            p.say("Jarvis, stop!");
            p.pause(2_500);
            assert_eq!(p.stops(), 1);
        });
    }
}

/// Until what listens now has given up.
fn gives_up(p: &mut Phone) {
    let starts = |p: &Phone| p.log.iter().filter(|(_, e)| is_start(e)).count();
    let before = starts(p);
    while !p.listens() {
        p.pause(50);
    }
    while p.listens() && starts(p) == before {
        p.pause(50);
    }
}

fn is_start(effect: &VoiceEffect) -> bool {
    matches!(
        effect,
        VoiceEffect::ArmWakeWord | VoiceEffect::StartRecognizer
    )
}

/// VOICE-7. Before: "I did not catch that.", as if it had listened.
#[test]
fn the_button_says_why_jarvis_cannot_listen() {
    let reason = "Speech recognition or the microphone is not allowed.";
    with_every_recognizer(button_only(), |p| {
        p.fails = Some((100, reason));
        p.tap_microphone();
        p.pause(1_000);
        assert_eq!(p.phase(), VoicePhase::Idle);
        assert_eq!(p.said(), [phrases::NOT_LISTENING]);
        assert_eq!(p.problem.as_deref(), Some(reason));
        p.pause(60_000);
        assert_eq!(activations(p), 1);
        p.fails = None;
        the_button_works(p);
        assert_eq!(p.problem, None);
    });
    // Nothing was said into a microphone that works: that is no reason to show.
    with_every_recognizer(button_only(), |p| {
        p.late_final = common::phone::LateFinal::Failure;
        p.tap_microphone();
        p.pause(1_000);
        p.tap_microphone();
        p.pause(1_000);
        assert_eq!(p.said(), [phrases::NOT_CAUGHT]);
        assert_eq!(p.problem, None);
    });
}

/// The keyword engine hears "Hey Jarvis", and Apple's recogniser cannot run.
#[test]
fn hey_jarvis_says_why_jarvis_cannot_listen() {
    let reason = "Siri and Dictation are switched off.";
    let mut p = Phone::new(Recognizer::KeywordEngine { sure: true }, wake_on());
    p.fails = Some((100, reason));
    p.say("Hey Jarvis, open Settings");
    p.pause(500);
    assert_eq!(p.said(), [phrases::NOT_LISTENING]);
    assert_eq!(p.problem.as_deref(), Some(reason));
    assert_eq!(p.started_by_voice(), Vec::<String>::new());
}

/// While a task runs the stop words matter more than the audio session: they are tried
/// again for as long as it runs, and the phone shows why they are not heard.
#[test]
fn jarvis_stop_is_tried_again_for_as_long_as_the_task_runs() {
    let reason = "The recogniser is not available.";
    with_every_recognizer(wake_on(), |p| {
        hey_jarvis_works(p);
        p.fails = Some((200, reason));
        p.listening_fails();
        p.pause(120_000);
        assert_eq!(p.problem.as_deref(), Some(reason));
        p.fails = None;
        p.pause(5_500);
        assert_eq!(p.problem.as_deref(), Some(reason));
        p.pause(3_000);
        assert_eq!(p.problem, None);
        p.say("Jarvis, stop!");
        p.pause(2_500);
        assert_eq!(p.stops(), 1);
    });
}

/// A touch that cannot start the audio session changes nothing else: no sound that says "I am
/// listening", no line, and what was asked for before does not start.
#[test]
fn a_refused_touch_leaves_nothing_open() {
    with_every_recognizer(button_only(), |p| {
        p.in_a_call = true;
        p.tap_microphone();
        p.say("open Settings");
        p.pause(60_000);
        assert_eq!(p.phase(), VoicePhase::Idle);
        assert!(!p.audio_active && !p.listens());
        assert_eq!(p.said(), Vec::<String>::new());
        assert_eq!(p.row, None);
        assert_eq!(activations(p), 1);
        p.in_a_call = false;
        the_button_works(p);
    });
}

/// A task that ends during a call: no line over the call, and none later.
#[test]
fn nothing_is_said_over_a_call() {
    with_every_recognizer(wake_on(), |p| {
        hey_jarvis_works(p);
        p.pause(3_000);
        let before = p.said().len();
        p.call_begins();
        p.pause(1_500);
        p.task_reports(TaskEvent::FinishedOk { answer: None });
        p.pause(60_000);
        p.call_ends(true);
        p.pause(3_000);
        assert_eq!(p.said().len(), before);
        assert!(p.listens());
    });
}

#[test]
fn a_refused_line_does_not_block_the_next_exchange() {
    with_every_recognizer(wake_on(), |p| {
        p.send(VoiceEvent::AudioRefused);
        p.pause(1_500);
        hey_jarvis_works(p);
    });
}
