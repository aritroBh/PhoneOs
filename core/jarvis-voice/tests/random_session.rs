#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Random days in a room (a fixed-seed generator, so every run plays the same ones), with every
//! kind of recogniser: people speak to Jarvis and to each other, the owner taps, tasks start,
//! ask and end, calls and music come in, Jarvis is locked, covered and left, the recogniser
//! fails, once or for a while.
//!
//! What `property.rs` checks on random events, this checks on what was said: every word that
//! somebody says is said only once, so a request shows when each of its words was said, and by
//! whom.
//!
//! After every event:
//! - a task starts without a touch only from words that somebody (not the loudspeaker) said
//!   while a request could start something, after the wake phrase or the microphone button,
//!   and after everything that was cancelled, refused or discarded before; none of the words
//!   heard in between is missing;
//! - a task starts as the owner's own words only from a touch;
//! - the transcript row holds every word heard since the microphone button was tapped;
//! - an answer is read only by its setting, and never while locked, covered or left;
//! - while the owner tries the wake word it is reported, and what is said does nothing else, then
//!   or later;
//! - nothing listens while locked, left (without the owner's setting) or in a call, or without
//!   a reason; the audio session is active exactly while something listens or speaks.
//!
//! And whenever it should be so: "Jarvis, stop!" ends the task that runs, and "Hey Jarvis, …"
//! starts its request.

mod common;

use std::collections::HashSet;

use common::phone::{
    Phone, Recognizer, Sound, LATE_FINALS, NO_SPEECH, RECOGNIZERS, RESULT_MS, WORD_MS,
};
use common::wake_on;
use jarvis_proto::TaskOrigin;
use jarvis_voice::{
    parse_utterance, AppScene, CueKind, SpeakAnswers, TaskEvent, UtteranceKind, VoiceEffect,
    VoiceEvent, VoicePhase, VoiceSettings,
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

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// True once in `n` times.
    fn once_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[usize::try_from(self.below(items.len() as u64)).unwrap()].clone()
    }
}

/// Every answer carries this word.
const MARKER: &str = "zebra";

/// What was reached, over all days: a check that is never reached proves nothing.
#[derive(Debug, Default)]
struct Reached {
    started_by_voice: usize,
    started_by_touch: usize,
    rows: usize,
    answers_read: usize,
    stops: usize,
    requests_in_peace: usize,
    tried: usize,
}

struct Day {
    p: Phone,
    rng: Rng,
    used: HashSet<String>,
    reached: Reached,
}

/// The words of `text`, without case and punctuation.
fn plain(text: &str) -> Vec<String> {
    parse_utterance(text).words
}

/// The words people said that something heard, from `from` on.
fn heard(p: &Phone, from: u64) -> Vec<&Sound> {
    p.sounds
        .iter()
        .filter(|s| s.person && s.ear.is_some() && s.began >= from)
        .collect()
}

/// `text` holds the words of `said` in order, but for those whose result had not come yet. (A
/// word said twice with a pause between looks like a recogniser that repeats itself.)
fn holds_all(p: &Phone, text: &[String], said: &[&Sound]) -> bool {
    let mut words: Vec<(String, u64)> = said
        .iter()
        .flat_map(|s| plain(&s.word).into_iter().map(|w| (w, s.ended)))
        .collect();
    let mut text = text.to_vec();
    if !words.iter().map(|(w, _)| w).eq(&text) {
        words.dedup_by(|b, a| b.0 == a.0);
        text.dedup();
    }
    words.len() >= text.len()
        && words.iter().zip(&text).all(|((w, _), t)| w == t)
        && words[text.len()..]
            .iter()
            .all(|(_, ended)| ended + RESULT_MS >= p.now)
}

