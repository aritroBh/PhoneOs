//! A phone in a room, for tests of [`VoiceSession`]: people speak, a recogniser of one of four
//! kinds reports what it hears, the synthesiser speaks, tasks start and stop, and time passes.
//!
//! A test says what happens ("the owner says …", "two seconds pass", "the owner taps the
//! microphone button"), never what a recogniser reports: that is what differs between the
//! kinds, and no behaviour of the session may depend on one of them.
//!
//! What stands between the session and the room works as in `VoiceService` (JarvisKit): one
//! inbox, effects carried out in order, a tick every 200 ms, and an id for every recognition
//! and every arming, by which late results of an earlier one are dropped.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};

use jarvis_proto::TaskOrigin;
use jarvis_voice::{
    AppScene, TaskEvent, VoiceEffect, VoiceEvent, VoicePhase, VoiceSession, VoiceSettings,
};

/// How what listens reports what it hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recognizer {
    /// Its text starts from empty after a pause of one second. Its final result holds only
    /// what was said after the last pause.
    StartsOver,
    /// Its text holds everything heard since it was started.
    KeepsEverything,
    /// As published for Apple's on-device recogniser: 1.9 s after the last word it sends the
    /// whole utterance once more, then its text starts from empty.
    ClosingRepeat,
    /// An engine of its own listens for the wake phrase and gives no text at all. The
    /// recogniser that is then started (a `ClosingRepeat`) is given the sound from the end of
    /// the phrase on, or from before the phrase on when the engine is not sure.
    KeywordEngine {
        /// The engine can be believed alone.
        sure: bool,
    },
}

pub const RECOGNIZERS: [Recognizer; 5] = [
    Recognizer::StartsOver,
    Recognizer::KeepsEverything,
    Recognizer::ClosingRepeat,
    Recognizer::KeywordEngine { sure: true },
    Recognizer::KeywordEngine { sure: false },
];

/// What a recogniser that starts over reports when its sound ends long after the last word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateFinal {
    /// A final result without words.
    Empty,
    /// The last utterance once more.
    Repeat,
    /// An error ("No speech detected").
    Failure,
    /// Nothing at all.
    Nothing,
}

pub const LATE_FINALS: [LateFinal; 4] = [
    LateFinal::Empty,
    LateFinal::Repeat,
    LateFinal::Failure,
    LateFinal::Nothing,
];

/// The simulation's step.
const STEP_MS: u64 = 50;
/// `VoiceService`'s timer.
const TICK_MS: u64 = 200;
/// One spoken word.
pub const WORD_MS: u64 = 300;
/// From a word's end to the result that holds it.
const RESULT_MS: u64 = 150;
/// From the end of the sound to the final result.
const FINAL_MS: u64 = 300;
/// Starting the microphone: a word that began before it runs is lost.
const START_MS: u64 = 100;
/// After a phrase the keyword engine is not sure of the recogniser hears from this long before
/// its end on (`KeywordWakeWord.lead`), when it is asked for within a second
/// (`KeywordWakeWord.fresh`).
const LEAD_MS: u64 = 1_600;
const FRESH_MS: u64 = 1_000;
/// From `StopTask` to the task's end.
const TASK_STOPS_MS: u64 = 200;

/// One recognition, or one arming of the wake word.
#[derive(Debug, Clone)]
struct Ear {
    id: u64,
    /// Words that began before are not heard.
    from_ms: u64,
    /// The words of its text now, as written.
    text: Vec<String>,
    last_word_ms: u64,
    /// The utterance in `text` is over: the next word starts the text over.
    closed: bool,
    /// When its final result is due (its sound has ended).
    final_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Wake,
    Recognizer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum What {
    Detected,
    Partial(String),
    Final(String),
    Failed(String),
}

/// A result on its way to the session.
#[derive(Debug, Clone)]
struct Report {
    due_ms: u64,
    source: Source,
    id: u64,
    what: What,
}

/// A line the synthesiser says.
#[derive(Debug, Clone)]
struct Line {
    id: u64,
    words: VecDeque<String>,
    /// When the word at the front of `words` ends.
    word_ends_ms: u64,
}

/// The task the shell runs.
#[derive(Debug, Clone)]
struct Task {
    /// The voice request it was started for.
    request: Option<u64>,
    ends_ms: Option<u64>,
}

/// The transcript row on Ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    /// It has a Start button.
    pub waits: bool,
}

