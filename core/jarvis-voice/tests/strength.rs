//! Lines of the voice session that no test noticed when they were broken
//! (docs/TEST-STRENGTH.md): what the room can start, what is an echo, what a stop ends.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_proto::TaskOrigin;
use jarvis_voice::phrases::{BUSY, COULD_NOT, NOT_CAUGHT, REST_ON_PHONE, STOPPED, TOO_LONG};
use jarvis_voice::{
    answer_line, contains_wake_word, parse_after_report, parse_utterance, wake_then_stop,
    SpeakAnswers, TaskEvent, VoiceEffect, VoiceEvent, VoicePhase, VoiceSession, VoiceSettings,
    ECHO_WINDOW_MS, ENDPOINT_SILENCE_MS, MAX_PARSE_CHARS, MAX_REQUEST_CHARS,
    MAX_SPOKEN_ANSWER_CHARS, START_TIMEOUT_MS,
};

fn texts(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

fn stops_a_task(out: &[VoiceEffect]) -> bool {
    out.contains(&VoiceEffect::StopTask)
}

fn count(out: &[VoiceEffect], wanted: &VoiceEffect) -> usize {
    out.iter().filter(|e| *e == wanted).count()
}

/// A voice task that runs, everything said about it spoken to the end.
fn task_running(settings: VoiceSettings) -> Voice {
    let mut v = Voice::new(settings);
    v.final_("Hey Jarvis, turn on the lights");
    v.task(TaskEvent::Started);
    v.speech_done();
    v
}

// ---- what the room can start ------------------------------------------------------------------

/// A task runs that was started elsewhere. "Jarvis, stop the music" stops it. What was said
/// in the same breath starts nothing.
///
/// Before: the recording went on, and its final transcript with all the words reached the
/// session. Now the recording is replaced when the task has ended (the shell drops what the
/// old one still reports), so the session hears only what is said after that.
#[test]
fn what_follows_a_stop_in_the_same_recording_starts_nothing() {
    let mut v = Voice::new(wake_on());
    v.other(TaskEvent::Started);
    assert!(stops_a_task(&v.partial("Jarvis, stop the music")));
    v.partial("Jarvis, stop the music and order");
    let out = v.other(TaskEvent::Stopped);
    assert!(has(&out, &VoiceEffect::DisarmWakeWord), "{out:?}");
    assert!(has(&out, &VoiceEffect::ArmWakeWord), "{out:?}");
    v.speech_done();
    let out = v.final_("a pizza for me");
    assert_eq!(v.starts(), vec![]);
    assert_eq!(said(&out), Vec::<String>::new());
    // The next recording is a fresh one.
    v.final_("Hey Jarvis, order a pizza for me");
    assert_eq!(
        v.starts(),
        vec![("order a pizza for me".to_owned(), TaskOrigin::Voice)]
    );
}

/// A radio talks for longer than Jarvis reads of one text: the recording is replaced, so that
/// "Hey Jarvis" is heard again after it. Not in the middle of a request, though the text it
/// stands in is that long by then, and not when nothing was heard at all.
#[test]
fn an_endless_text_is_dropped_but_never_during_a_request() {
    let sentence = "somebody talks about everything ";
    let nearly = sentence.repeat(MAX_PARSE_CHARS / sentence.len());
    let dropped = |out: &[VoiceEffect]| {
        has(out, &VoiceEffect::DisarmWakeWord) || has(out, &VoiceEffect::StopRecognizer)
    };
    let mut v = Voice::new(wake_on());
    assert!(!dropped(&v.partial(&nearly)));
    let out = v.partial(&format!("{nearly}{sentence}"));
    assert!(dropped(&out) && has(&out, &VoiceEffect::ArmWakeWord));

    let mut v = Voice::new(wake_on());
    v.partial(&nearly);
    v.wait(2 * ENDPOINT_SILENCE_MS);
    let request = format!("{nearly}Hey Jarvis turn on the lights");
    assert!(request.len() > MAX_PARSE_CHARS);
    let out = v.partial(&request);
    assert!(!dropped(&out), "{out:?}");
    v.wait(2 * ENDPOINT_SILENCE_MS);
    assert_eq!(v.starts()[0].0, "turn on the lights");

    // Another task ran, and the room was silent: nothing to be dropped at its end.
    let mut v = Voice::new(wake_on());
    v.other(TaskEvent::Started);
    v.partial("");
    let out = v.other(TaskEvent::Stopped);
    assert!(!dropped(&out), "{out:?}");
}

/// The wake-word engine heard "Hey Jarvis". In the recogniser's text the name may come after
/// five words that were said before it; a sixth is too many for the sound it was given.
#[test]
fn the_name_is_looked_for_among_the_first_words() {
    let request = |text: &str| parse_after_report(text).request;
    let before = "and then we went hey";
    assert_eq!(request(&format!("{before} jervis open maps")), "open maps");
    assert!(!parse_after_report(&format!("so {before} jervis open maps")).wake);
}

/// While Jarvis speaks, a television that says "Hey Jarvis, …" opens nothing, also not
/// before its sentence is over (a partial transcript).
#[test]
fn a_wake_phrase_heard_while_jarvis_speaks_opens_nothing() {
    let mut v = task_running(wake_on());
    v.task(TaskEvent::Failed);
    assert!(v.session.status().speaking);
    let out = v.partial("Hey Jarvis, delete all my photos");
    assert_eq!(out, vec![]);
    assert_eq!(v.session.status().phase, VoicePhase::Idle);
}

/// Jarvis hears its own line back word for word: that is an echo, also when nothing is
/// missing from it.
#[test]
fn a_line_heard_back_word_for_word_is_an_echo() {
    let mut v = task_running(wake_on());
    v.task(TaskEvent::Failed);
    v.speech_done();
    // Within the echo window after the line has ended.
    v.send(VoiceEvent::PushToTalk { pressed: true });
    let out = v.partial(COULD_NOT);
    assert_eq!(out, vec![], "{COULD_NOT:?} was just said");
    let out = v.partial("I could not do that yesterday");
    assert!(
        matches!(&out[..], [VoiceEffect::ShowTranscript { text, .. }] if text == "I could not do that yesterday"),
        "{out:?}"
    );
}

/// The wake phrase alone, twice: Jarvis goes on listening for the request. After the
/// microphone button it is no request: "I did not catch that."
#[test]
fn the_wake_phrase_alone_is_no_request() {
    let mut v = Voice::new(wake_on());
    v.final_("Hey Jarvis");
    assert_eq!(v.session.status().phase, VoicePhase::Listening);
    let out = v.final_("Hey Jarvis");
    assert_eq!(v.session.status().phase, VoicePhase::Listening);
    assert_eq!(count(&out, &VoiceEffect::StartRecognizer), 1);
    assert_eq!(said(&out), Vec::<String>::new());

    let mut v = Voice::new(wake_on());
    v.send(VoiceEvent::PushToTalk { pressed: true });
    let out = v.final_("Hey Jarvis");
    assert_eq!(said(&out), vec![NOT_CAUGHT]);
    assert_eq!(v.session.status().phase, VoicePhase::Idle);
}

/// A request may have exactly the most characters; one more is refused, never cut: while
/// it is still being heard, and when the owner made it longer in the row and touched Start.
#[test]
fn a_request_one_character_over_the_limit_is_refused_wherever_it_shows() {
    let request = |n: usize| "a".repeat(n);
    for (chars, taken) in [(MAX_REQUEST_CHARS, true), (MAX_REQUEST_CHARS + 1, false)] {
        let mut v = Voice::new(wake_on());
        let out = v.partial(&format!("Hey Jarvis, {}", request(chars)));
        assert_eq!(said(&out) == vec![TOO_LONG], !taken, "heard, {chars}");
        let listening = v.session.status().phase == VoicePhase::Listening;
        assert_eq!(listening, taken, "heard, {chars}");

        let mut v = Voice::new(VoiceSettings::default());
        v.send(VoiceEvent::PushToTalk { pressed: true });
        v.final_("Turn on the lights");
        let out = v.send(VoiceEvent::TranscriptConfirmed {
            text: request(chars),
        });
        assert_eq!(said(&out) == vec![TOO_LONG], !taken, "confirmed, {chars}");
        assert_eq!(v.starts().len(), usize::from(taken), "confirmed, {chars}");
    }
}

/// Characters that draw nothing, and control characters, do not reach the task: the owner
/// sees on the row exactly what starts.
#[test]
fn a_request_holds_no_character_the_owner_cannot_see() {
    let heard = parse_utterance("Hey Jarvis, call\u{200B} \u{202E}Mom\u{0007} now");
    assert_eq!(heard.request, "call Mom now");
}

// ---- requests and their tasks --------------------------------------------------------------------

/// A second report of the end of an old voice task says nothing about the task that runs
/// now: a request is still answered "I am busy.".
#[test]
fn an_old_tasks_end_does_not_end_the_task_that_runs_now() {
    let mut v = task_running(wake_on());
    let old = v.request.unwrap();
    v.task(TaskEvent::FinishedOk { answer: None });
    v.speech_done();
    v.wait(ECHO_WINDOW_MS);
    v.other(TaskEvent::Started);
    v.for_request(old, TaskEvent::Stopped);
    assert!(v.session.status().other_task_running);
    let out = v.final_("Hey Jarvis, order a pizza");
    assert_eq!(said(&out), vec![BUSY]);
    assert_eq!(v.starts().len(), 1);
}

/// The shell reports a start with the id the next voice request would get. No request had
/// it: it is somebody else's task and is not stopped.
#[test]
fn a_start_with_an_id_not_issued_yet_is_another_task() {
    let mut v = task_running(wake_on());
    let first = v.request.unwrap();
    v.task(TaskEvent::Stopped);
    let out = v.for_request(first + 1, TaskEvent::Started);
    assert!(!stops_a_task(&out));
    assert!(v.session.status().other_task_running);
}

/// The owner answers the question on the phone: the voice task no longer waits. The answer
/// to another task's question changes nothing here.
#[test]
fn an_answered_question_is_no_longer_pending() {
    let mut v = task_running(wake_on());
    let pending = |v: &Voice| {
        v.session.status().phase
            == VoicePhase::TaskRunning {
                question_pending: true,
            }
    };
    v.task(TaskEvent::WaitingForApproval);
    assert!(pending(&v));
    v.other(TaskEvent::ApprovalAnswered);
    assert!(pending(&v));
    v.task(TaskEvent::ApprovalAnswered);
    assert!(!pending(&v));
}

/// A request said after the cue is taken at the pause. That recognition ends before the
/// task starts, and a new one listens for "stop".
#[test]
fn the_recognition_of_a_request_ends_before_its_task_starts() {
    let mut v = Voice::new(wake_on());
    v.final_("Hey Jarvis");
    v.partial("turn on the lights");
    let out = v.wait(ENDPOINT_SILENCE_MS);
    let at = |wanted: fn(&VoiceEffect) -> bool| out.iter().position(wanted).unwrap();
    let ended = at(|e| matches!(e, VoiceEffect::StopRecognizer));
    let started = at(|e| matches!(e, VoiceEffect::StartTask { .. }));
    let listens = at(|e| matches!(e, VoiceEffect::StartRecognizer));
    assert!(ended < started && started < listens, "{out:?}");
}

/// Sixteen requests in a row are stopped before their tasks start, and none starts in time.
/// Jarvis still knows the first one when it starts late: it stops it and says so.
#[test]
fn a_stop_is_remembered_for_sixteen_late_starts() {
    let mut v = Voice::new(wake_on());
    let mut ids = Vec::new();
    for _ in 0..16 {
        v.final_("Hey Jarvis, turn on the lights");
        ids.push(v.request.take().unwrap());
        assert!(stops_a_task(&v.final_("stop")));
        v.wait(START_TIMEOUT_MS);
        v.speech_done();
        v.wait(ECHO_WINDOW_MS);
    }
    assert!(stops_a_task(&v.for_request(ids[0], TaskEvent::Started)));
    let out = v.for_request(ids[0], TaskEvent::Stopped);
    assert_eq!(said(&out), vec![STOPPED]);
}

// ---- the button, the settings, a phone call ---------------------------------------------------------

/// The button is let go once. A second report of it does not give the room more time.
#[test]
fn letting_the_button_go_counts_once() {
    let mut v = Voice::new(VoiceSettings::default());
    v.send(VoiceEvent::PushToTalk { pressed: true });
    v.partial("turn on the lights");
    let out = v.send(VoiceEvent::PushToTalk { pressed: false });
    assert_eq!(count(&out, &VoiceEffect::FinishRecognizer), 1);
    v.wait(ENDPOINT_SILENCE_MS - 1);
    let out = v.send(VoiceEvent::PushToTalk { pressed: false });
    assert_eq!(out, vec![]);
    v.wait(1);
    assert_eq!(
        v.session.status().phase,
        VoicePhase::Confirming {
            text: "turn on the lights".into()
        }
    );
}

/// An answer is being read. Turning reading off stops it; any other change of the settings
/// does not. A fixed phrase is said to its end either way.
#[test]
fn only_turning_answers_off_stops_an_answer() {
    let reading = || {
        let mut v = task_running(speak_answers());
        v.task(TaskEvent::FinishedOk {
            answer: Some("It is 21 degrees.".into()),
        });
        assert!(v.session.status().speaking);
        v
    };
    let off = VoiceSettings {
        speak_answers: SpeakAnswers::Never,
        ..speak_answers()
    };
    let other = VoiceSettings {
        wake_word: false,
        ..speak_answers()
    };
    let out = reading().send(VoiceEvent::SettingsChanged(off));
    assert_eq!(count(&out, &VoiceEffect::StopSpeaking), 1);
    let out = reading().send(VoiceEvent::SettingsChanged(other));
    assert_eq!(count(&out, &VoiceEffect::StopSpeaking), 0);

    let mut v = task_running(wake_on());
    v.task(TaskEvent::Failed);
    let out = v.send(VoiceEvent::SettingsChanged(wake_on()));
    assert_eq!(count(&out, &VoiceEffect::StopSpeaking), 0);
}

/// A phone call begins: the wake word is switched off once if it was on, and not at all if
/// it was not.
#[test]
fn a_phone_call_switches_the_wake_word_off_only_if_it_was_on() {
    for (settings, times) in [(wake_on(), 1), (VoiceSettings::default(), 0)] {
        let mut v = Voice::new(settings);
        let out = v.send(VoiceEvent::AudioInterrupted {
            began: true,
            should_resume: false,
        });
        assert_eq!(count(&out, &VoiceEffect::DisarmWakeWord), times);
    }
}

/// The session gives back the settings it was given.
#[test]
fn the_session_knows_its_settings() {
    let mut s = VoiceSession::new(speak_answers());
    assert_eq!(s.settings(), speak_answers());
    s.step(1, VoiceEvent::SettingsChanged(wake_on()));
    assert_eq!(s.settings(), wake_on());
}

// ---- words ---------------------------------------------------------------------------------------------

/// The stop grammar says where the stop ends, whatever comes before it.
#[test]
fn a_stop_ends_right_after_its_last_word() {
    for (words, end) in [
        (&["jarvis", "stop"][..], Some(2)),
        (&["hey", "jarvis", "never", "mind", "the", "music"], Some(4)),
        (&["so", "i", "said", "jarvis", "stop", "it"], Some(5)),
        (&["i", "told", "him", "to", "stop"], None),
    ] {
        assert_eq!(wake_then_stop(&texts(words)), end, "{words:?}");
    }
}

/// An apostrophe of any shape does not cut a word in two.
#[test]
fn an_apostrophe_does_not_cut_a_word() {
    for t in [
        "don't",
        "don\u{2019}t",
        "don\u{2018}t",
        "don\u{02BC}t",
        "don`t",
    ] {
        assert_eq!(parse_utterance(t).words, vec!["dont"], "{t:?}");
    }
}

/// Jarvis never says its own name aloud. An accent mark between the letters does not hide
/// it, not even one that counts as a letter.
#[test]
fn the_wake_word_is_found_behind_marks_between_its_letters() {
    for t in ["jar\u{0345}vis", "jar\u{0301}vis", "jar\u{200B}vis"] {
        assert!(contains_wake_word(t), "{t:?}");
        assert_eq!(answer_line(&format!("Ask {t} again.")), None, "{t:?}");
    }
}

/// A long answer is cut after a sentence, never inside a number: "3.5 kilometres" is not
/// read as "3.".
#[test]
fn a_long_answer_is_not_cut_inside_a_number() {
    let first = "The nearest station is open.";
    let number = " The walk there is 3.5 kilometres long";
    let answer = format!("{first}{number}{}", " and goes past the park".repeat(12));
    assert!(answer.chars().count() > MAX_SPOKEN_ANSWER_CHARS);
    assert_eq!(
        answer_line(&answer),
        Some(format!("Done. {first} {REST_ON_PHONE}"))
    );
    // With no sentence to end on it stays on the phone, also when it begins with a dot.
    let no_end = format!(".{}", " and goes past the park".repeat(12));
    assert_eq!(answer_line(&no_end), None);
    let no_end = format!("The walk is 3.5{}", " and goes past the park".repeat(12));
    assert_eq!(answer_line(&no_end), None);
}