/// The rules, checked after every event.
fn check(p: &Phone, event: &VoiceEvent, before: usize) {
    let status = p.session.status();
    let hears = matches!(
        event,
        VoiceEvent::WakeDetected { .. }
            | VoiceEvent::PartialTranscript { .. }
            | VoiceEvent::FinalTranscript { .. }
    );
    if status.trying && hears {
        for (_, effect) in &p.log[before..] {
            let fine = matches!(
                effect,
                VoiceEffect::WakeWordHeard { .. }
                    | VoiceEffect::ArmWakeWord
                    | VoiceEffect::DisarmWakeWord
                    | VoiceEffect::ListeningWorks
            );
            assert!(fine, "{event:?} in a trial: {effect:?}");
        }
    }
    for (at, (_, effect)) in p.log.iter().enumerate().skip(before) {
        match effect {
            VoiceEffect::StartTask { text, origin, .. } => match origin {
                TaskOrigin::Phone => assert!(
                    matches!(event, VoiceEvent::TranscriptConfirmed { .. }),
                    "{event:?} started a task as the owner's own words"
                ),
                _ => check_voice_start(p, text, at),
            },
            VoiceEffect::Speak { text, kind, .. } => {
                assert_eq!(text.contains(MARKER), *kind == UtteranceKind::Answer);
                if *kind == UtteranceKind::Answer {
                    assert_eq!(p.settings.speak_answers, SpeakAnswers::WhenUnlocked);
                    assert!(
                        !p.locked && p.scene == AppScene::Active,
                        "an answer is read"
                    );
                }
            }
            _ => {}
        }
    }
    let reads = p.reads_an_answer();
    assert!(
        !(reads && (p.locked || p.scene != AppScene::Active || p.in_a_call)),
        "an answer goes on"
    );
    // The microphone.
    let away = p.scene == AppScene::Background
        && !(p.settings.wake_word && p.settings.listen_in_background);
    if p.locked || away || p.in_a_call {
        assert!(!p.listens(), "listens while locked, left or in a call");
    }
    if p.listens() {
        let reason = p.settings.wake_word
            || status.phase == VoicePhase::Listening
            || status.phase == VoicePhase::Starting
            || matches!(status.phase, VoicePhase::TaskRunning { .. });
        assert!(reason, "listens in {:?} for no reason", status.phase);
    }
    // (With the setting it is kept while Jarvis will listen again by itself.)
    let kept = p.listens_behind() && p.audio_active && !(p.locked || p.in_a_call);
    assert!(
        kept || p.audio_active == (p.listens() || p.speaks()),
        "the audio session: listens {}, speaks {}",
        p.listens(),
        p.speaks()
    );
    // The orange dot: the microphone runs for somebody who listens, or until the next try.
    assert!(
        !p.mic || p.listens() || kept,
        "the microphone is on for nobody"
    );
    assert!(
        !(p.mic && status.needs_owner),
        "the microphone is on, and Jarvis says that it does not listen"
    );
    assert!(
        !p.listens() || p.mic,
        "Jarvis says that it listens, and the microphone is off"
    );
    // The row.
    if let VoicePhase::Confirming { text } = &status.phase {
        let row = p.row.as_ref().expect("a row while a transcript waits");
        assert!(row.waits && row.text == *text, "{row:?}");
        if let Some((from, true)) = p.exchange {
            let mut said = heard(p, from);
            // The wake phrase before it is no part of a request.
            let all: Vec<String> = said.iter().map(|s| s.word.clone()).collect();
            let skipped =
                plain(&all.join(" ")).len() - parse_utterance(&all.join(" ")).request_words.len();
            said.drain(..skipped);
            assert!(
                holds_all(p, &plain(text), &said),
                "the row holds {text:?}, said was {all:?}"
            );
        }
    } else {
        assert!(
            !p.row.as_ref().is_some_and(|r| r.waits),
            "a row without Start"
        );
    }
}

/// A task was started without a touch (the effect at `at` in the log).
fn check_voice_start(p: &Phone, text: &str, at: usize) {
    let request = plain(text);
    // Its words are the latest that were heard, up to its last one.
    let all = heard(p, 0);
    let last = all
        .iter()
        .rposition(|s| plain(&s.word).last() == request.last())
        .unwrap_or_else(|| panic!("nobody said the end of {text:?}"));
    let first = (last + 1)
        .checked_sub(request.len())
        .unwrap_or_else(|| panic!("nobody said {text:?}"));
    let (from, to) = (all[first].began, all[last].ended);
    assert!(
        holds_all(p, &request, &all[first..]),
        "{text:?} is not what was said"
    );
    let listened = p.exchange.filter(|(_, ptt)| *ptt);
    if let Some((opened, _)) = listened {
        // Dictated: all of it, since the tap on the microphone button.
        assert!(
            from >= opened
                && all[..first]
                    .iter()
                    .filter(|s| s.began >= opened)
                    .all(|s| ["hey", "ok", "jarvis"].contains(&plain(&s.word)[0].as_str())),
            "{text:?} is not what was said since {opened}"
        );
        assert!(!p.is_shut(), "{text:?} could not start now");
    } else {
        let before = first.checked_sub(1).map(|n| plain(&all[n].word));
        assert_eq!(
            before,
            Some(vec!["jarvis".to_owned()]),
            "{text:?} was not said to Jarvis"
        );
        // At no time while a request could start nothing (a word is heard when its result
        // comes).
        for (n, (since, barred)) in p.barred.iter().enumerate() {
            let until = p.barred.get(n + 1).map_or(u64::MAX, |(at, _)| *at);
            assert!(
                !barred
                    || *since >= to + RESULT_MS
                    || until <= from + WORD_MS + RESULT_MS,
                "{text:?} was said ({from} to {to}) while it could start nothing ({since} to {until})"
            );
        }
    }
    // Nor before anything was cancelled, refused or discarded.
    let discarded = p.log[..at].iter().rfind(|(_, e)| {
        matches!(
            e,
            VoiceEffect::ClearTranscript
                | VoiceEffect::StopTask
                | VoiceEffect::StartTask { .. }
                | VoiceEffect::PlayCue(CueKind::Ended)
                | VoiceEffect::Speak { .. }
        )
    });
    if let Some((when, effect)) = discarded {
        assert!(
            from >= *when,
            "{text:?} was said before {effect:?} at {when}"
        );
    }
}