pub struct Phone {
    pub kind: Recognizer,
    pub session: VoiceSession,
    pub now: u64,
    /// Every effect with its time.
    pub log: Vec<(u64, VoiceEffect)>,
    pub row: Option<Row>,
    /// The microphone hears what the loudspeaker says (no headphones).
    pub loudspeaker: bool,
    /// What a recogniser that starts over reports when its sound ends after a pause.
    pub late_final: LateFinal,
    /// The shell does not report the start of a task (it hangs).
    pub start_hangs: bool,
    /// The audio session is active.
    pub audio_active: bool,
    inbox: VecDeque<VoiceEvent>,
    next_id: u64,
    wake: Option<Ear>,
    recognizer: Option<Ear>,
    reports: Vec<Report>,
    /// Every word that sounded: when it began, as written.
    sounds: Vec<(u64, String)>,
    /// When the keyword engine last heard the wake phrase (its end).
    phrase_ended: Option<u64>,
    lines: VecDeque<Line>,
    task: Option<Task>,
    story: String,
}

impl Phone {
    pub fn new(kind: Recognizer, settings: VoiceSettings) -> Self {
        let mut p = Self {
            kind,
            session: VoiceSession::new(settings),
            now: 1_000,
            log: Vec::new(),
            row: None,
            loudspeaker: false,
            late_final: LateFinal::Empty,
            start_hangs: false,
            audio_active: false,
            inbox: VecDeque::new(),
            next_id: 1,
            wake: None,
            recognizer: None,
            reports: Vec::new(),
            sounds: Vec::new(),
            phrase_ended: None,
            lines: VecDeque::new(),
            task: None,
            story: String::new(),
        };
        p.send(VoiceEvent::Tick);
        // The microphone runs before anybody speaks.
        p.pause(500);
        p
    }

    // ---- the room ---------------------------------------------------------------------------

    /// Somebody says `text`, word after word. It ends with its last word.
    pub fn say(&mut self, text: &str) {
        self.tell(&format!("\"{text}\""));
        for word in text.split_whitespace() {
            self.pause(WORD_MS);
            self.sound(word, self.now - WORD_MS);
        }
    }

    /// Nobody speaks for `ms` (Jarvis itself may).
    pub fn pause(&mut self, ms: u64) {
        assert!(ms.is_multiple_of(STEP_MS), "time passes in steps");
        let end = self.now + ms;
        while self.now < end {
            self.now += STEP_MS;
            self.passes();
        }
    }

    // ---- the owner's hands --------------------------------------------------------------------

    /// The microphone button on Ask: "Speak a task", and while Jarvis listens "Stop
    /// listening".
    pub fn tap_microphone(&mut self) {
        let pressed = self.session.status().phase != VoicePhase::Listening;
        self.send(VoiceEvent::PushToTalk { pressed });
    }

    /// Start on the row, with its text.
    pub fn tap_start(&mut self) {
        let text = self.row.clone().expect("a row").text;
        self.send(VoiceEvent::TranscriptConfirmed { text });
    }

    /// The owner starts a task without voice (Ask, a workflow, a paired device).
    pub fn types_a_task(&mut self) {
        assert!(self.task.is_none(), "one task at a time");
        self.task = Some(Task {
            request: None,
            ends_ms: None,
        });
        self.send(VoiceEvent::Task(TaskEvent::Started));
    }

