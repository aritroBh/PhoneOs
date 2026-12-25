#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! `JarvisVoice` and the voice task origin across the FFI.

use jarvis_core_ffi::{
    default_voice_settings, voice_origin_to_proto, voice_timings, JarvisError, JarvisVoice,
    TaskSpec, VoiceEffect, VoiceEvent, VoicePhase, VoiceScene, VoiceSettings, VoiceSpeakAnswers,
    VoiceTaskEvent, VoiceTaskOrigin,
};
use jarvis_proto as p;

fn wake_on() -> VoiceSettings {
    VoiceSettings {
        wake_word: true,
        ..default_voice_settings()
    }
}

#[test]
fn defaults_and_timings_match_the_core() {
    let d = default_voice_settings();
    assert!(!d.wake_word);
    assert_eq!(d.speak_answers, VoiceSpeakAnswers::Never);
    assert!(d.confirm_push_to_talk);
    let t = voice_timings();
    assert_eq!(t.speaking_tail_ms, jarvis_voice::SPEAKING_TAIL_MS);
    assert_eq!(t.endpoint_silence_ms, jarvis_voice::ENDPOINT_SILENCE_MS);
}

#[test]
fn a_hands_free_request_starts_as_voice_and_a_spoken_yes_does_nothing() {
    let voice = JarvisVoice::new(wake_on());
    let out = voice.step(10, VoiceEvent::Tick).unwrap();
    assert_eq!(
        out,
        [VoiceEffect::ActivateAudioSession, VoiceEffect::ArmWakeWord]
    );
    let out = voice
        .step(
            20,
            VoiceEvent::FinalTranscript {
                text: "Hey Jarvis, open Settings".into(),
            },
        )
        .unwrap();
    let request = out
        .iter()
        .find_map(|e| match e {
            VoiceEffect::StartTask {
                text,
                origin: VoiceTaskOrigin::Voice,
                request,
            } if text == "open Settings" => Some(*request),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{out:?}"));
    voice
        .step(
            30,
            VoiceEvent::RequestTask {
                request,
                event: VoiceTaskEvent::Started,
            },
        )
        .unwrap();
    voice
        .step(
            40,
            VoiceEvent::RequestTask {
                request,
                event: VoiceTaskEvent::WaitingForApproval,
            },
        )
        .unwrap();
    let out = voice
        .step(5_000, VoiceEvent::FinalTranscript { text: "yes".into() })
        .unwrap();
    assert!(
        !out.iter()
            .any(|e| matches!(e, VoiceEffect::StartTask { .. } | VoiceEffect::StopTask)),
        "{out:?}"
    );
    assert_eq!(
        voice.status().unwrap().phase,
        VoicePhase::TaskRunning {
            question_pending: true
        }
    );
}

#[test]
fn the_task_spec_carries_the_voice_origin() {
    let spec = TaskSpec {
        id: "t".into(),
        text: "open Settings".into(),
        remote: false,
        voice: true,
        wants_answer: true,
        from_file: false,
        asked_ms: 1_766_600_000_000,
        started_by_voice: true,
    };
    let core: p::TaskSpec = spec.clone().into();
    assert_eq!(core.origin, p::TaskOrigin::Voice);
    assert!(core.started_by_voice);
    assert_eq!(TaskSpec::from(core), spec);
    // A step of a workflow from a file (SEC-5): neither the owner's words nor a voice's.
    let file = TaskSpec {
        voice: false,
        from_file: true,
        ..spec.clone()
    };
    let core: p::TaskSpec = file.clone().into();
    assert_eq!(core.origin, p::TaskOrigin::File);
    assert_eq!(TaskSpec::from(core), file);
    let both = TaskSpec {
        remote: true,
        from_file: true,
        ..spec
    };
    let core: p::TaskSpec = both.into();
    assert_eq!(core.origin, p::TaskOrigin::Remote);
    assert_eq!(
        voice_origin_to_proto(VoiceTaskOrigin::Phone),
        p::TaskOrigin::Phone
    );
    assert_eq!(
        voice_origin_to_proto(VoiceTaskOrigin::Voice),
        p::TaskOrigin::Voice
    );
}

/// The shell keeps the microphone's hardware on by `keeps_microphone`, and shows by
/// `needs_owner` that nothing will listen by itself.
#[test]
fn the_status_says_whether_the_microphone_stays_on() {
    let voice = JarvisVoice::new(VoiceSettings {
        listen_in_background: true,
        ..wake_on()
    });
    voice.step(10, VoiceEvent::Tick).unwrap();
    let status = voice.status().unwrap();
    assert!(status.wake_armed && status.keeps_microphone && !status.needs_owner);
    let scene = VoiceScene::Background;
    voice.step(20, VoiceEvent::SceneChanged { scene }).unwrap();
    assert!(voice.status().unwrap().keeps_microphone);
    let out = voice.step(30, VoiceEvent::MicrophoneLost).unwrap();
    assert_eq!(
        out,
        [
            VoiceEffect::DisarmWakeWord,
            VoiceEffect::DeactivateAudioSession
        ]
    );
    let status = voice.status().unwrap();
    assert!(!status.wake_armed && !status.keeps_microphone && status.needs_owner);
    // Without the setting it is on only while something listens.
    let voice = JarvisVoice::new(wake_on());
    voice.step(10, VoiceEvent::Tick).unwrap();
    assert!(!voice.status().unwrap().keeps_microphone);
}

#[cfg(feature = "panic-hooks")]
#[test]
fn a_panic_poisons_the_voice_object() {
    let voice = JarvisVoice::new(default_voice_settings());
    voice.debug_panic_next_step();
    assert!(matches!(
        voice.step(1, VoiceEvent::Tick),
        Err(JarvisError::Internal { .. })
    ));
    assert!(matches!(
        voice.step(2, VoiceEvent::Tick),
        Err(JarvisError::Poisoned { .. })
    ));
    assert!(matches!(voice.status(), Err(JarvisError::Poisoned { .. })));
}

/// The request id crosses the FFI both ways: only a start reported with the id of the
/// `StartTask` is the voice task; a start without it is another task's, and a late start
/// of the request after it was answered is stopped.
#[test]
fn the_request_id_crosses_the_ffi_both_ways() {
    let voice = JarvisVoice::new(wake_on());
    voice.step(10, VoiceEvent::Tick).unwrap();
    let out = voice
        .step(
            20,
            VoiceEvent::FinalTranscript {
                text: "Hey Jarvis, open Settings".into(),
            },
        )
        .unwrap();
    let request = out
        .iter()
        .find_map(|e| match e {
            VoiceEffect::StartTask { request, .. } => Some(*request),
            _ => None,
        })
        .unwrap();
    let out = voice
        .step(
            30,
            VoiceEvent::Task {
                event: VoiceTaskEvent::Started,
            },
        )
        .unwrap();
    assert!(
        !out.iter().any(|e| matches!(e, VoiceEffect::Speak { .. })),
        "{out:?}"
    );
    assert_eq!(voice.status().unwrap().phase, VoicePhase::Starting);
    assert!(voice.status().unwrap().other_task_running);
    voice
        .step(
            40,
            VoiceEvent::RequestTask {
                request,
                event: VoiceTaskEvent::StartRefused { busy: true },
            },
        )
        .unwrap();
    assert_eq!(voice.status().unwrap().phase, VoicePhase::Idle);
    let late = voice
        .step(
            50,
            VoiceEvent::RequestTask {
                request,
                event: VoiceTaskEvent::Started,
            },
        )
        .unwrap();
    assert!(late.contains(&VoiceEffect::StopTask), "{late:?}");
    assert_eq!(voice.status().unwrap().phase, VoicePhase::Idle);
}

/// A start that lacks something crosses the FFI as itself, with its own words.
#[test]
fn a_start_that_lacks_something_crosses_the_ffi() {
    let voice = JarvisVoice::new(wake_on());
    voice.step(5, VoiceEvent::Tick).unwrap();
    let out = voice
        .step(
            10,
            VoiceEvent::FinalTranscript {
                text: "Hey Jarvis, open Settings".into(),
            },
        )
        .unwrap();
    let request = out
        .iter()
        .find_map(|e| match e {
            VoiceEffect::StartTask { request, .. } => Some(*request),
            _ => None,
        })
        .unwrap();
    let out = voice
        .step(
            20,
            VoiceEvent::RequestTask {
                request,
                event: VoiceTaskEvent::NotReady,
            },
        )
        .unwrap();
    assert!(
        out.iter()
            .any(|e| matches!(e, VoiceEffect::Speak { text, .. }
            if text == "I cannot start yet. The reason is on your phone.")),
        "{out:?}"
    );
}

/// The scene crosses the FFI: covered (inactive) keeps the wake word armed but a hands-free
/// request starts nothing and says nothing; active again, it starts.
#[test]
fn the_scene_crosses_the_ffi() {
    let voice = JarvisVoice::new(wake_on());
    voice.step(10, VoiceEvent::Tick).unwrap();
    let inactive = VoiceEvent::SceneChanged {
        scene: VoiceScene::Inactive,
    };
    voice.step(15, inactive).unwrap();
    assert!(voice.status().unwrap().wake_armed);
    let heard = || VoiceEvent::FinalTranscript {
        text: "Hey Jarvis, open Settings".into(),
    };
    let out = voice.step(20, heard()).unwrap();
    assert!(out.is_empty(), "{out:?}");
    let active = VoiceEvent::SceneChanged {
        scene: VoiceScene::Active,
    };
    voice.step(25, active).unwrap();
    let out = voice.step(30, heard()).unwrap();
    assert!(
        out.iter()
            .any(|e| matches!(e, VoiceEffect::StartTask { .. })),
        "{out:?}"
    );
    let background = VoiceEvent::SceneChanged {
        scene: VoiceScene::Background,
    };
    let out = voice.step(35, background).unwrap();
    assert!(out.contains(&VoiceEffect::StopRecognizer), "{out:?}");
}

/// "Try it": the phrase crosses the bridge with how clearly it was heard, and starts nothing.
#[test]
fn the_wake_word_is_tried() {
    let voice = JarvisVoice::new(VoiceSettings {
        wake_word: true,
        ..default_voice_settings()
    });
    voice.step(0, VoiceEvent::Tick).unwrap();
    let status = voice.status().unwrap();
    assert!(status.can_try && !status.trying);
    voice
        .step(1_000, VoiceEvent::TryWakeWord { on: true })
        .unwrap();
    assert!(voice.status().unwrap().trying);
    for sure in [true, false] {
        assert_eq!(
            voice
                .step(2_000, VoiceEvent::WakeDetected { sure })
                .unwrap(),
            [VoiceEffect::WakeWordHeard { sure }]
        );
    }
    voice
        .step(3_000, VoiceEvent::TryWakeWord { on: false })
        .unwrap();
    assert!(!voice.status().unwrap().trying);
}