impl Day {
    /// Words nobody has said before.
    fn new_words(&mut self, n: u64) -> Vec<String> {
        let mut out = Vec::new();
        for _ in 0..n {
            let word = loop {
                let mut word = String::new();
                for _ in 0..2 + self.rng.below(2) {
                    word.push(self.rng.pick(&[
                        'b', 'd', 'f', 'g', 'k', 'l', 'm', 'n', 'p', 'r', 's', 't', 'v', 'z',
                    ]));
                    word.push(self.rng.pick(&['a', 'e', 'i', 'o', 'u']));
                }
                word.push(
                    self.rng
                        .pick(&['b', 'd', 'k', 'l', 'm', 'n', 'p', 'r', 's', 't']),
                );
                // (Words with a number in them are written in digits in the end. A word like
                // one before but for a letter would be taken for its correction.)
                let new = !self.used.iter().any(|w| differ_in_a_letter(w, &word));
                if new && !word.contains("five") && self.used.insert(word.clone()) {
                    break word;
                }
            };
            out.push(word);
        }
        out
    }

    /// A pause that somebody makes while speaking, or between two things.
    fn a_moment(&mut self) {
        let ms = match self.rng.below(8) {
            0..=3 => 50 * self.rng.below(10),
            4..=6 => 500 + 50 * self.rng.below(50),
            _ => 3_000 + 50 * self.rng.below(160),
        };
        self.p.pause(ms);
    }

    /// Somebody says new words, now and then with pauses between them.
    fn talk(&mut self, n: u64) -> Vec<String> {
        let words = self.new_words(n);
        for word in &words {
            if self.rng.once_in(5) {
                self.a_moment();
            }
            self.p.say(word);
        }
        words
    }

    fn settings(&mut self) -> VoiceSettings {
        VoiceSettings {
            wake_word: !self.rng.once_in(6),
            speak_answers: self
                .rng
                .pick(&[SpeakAnswers::Never, SpeakAnswers::WhenUnlocked]),
            confirm_push_to_talk: !self.rng.once_in(3),
            listen_in_background: self.rng.once_in(2),
        }
    }

    fn task_goes_on(&mut self) {
        let answer = format!(
            "The {MARKER} is at the zoo and eats {}.",
            self.new_words(3).join(" ")
        );
        let event = match self.rng.below(8) {
            0 | 1 => TaskEvent::WaitingForApproval,
            2 => TaskEvent::ApprovalAnswered,
            3 => TaskEvent::Failed,
            4 => TaskEvent::Stopped,
            5 => TaskEvent::FinishedOk { answer: None },
            _ => TaskEvent::FinishedOk {
                answer: Some(answer),
            },
        };
        self.p.task_reports(event);
    }

    /// Jarvis is in front, and nothing is in the way of a request.
    fn at_peace(&self) -> bool {
        self.p.settings.wake_word
            && !self.p.requests_are_barred()
            && self.p.phase() == VoicePhase::Idle
            && !self.p.speaks()
            && !self.p.start_hangs
            && self.p.refuses.is_none()
            // (The owner's song goes on: iOS refused the audio session when Jarvis came back.)
            && !self.p.music
    }

    /// "Hey Jarvis, …" after some quiet starts its request.
    fn asks_in_peace(&mut self) {
        self.p.pause(6_000);
        if !self.at_peace() {
            return;
        }
        let n = 2 + self.rng.below(3);
        let words = self.new_words(n).join(" ");
        self.p.say(&format!("Hey Jarvis, {words}"));
        self.p.pause(2_500);
        let last = self.p.started().pop();
        let expected = (words.as_str(), TaskOrigin::Voice);
        assert_eq!(
            last.as_ref().map(|(t, o)| (t.trim_end_matches('.'), *o)),
            Some(expected),
            "Hey Jarvis was not heard"
        );
        self.reached.requests_in_peace += 1;
    }