    pub fn scene(&mut self, scene: AppScene) {
        self.send(VoiceEvent::SceneChanged { scene });
    }

    // ---- the task ----------------------------------------------------------------------------

    pub fn task_runs(&self) -> bool {
        self.task.is_some()
    }

    /// The task that runs reports `event` (an end ends it).
    pub fn task_reports(&mut self, event: TaskEvent) {
        let task = self.task.clone().expect("a task that runs");
        if matches!(
            event,
            TaskEvent::FinishedOk { .. } | TaskEvent::Failed | TaskEvent::Stopped
        ) {
            self.task = None;
        }
        self.send(match task.request {
            Some(request) => VoiceEvent::RequestTask { request, event },
            None => VoiceEvent::Task(event),
        });
    }

    /// The task ends well, with an answer.
    pub fn task_answers(&mut self, answer: &str) {
        self.task_reports(TaskEvent::FinishedOk {
            answer: Some(answer.to_owned()),
        });
    }

    // ---- what came of it ------------------------------------------------------------------------

    /// The tasks voice started, in order.
    pub fn started(&self) -> Vec<(String, TaskOrigin)> {
        self.log
            .iter()
            .filter_map(|(_, e)| match e {
                VoiceEffect::StartTask { text, origin, .. } => Some((text.clone(), *origin)),
                _ => None,
            })
            .collect()
    }

    /// The texts of the tasks voice started without a touch; panics when one was a touch's.
    pub fn started_by_voice(&self) -> Vec<String> {
        self.started()
            .into_iter()
            .map(|(text, origin)| {
                assert_eq!(origin, TaskOrigin::Voice);
                text
            })
            .collect()
    }

    pub fn count(&self, wanted: &VoiceEffect) -> usize {
        self.log.iter().filter(|(_, e)| e == wanted).count()
    }

    /// How often voice asked for the task to be stopped.
    pub fn stops(&self) -> usize {
        self.count(&VoiceEffect::StopTask)
    }