    /// "Jarvis, stop!" while a task runs ends it, whoever started it and whatever was said
    /// before.
    fn says_jarvis_stop(&mut self) {
        let runs = self.p.task_runs();
        let from = self.p.now;
        self.p.say(
            self.rng
                .pick(&["Jarvis, stop!", "Hey Jarvis, stop!", "Jarvis, cancel!"]),
        );
        let to = self.p.now;
        if self.rng.once_in(3) {
            self.talk(1);
        }
        self.p.pause(2_500);
        let ears: HashSet<Option<u64>> = self
            .p
            .sounds
            .iter()
            .filter(|s| s.person && s.began >= from && s.ended <= to)
            .map(|s| s.ear)
            .collect();
        // One recognition heard all of it (one that began or ended in the middle of it has
        // not).
        let whole = ears.len() == 1 && !ears.contains(&None);
        if runs && whole {
            assert!(!self.p.task_runs(), "Jarvis, stop was not heard");
            self.reached.stops += 1;
        }
    }

    /// "Try it" in Control, "Hey Jarvis", other words, and mostly Done.
    fn tries_the_wake_word(&mut self) {
        self.p.tries(true);
        self.p.pause(2_000);
        let (from, before) = (self.p.now, self.p.heard_in_trials().len());
        self.p.say("Hey Jarvis");
        self.p.pause(500);
        let ears: HashSet<Option<u64>> = self
            .p
            .sounds
            .iter()
            .filter(|s| s.person && s.began >= from)
            .map(|s| s.ear)
            .collect();
        // One recognition heard all of it, and was still there to report it.
        let whole = ears.len() == 1 && !ears.contains(&None);
        let stayed = !self
            .p
            .log
            .iter()
            .any(|(at, e)| *at >= from && *e == VoiceEffect::ArmWakeWord);
        if self.p.session.status().trying && whole && stayed {
            assert_eq!(
                self.p.heard_in_trials().len(),
                before + 1,
                "the phrase in a trial"
            );
            self.reached.tried += 1;
        }
        let n = self.rng.below(4);
        self.talk(n);
        if !self.rng.once_in(4) {
            self.p.tries(false);
        }
    }

    /// iOS does not always say that a call is over, and sometimes says it too early.
    fn call_ends(&mut self) {
        match self.rng.below(5) {
            0 => self.p.in_a_call = false,
            1 => {
                self.p.refused_until = self.p.now + 50 * self.rng.below(60);
                self.p.call_ends(true);
            }
            n => self.p.call_ends(n < 4),
        }
    }

    fn something_happens(&mut self) {
        match self.rng.below(40) {
            0..=6 => {
                // A request. (The keyword engine is made for "Hey Jarvis". It gives no words, so
                // with a bare name before it in the sound nobody could tell which one it heard.)
                let name = if self.p.has_engine() {
                    "Hey Jarvis,"
                } else {
                    "Jarvis,"
                };
                self.p.say(
                    self.rng
                        .pick(&["Hey Jarvis,", name, "OK Jarvis", "Hey Jarvis"]),
                );
                if self.rng.once_in(3) {
                    self.a_moment();
                }
                let n = 1 + self.rng.below(5);
                self.talk(n);
            }
            7..=11 => {
                // Talk in the room.
                let n = 1 + self.rng.below(8);
                self.talk(n);
            }
            12 => self.p.say(
                self.rng
                    .pick(&["Yes.", "Yes, do it.", "No.", "Approve it."]),
            ),
            13 => self.p.say(
                self.rng
                    .pick(&["Stop!", "Stop, stop!", "Never mind.", "Cancel."]),
            ),
            14..=16 => self.says_jarvis_stop(),
            17..=21 => {
                // The microphone button, and mostly the second tap too.
                self.p.tap_microphone();
                let n = self.rng.below(7);
                self.talk(n);
                if !self.rng.once_in(6) {
                    if self.rng.once_in(2) {
                        self.a_moment();
                    }
                    if self.p.phase() == VoicePhase::Listening {
                        self.p.tap_microphone();
                    }
                }
            }
            22 => self.p.tap_microphone(),
            23..=25 => {
                if self.p.row.as_ref().is_some_and(|r| r.waits) {
                    if self.rng.once_in(4) {
                        self.p.tap_discard();
                    } else {
                        self.p.tap_start();
                    }
                }
            }
            26 | 27 => {
                if !self.p.task_runs() && self.p.phase() != VoicePhase::Starting {
                    self.p.types_a_task();
                }
            }
            28..=31 => {
                if self.p.task_runs() {
                    self.task_goes_on();
                }
            }
            32 => {
                let scene =
                    self.rng
                        .pick(&[AppScene::Active, AppScene::Inactive, AppScene::Background]);
                self.p.scene(scene);
            }
            33 => {
                let locked = self.rng.once_in(2);
                self.p.lock(locked);
            }
            34 => {
                if self.p.in_a_call {
                    self.call_ends();
                } else if self.rng.once_in(4) {
                    self.p.music_begins();
                } else {
                    self.p.call_begins();
                }
            }
            35 => {
                if self.p.listens() {
                    self.p.listening_fails();
                }
                self.p.fails = self.rng.pick(&[
                    None,
                    None,
                    Some((200, "The recogniser is not available.")),
                    Some((6_000, NO_SPEECH)),
                ]);
            }
            36 => {
                let settings = self.settings();
                self.p.change_settings(settings);
            }
            37 if self.p.mic && self.rng.once_in(4) => {
                self.p.microphone_is_lost();
                assert!(self.p.session.status().needs_owner || !self.p.settings.wake_word);
            }
            37 if self.rng.once_in(2) => self.tries_the_wake_word(),
            37 => self.p.send(VoiceEvent::RouteChanged),
            38 => {
                self.p.refuses = self.rng.pick(&[
                    None,
                    None,
                    Some(TaskEvent::StartRefused { busy: true }),
                    Some(TaskEvent::StartRefused { busy: false }),
                    Some(TaskEvent::NotReady),
                ]);
                self.p.start_hangs = self.rng.once_in(4);
            }
            _ => {
                // The owner takes the phone up again.
                self.p.lock(false);
                if self.p.in_a_call {
                    self.call_ends();
                }
                self.p.fails = None;
                self.p.scene(AppScene::Active);
                self.p.refuses = None;
                self.p.start_hangs = false;
                if self.p.phase() == VoicePhase::Idle && !self.p.task_runs() {
                    self.asks_in_peace();
                }
            }
        }
    }
}

fn a_day(kind: Recognizer, seed: u64, reached: &mut Reached) {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (seed + 1).wrapping_mul(0x2545_F491_4F6C_DD1D));
    let mut p = Phone::new(kind, wake_on());
    p.loudspeaker = rng.once_in(3);
    p.late_final = rng.pick(&LATE_FINALS);
    p.writes_out = rng.once_in(2);
    p.watch = Some(check);
    let mut day = Day {
        p,
        rng,
        used: HashSet::new(),
        reached: std::mem::take(reached),
    };
    let settings = day.settings();
    day.p.change_settings(settings);
    for _ in 0..80 {
        day.something_happens();
        day.a_moment();
    }
    for (_, effect) in &day.p.log {
        match effect {
            VoiceEffect::StartTask { origin, .. } if *origin == TaskOrigin::Voice => {
                day.reached.started_by_voice += 1;
            }
            VoiceEffect::StartTask { .. } => day.reached.started_by_touch += 1,
            VoiceEffect::ShowTranscript {
                needs_confirm: true,
                ..
            } => day.reached.rows += 1,
            VoiceEffect::Speak { kind, .. } if *kind == UtteranceKind::Answer => {
                day.reached.answers_read += 1;
            }
            _ => {}
        }
    }
    *reached = std::mem::take(&mut day.reached);
}

#[test]
fn random_days_keep_every_rule() {
    let mut reached = Reached::default();
    let number = |name: &str, usual: u64| {
        std::env::var(name).map_or(usual, |n| n.parse().expect("a number of days"))
    };
    let days = number("JARVIS_VOICE_DAYS", 200);
    let first = number("JARVIS_VOICE_FIRST_DAY", 0);
    let mut failed = Vec::new();
    for seed in first..first + days {
        for kind in RECOGNIZERS {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                a_day(kind, seed, &mut reached);
            }));
            if ok.is_err() {
                failed.push((seed, kind));
            }
        }
    }
    eprintln!("{reached:?}");
    assert!(failed.is_empty(), "failed: {failed:?}");
    let r = &reached;
    let each_day = |n: usize| n as u64 / days;
    assert!(
        each_day(r.started_by_voice) >= 4
            && each_day(r.started_by_touch) >= 1
            && each_day(r.rows) >= 4
            && each_day(r.stops) >= 3
            && each_day(r.requests_in_peace) >= 1
            && r.tried > 0
            && r.answers_read as u64 * 5 >= days,
        "too little happened: {reached:?}"
    );
}

fn differ_in_a_letter(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).filter(|(a, b)| a != b).count() == 1
}