    pub fn said(&self) -> Vec<String> {
        self.log
            .iter()
            .filter_map(|(_, e)| match e {
                VoiceEffect::Speak { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn phase(&self) -> VoicePhase {
        self.session.status().phase
    }

    /// Something listens.
    pub fn listens(&self) -> bool {
        self.wake.is_some() || self.recognizer.is_some()
    }

    pub fn speaks(&self) -> bool {
        !self.lines.is_empty()
    }

    // ---- the shell -------------------------------------------------------------------------------

    /// Puts `event` into the inbox and works it off.
    pub fn send(&mut self, event: VoiceEvent) {
        self.inbox.push_back(event);
        while let Some(event) = self.inbox.pop_front() {
            let quiet_tick = event == VoiceEvent::Tick;
            let effects = self.session.step(self.now, event.clone());
            if !quiet_tick || !effects.is_empty() {
                self.tell(&format!("{event:?} -> {effects:?}"));
            }
            for effect in effects {
                self.carry_out(&effect);
                self.log.push((self.now, effect));
            }
            // The row lives as long as its exchange.
            let phase = self.phase();
            if !matches!(phase, VoicePhase::Confirming { .. })
                && (phase == VoicePhase::Idle || self.row.as_ref().is_some_and(|r| r.waits))
            {
                self.row = None;
            }
        }
    }

    fn carry_out(&mut self, effect: &VoiceEffect) {
        match effect {
            VoiceEffect::ArmWakeWord => {
                assert!(!self.listens(), "two things listen at once");
                self.wake = Some(self.ear(self.now + START_MS));
            }
            VoiceEffect::DisarmWakeWord => self.wake = None,
            VoiceEffect::StartRecognizer => {
                assert!(self.wake.is_none(), "two things listen at once");
                self.start_recognizer();
            }
            VoiceEffect::FinishRecognizer => {
                let due = self.now + FINAL_MS;
                if let Some(ear) = &mut self.recognizer {
                    ear.final_ms.get_or_insert(due);
                }
            }
            VoiceEffect::StopRecognizer => self.recognizer = None,
            VoiceEffect::PlayCue(_) => {}
            VoiceEffect::Speak {
                utterance_id, text, ..
            } => {
                let after = self.lines.back().map_or(self.now, |l| {
                    l.word_ends_ms + WORD_MS * (l.words.len() as u64 - 1)
                });
                self.lines.push_back(Line {
                    id: *utterance_id,
                    words: text.split_whitespace().map(str::to_owned).collect(),
                    word_ends_ms: after + WORD_MS,
                });
            }
            VoiceEffect::StopSpeaking => {
                // The synthesiser reports the end of what it was stopped at, too.
                for line in std::mem::take(&mut self.lines) {
                    self.inbox.push_back(VoiceEvent::SpeechFinished {
                        utterance_id: line.id,
                    });
                }
            }
            VoiceEffect::ShowTranscript {
                text,
                needs_confirm,
                ..
            } => {
                self.row = Some(Row {
                    text: text.clone(),
                    waits: *needs_confirm,
                });
            }
            VoiceEffect::ClearTranscript => self.row = None,
            VoiceEffect::StartTask { request, .. } => {
                let request = *request;
                if self.start_hangs {
                    return;
                }
                let event = if self.task.is_some() {
                    TaskEvent::StartRefused { busy: true }
                } else {
                    self.task = Some(Task {
                        request: Some(request),
                        ends_ms: None,
                    });
                    TaskEvent::Started
                };
                self.inbox
                    .push_back(VoiceEvent::RequestTask { request, event });
            }
            VoiceEffect::StopTask => {
                let ends = self.now + TASK_STOPS_MS;
                if let Some(task) = &mut self.task {
                    task.ends_ms.get_or_insert(ends);
                }
            }
            VoiceEffect::ActivateAudioSession => self.audio_active = true,
            VoiceEffect::DeactivateAudioSession => self.audio_active = false,
        }
    }

    fn ear(&mut self, from_ms: u64) -> Ear {
        let id = self.next_id;
        self.next_id += 1;
        Ear {
            id,
            from_ms,
            text: Vec::new(),
            last_word_ms: from_ms,
            closed: false,
            final_ms: None,
        }
    }

    fn start_recognizer(&mut self) {
        let phrase = self.phrase_ended.take();
        let sure = self.kind == Recognizer::KeywordEngine { sure: true };
        let from =
            phrase
                .filter(|at| self.now - at <= FRESH_MS)
                .map(|at| if sure { at } else { at - LEAD_MS });
        let ear = self.ear(from.unwrap_or(self.now + START_MS));
        self.recognizer = Some(ear);
        let Some(from) = from else { return };
        // The sound since then, at once.
        let missed: Vec<_> = self
            .sounds
            .iter()
            .filter(|(began, _)| *began >= from)
            .cloned()
            .collect();
        for (_, word) in missed {
            self.recognizer_hears(&word);
        }
    }

    // ---- what listens --------------------------------------------------------------------------------

    /// The kind of the recogniser that gives text.
    fn text_kind(&self) -> Recognizer {
        match self.kind {
            Recognizer::KeywordEngine { .. } => Recognizer::ClosingRepeat,
            kind => kind,
        }
    }

    /// The pause after which the text starts over.
    fn starts_over_after(&self) -> Option<u64> {
        match self.text_kind() {
            Recognizer::StartsOver => Some(1_000),
            Recognizer::KeepsEverything => None,
            Recognizer::ClosingRepeat | Recognizer::KeywordEngine { .. } => Some(1_900),
        }
    }

    /// A word sounded, from `began` until now.
    fn sound(&mut self, word: &str, began: u64) {
        self.sounds.push((began, word.to_owned()));
        if self.wake.as_ref().is_some_and(|e| began >= e.from_ms) {
            if matches!(self.kind, Recognizer::KeywordEngine { .. }) {
                self.engine_hears();
            } else {
                self.wake_word_hears(word);
            }
        }
        if self
            .recognizer
            .as_ref()
            .is_some_and(|e| began >= e.from_ms && e.final_ms.is_none())
        {
            self.recognizer_hears(word);
        }
    }

    /// The keyword engine: "Jarvis", with or without the word before it. (The real one is made
    /// for "Hey Jarvis"; the name alone may wake it too.)
    fn engine_hears(&mut self) {
        let name = |word: &str| {
            word.chars()
                .filter(char::is_ascii_alphabetic)
                .collect::<String>()
                .eq_ignore_ascii_case("jarvis")
        };
        if !self.sounds.last().is_some_and(|(_, word)| name(word)) {
            return;
        }
        self.phrase_ended = Some(self.now);
        let id = self.wake.as_ref().unwrap().id;
        self.report(RESULT_MS, Source::Wake, id, What::Detected);
    }

    fn wake_word_hears(&mut self, word: &str) {
        let over = self.starts_over_after();
        let now = self.now;
        let ear = self.wake.as_mut().unwrap();
        let (id, text) = (ear.id, ear.hears(word, now, over));
        self.report(RESULT_MS, Source::Wake, id, What::Partial(text));
    }

    fn recognizer_hears(&mut self, word: &str) {
        let over = self.starts_over_after();
        let now = self.now;
        let ear = self.recognizer.as_mut().unwrap();
        let (id, text) = (ear.id, ear.hears(word, now, over));
        self.report(RESULT_MS, Source::Recognizer, id, What::Partial(text));
    }

    fn report(&mut self, after: u64, source: Source, id: u64, what: What) {
        self.reports.push(Report {
            due_ms: self.now + after,
            source,
            id,
            what,
        });
    }

    // ---- time -------------------------------------------------------------------------------------------

    /// What `now` brings.
    fn passes(&mut self) {
        self.lines_go_on();
        self.utterances_close();
        self.recognition_ends();
        while let Some(at) = self.reports.iter().position(|r| r.due_ms <= self.now) {
            let report = self.reports.remove(at);
            self.deliver(report);
        }
        if self
            .task
            .as_ref()
            .and_then(|t| t.ends_ms)
            .is_some_and(|at| at <= self.now)
        {
            self.task_reports(TaskEvent::Stopped);
        }
        if self.now.is_multiple_of(TICK_MS) {
            self.send(VoiceEvent::Tick);
        }
    }

    fn lines_go_on(&mut self) {
        while let Some(line) = self.lines.front_mut() {
            if line.word_ends_ms > self.now {
                return;
            }
            let began = line.word_ends_ms - WORD_MS;
            line.word_ends_ms += WORD_MS;
            let word = line.words.pop_front();
            let ended = line.words.is_empty().then_some(line.id);
            if let (Some(word), true) = (word, self.loudspeaker) {
                self.sound(&word, began);
            }
            if let Some(utterance_id) = ended {
                self.lines.pop_front();
                self.send(VoiceEvent::SpeechFinished { utterance_id });
            }
        }
    }

    /// Recognisers that start over: the pause has lasted long enough.
    fn utterances_close(&mut self) {
        let Some(over) = self.starts_over_after() else {
            return;
        };
        let repeats = self.text_kind() == Recognizer::ClosingRepeat;
        let now = self.now;
        let mut closing = Vec::new();
        for (source, ear) in [
            (Source::Wake, &mut self.wake),
            (Source::Recognizer, &mut self.recognizer),
        ] {
            let Some(ear) = ear else { continue };
            if !ear.text.is_empty() && !ear.closed && now - ear.last_word_ms >= over {
                ear.closed = true;
                if repeats {
                    closing.push((source, ear.id, ear.text.join(" ")));
                }
            }
        }
        for (source, id, text) in closing {
            self.report(0, source, id, What::Partial(text));
        }
    }

    fn recognition_ends(&mut self) {
        let due = |e: &Ear| e.final_ms.is_some_and(|at| at <= self.now);
        if !self.recognizer.as_ref().is_some_and(due) {
            return;
        }
        let ear = self.recognizer.as_mut().unwrap();
        ear.final_ms = Some(u64::MAX);
        let (id, text) = (ear.id, ear.text.join(" "));
        let late = ear.closed || text.is_empty();
        let what = match self.late_final {
            _ if !late => What::Final(text),
            LateFinal::Empty => What::Final(String::new()),
            LateFinal::Repeat => What::Final(text),
            LateFinal::Failure => What::Failed("No speech detected".into()),
            LateFinal::Nothing => return,
        };
        self.report(0, Source::Recognizer, id, what);
    }

    /// What `VoiceService` does with a port's result: one of an earlier recognition or arming
    /// is dropped by its id.
    fn deliver(&mut self, report: Report) {
        let current = match report.source {
            Source::Wake => &mut self.wake,
            Source::Recognizer => &mut self.recognizer,
        };
        if current.as_ref().map(|e| e.id) != Some(report.id) {
            self.tell(&format!("(late, dropped: {:?})", report.what));
            return;
        }
        let ends = match report.what {
            What::Failed(_) => true,
            // The wake word goes on after a final.
            What::Final(_) => report.source == Source::Recognizer,
            What::Detected | What::Partial(_) => false,
        };
        if ends {
            *current = None;
        }
        let sure = self.kind == Recognizer::KeywordEngine { sure: true };
        self.send(match report.what {
            What::Detected => VoiceEvent::WakeDetected { sure },
            What::Partial(text) => VoiceEvent::PartialTranscript { text },
            What::Final(text) => VoiceEvent::FinalTranscript { text },
            What::Failed(reason) => VoiceEvent::RecognizerFailed { reason },
        });
    }

    /// What listens now fails (the engine stopped, the input changed).
    pub fn listening_fails(&mut self) {
        let (source, id) = match (&self.wake, &self.recognizer) {
            (Some(e), _) => (Source::Wake, e.id),
            (None, Some(e)) => (Source::Recognizer, e.id),
            (None, None) => panic!("nothing listens"),
        };
        self.deliver(Report {
            due_ms: self.now,
            source,
            id,
            what: What::Failed("The audio input changed.".into()),
        });
    }

    fn tell(&mut self, line: &str) {
        let _ = writeln!(self.story, "{:>7} {line}", self.now);
    }
}

impl Ear {
    /// Takes `word`; returns the text it now has.
    fn hears(&mut self, word: &str, now: u64, starts_over_after: Option<u64>) -> String {
        let began = now.saturating_sub(WORD_MS);
        let paused =
            starts_over_after.is_some_and(|over| began.saturating_sub(self.last_word_ms) >= over);
        if self.closed || (paused && !self.text.is_empty()) {
            self.text.clear();
            self.closed = false;
        }
        self.text.push(word.to_owned());
        self.last_word_ms = now;
        self.text.join(" ")
    }
}

impl Drop for Phone {
    /// A test that fails shows what happened.
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("---- {:?} ----\n{}", self.kind, self.story);
        }
    }
}

/// Runs `scenario` with a phone of each kind and says at the end which kinds failed.
pub fn with_every_recognizer(settings: VoiceSettings, scenario: impl Fn(&mut Phone)) {
    let failed: Vec<Recognizer> = RECOGNIZERS
        .into_iter()
        .filter(|kind| {
            catch_unwind(AssertUnwindSafe(|| {
                scenario(&mut Phone::new(*kind, settings));
            }))
            .is_err()
        })
        .collect();
    assert!(failed.is_empty(), "failed with {failed:?}");
}
