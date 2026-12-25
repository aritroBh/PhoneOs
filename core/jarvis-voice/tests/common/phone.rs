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
    AppScene, CueKind, TaskEvent, UtteranceKind, VoiceEffect, VoiceEvent, VoicePhase, VoiceSession,
    VoiceSettings, ECHO_WINDOW_MS, SPEAKING_TAIL_MS,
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

/// What a recogniser says that gives up in a quiet room.
pub const NO_SPEECH: &str = "No speech detected";

/// The simulation's step.
const STEP_MS: u64 = 50;
/// `VoiceService`'s timer.
const TICK_MS: u64 = 200;
/// One spoken word.
pub const WORD_MS: u64 = 300;
/// From a word's end to the result that holds it.
pub const RESULT_MS: u64 = 150;
/// From the end of the sound to the final result.
const FINAL_MS: u64 = 300;
/// Starting the microphone: a word that began before it runs is lost.
const START_MS: u64 = 100;
/// The recogniser started for a phrase the keyword engine is not sure of hears from this long
/// before the phrase's end on (`KeywordWakeWord.lead`); for one it is sure of, from its end on.
const LEAD_MS: u64 = 1_600;
/// From `StopTask` to the task's end.
const TASK_STOPS_MS: u64 = 200;

/// One recognition, or one arming of the wake word.
#[derive(Debug, Clone)]
struct Ear {
    id: u64,
    /// The one it goes on for: a recogniser that was given the sound of the keyword engine is
    /// one with it (else its own id).
    of: u64,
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
    /// The wake phrase, which began then.
    Detected(u64),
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
    kind: UtteranceKind,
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

/// A word that sounded.
#[derive(Debug, Clone)]
pub struct Sound {
    pub began: u64,
    pub ended: u64,
    pub word: String,
    /// Said by a person, not by the loudspeaker.
    pub person: bool,
    /// Which recognition or arming heard it (a recognition started for a phrase of the keyword
    /// engine counts as that arming). Nothing when its result was dropped.
    pub ear: Option<u64>,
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
    /// Words of the loudspeaker that the recogniser makes others of (nothing: it misses them).
    pub mishears: &'static [(&'static str, &'static str)],
    /// What a recogniser that starts over reports when its sound ends after a pause.
    pub late_final: LateFinal,
    /// Closing repeats and finals are written out: numbers in digits, a full stop at the end.
    pub writes_out: bool,
    /// The shell does not report the start of a task (it hangs).
    pub start_hangs: bool,
    /// The shell answers a start with this and starts nothing.
    pub refuses: Option<TaskEvent>,
    /// The audio session is active.
    pub audio_active: bool,
    /// The microphone's hardware runs: iOS shows the orange dot.
    pub mic: bool,
    /// How often it was switched on.
    pub mic_opens: usize,
    /// iOS lets it start again behind another app once: something had taken it there, and that
    /// is over. (Never otherwise.)
    mic_may_come_back: bool,
    pub locked: bool,
    pub scene: AppScene,
    /// A call has the audio session: nothing else gets it.
    pub in_a_call: bool,
    /// iOS has reported an interruption and not its end.
    told: bool,
    /// iOS refuses the audio session until then (a call has just ended, says iOS too early).
    pub refused_until: u64,
    /// Another app plays sound; Jarvis's audio session stops it.
    pub music: bool,
    /// What listens fails this long after it was started, with this reason; [`NO_SPEECH`]
    /// only when it has heard nothing until then.
    pub fails: Option<(u64, &'static str)>,
    /// The reason shown why Jarvis does not listen.
    pub problem: Option<String>,
    pub settings: VoiceSettings,
    /// Every word that sounded.
    pub sounds: Vec<Sound>,
    /// Since when a spoken request could start something, or could not.
    pub barred: Vec<(u64, bool)>,
    /// Called after every event that was worked off, with the number of effects in `log`
    /// before it.
    pub watch: Option<fn(&Phone, &VoiceEvent, usize)>,
    /// The exchange that listens for a request: since when, and whether the microphone button
    /// opened it.
    pub exchange: Option<(u64, bool)>,
    /// When the last read answer ended.
    answer_ended: Option<u64>,
    /// When the last line ended.
    line_ended: Option<u64>,
    /// When the owner's last trial of the wake word ended (while it goes on: now).
    tried: Option<u64>,
    inbox: VecDeque<VoiceEvent>,
    next_id: u64,
    wake: Option<Ear>,
    recognizer: Option<Ear>,
    reports: Vec<Report>,
    /// The keyword engine (this arming of it) has just heard the wake phrase: a recognition
    /// started for it is given the sound from then on.
    woken: Option<(u64, u64)>,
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
            mishears: &[],
            late_final: LateFinal::Empty,
            writes_out: false,
            start_hangs: false,
            refuses: None,
            audio_active: false,
            mic: false,
            mic_opens: 0,
            mic_may_come_back: false,
            locked: false,
            scene: AppScene::Active,
            in_a_call: false,
            told: false,
            refused_until: 0,
            music: false,
            fails: None,
            problem: None,
            settings,
            sounds: Vec::new(),
            barred: vec![(0, false)],
            watch: None,
            exchange: None,
            answer_ended: None,
            line_ended: None,
            tried: None,
            inbox: VecDeque::new(),
            next_id: 1,
            wake: None,
            recognizer: None,
            reports: Vec::new(),
            woken: None,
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
            self.sound(word, self.now - WORD_MS, true);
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

    /// The row dismissed.
    pub fn tap_discard(&mut self) {
        self.send(VoiceEvent::TranscriptDiscarded);
    }

    /// "Try it" in Control, or Done.
    pub fn tries(&mut self, on: bool) {
        self.send(VoiceEvent::TryWakeWord { on });
    }

    pub fn scene(&mut self, scene: AppScene) {
        self.scene = scene;
        self.send(VoiceEvent::SceneChanged { scene });
    }

    pub fn lock(&mut self, locked: bool) {
        self.locked = locked;
        self.mic_may_come_back &= !locked;
        self.send(VoiceEvent::LockChanged { locked });
    }

    /// Another app begins to play sound: iOS takes the audio session.
    pub fn music_begins(&mut self) {
        self.music = true;
        self.session_is_taken();
    }

    /// A call is answered: iOS takes the audio session.
    pub fn call_begins(&mut self) {
        self.in_a_call = true;
        self.session_is_taken();
    }

    fn session_is_taken(&mut self) {
        // (iOS reports it to an app whose session is active.)
        if !self.audio_active {
            return;
        }
        self.told = true;
        self.audio_active = false;
        self.mic_may_come_back |= self.mic;
        self.mic = false;
        self.send(VoiceEvent::AudioInterrupted {
            began: true,
            should_resume: false,
        });
    }

    /// The microphone's hardware stops by itself and does not start again: the shell finds out
    /// (iOS reports nothing).
    pub fn microphone_is_lost(&mut self) {
        self.mic = false;
        self.send(VoiceEvent::MicrophoneLost);
    }

    /// It is over, and iOS says so.
    pub fn call_ends(&mut self, should_resume: bool) {
        self.in_a_call = false;
        // (Only of an interruption that it has reported.)
        if std::mem::take(&mut self.told) {
            self.send(VoiceEvent::AudioInterrupted {
                began: false,
                should_resume,
            });
        }
    }

    pub fn change_settings(&mut self, settings: VoiceSettings) {
        self.settings = settings;
        self.send(VoiceEvent::SettingsChanged(settings));
    }

    /// Words said now may start nothing later: Jarvis is shut or speaks, the owner tries the wake
    /// word, or a task runs (and no request was being listened for when it began).
    pub fn requests_are_barred(&self) -> bool {
        let phase = self.phase();
        let task = self.task.is_some() && phase != VoicePhase::Listening;
        let speaks = self.speaks()
            || self
                .line_ended
                .is_some_and(|at| self.now - at < SPEAKING_TAIL_MS);
        let tries = self
            .tried
            .is_some_and(|at| self.now - at < SPEAKING_TAIL_MS);
        self.is_shut() || task || speaks || tries || phase == VoicePhase::Starting
    }

    /// Jarvis is locked, covered or away, a call is on, or an answer is read or still echoes.
    pub fn is_shut(&self) -> bool {
        let front = match self.scene {
            AppScene::Active => true,
            AppScene::Inactive => false,
            AppScene::Background => self.settings.wake_word && self.settings.listen_in_background,
        };
        let answer = self.lines.iter().any(|l| l.kind == UtteranceKind::Answer)
            || self
                .answer_ended
                .is_some_and(|at| self.now - at < ECHO_WINDOW_MS);
        !front || self.locked || self.in_a_call || answer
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

    /// How the wake phrase was heard while the owner tried it: clearly or not, in order.
    pub fn heard_in_trials(&self) -> Vec<bool> {
        self.log
            .iter()
            .filter_map(|(_, e)| match e {
                VoiceEffect::WakeWordHeard { sure } => Some(*sure),
                _ => None,
            })
            .collect()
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

    pub fn reads_an_answer(&self) -> bool {
        self.lines.iter().any(|l| l.kind == UtteranceKind::Answer)
    }

    // ---- the shell -------------------------------------------------------------------------------

    /// Puts `event` into the inbox and works it off.
    pub fn send(&mut self, event: VoiceEvent) {
        self.inbox.push_back(event);
        while let Some(event) = self.inbox.pop_front() {
            let quiet_tick = event == VoiceEvent::Tick;
            let before = self.log.len();
            let listened = self.phase() == VoicePhase::Listening;
            let effects = self.session.step(self.now, event.clone());
            if !quiet_tick || !effects.is_empty() {
                self.tell(&format!("{event:?} -> {effects:?}"));
            }
            let mut refused = false;
            for effect in effects {
                let had = refused;
                let begins = matches!(
                    effect,
                    VoiceEffect::ArmWakeWord
                        | VoiceEffect::StartRecognizer
                        | VoiceEffect::PlayCue(CueKind::Listening)
                        | VoiceEffect::Speak { .. }
                );
                match &effect {
                    VoiceEffect::ActivateAudioSession => refused = !self.takes_session(),
                    VoiceEffect::RetryAudioSession => {
                        refused = self.music || !self.takes_session();
                    }
                    // Without the audio session nothing listens and nothing is said.
                    _ if refused && begins => {}
                    _ => self.carry_out(&effect),
                }
                if refused && !had {
                    self.inbox.push_back(VoiceEvent::AudioRefused);
                }
                self.log.push((self.now, effect));
            }
            // Nobody listens: the microphone goes off, unless the session wants it kept.
            if !self.listens() && !self.session.status().keeps_microphone {
                self.mic = false;
            }
            // The row lives as long as its exchange.
            let phase = self.phase();
            if !matches!(phase, VoicePhase::Confirming { .. })
                && (phase == VoicePhase::Idle || self.row.as_ref().is_some_and(|r| r.waits))
            {
                self.row = None;
            }
            if self.session.status().trying {
                self.tried = Some(self.now);
            }
            if let Some(watch) = self.watch {
                watch(self, &event, before);
            }
            let barred = self.requests_are_barred();
            if self.barred.last().unwrap().1 != barred {
                self.barred.push((self.now, barred));
            }
            if phase != VoicePhase::Listening {
                self.exchange = None;
            } else if !listened {
                let ptt = matches!(event, VoiceEvent::PushToTalk { .. });
                self.exchange = Some((self.now, ptt));
            }
        }
    }

    /// iOS gives Jarvis the audio session, or refuses it.
    fn takes_session(&mut self) -> bool {
        self.audio_active = !self.in_a_call && self.now >= self.refused_until;
        if self.audio_active {
            self.music = false;
        }
        self.audio_active
    }

    fn carry_out(&mut self, effect: &VoiceEffect) {
        match effect {
            VoiceEffect::ArmWakeWord => {
                assert!(!self.listens(), "two things listen at once");
                self.opens_the_microphone();
                self.wake = Some(self.ear(self.now + START_MS));
                self.may_fail(Source::Wake);
            }
            VoiceEffect::DisarmWakeWord => self.wake = None,
            VoiceEffect::StartRecognizer => {
                assert!(self.wake.is_none(), "two things listen at once");
                self.opens_the_microphone();
                self.start_recognizer();
                self.may_fail(Source::Recognizer);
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
                utterance_id,
                text,
                kind,
            } => {
                let after = self.lines.back().map_or(self.now, |l| {
                    l.word_ends_ms + WORD_MS * (l.words.len() as u64 - 1)
                });
                self.lines.push_back(Line {
                    id: *utterance_id,
                    kind: *kind,
                    words: text.split_whitespace().map(str::to_owned).collect(),
                    word_ends_ms: after + WORD_MS,
                });
            }
            VoiceEffect::StopSpeaking => {
                // The synthesiser reports the end of what it was stopped at, too.
                for line in std::mem::take(&mut self.lines) {
                    self.line_ended = Some(self.now);
                    if line.kind == UtteranceKind::Answer {
                        self.answer_ended = Some(self.now);
                    }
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
                } else if let Some(refusal) = &self.refuses {
                    refusal.clone()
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
            VoiceEffect::ActivateAudioSession | VoiceEffect::RetryAudioSession => {}
            VoiceEffect::DeactivateAudioSession => {
                self.audio_active = false;
                self.mic = false;
                self.mic_may_come_back = false;
            }
            VoiceEffect::ListeningFailed { reason } => self.problem = Some(reason.clone()),
            VoiceEffect::ListeningWorks => self.problem = None,
            VoiceEffect::WakeWordHeard { .. } => {}
        }
    }

    /// Something starts to listen: the microphone runs already, or is switched on. Behind another
    /// app iOS refuses that, so nobody may ask for it there.
    fn opens_the_microphone(&mut self) {
        if self.mic {
            return;
        }
        assert!(
            self.scene != AppScene::Background || self.mic_may_come_back,
            "iOS opens no microphone behind another app"
        );
        assert!(!self.locked, "the microphone is opened on a locked phone");
        self.mic_may_come_back = false;
        self.mic = true;
        self.mic_opens += 1;
    }

    /// The owner lets Jarvis listen while other apps are used.
    pub fn listens_behind(&self) -> bool {
        self.settings.wake_word && self.settings.listen_in_background
    }

    /// What was just started will fail.
    fn may_fail(&mut self, source: Source) {
        if let Some((after, reason)) = self.fails {
            let id = self.next_id - 1;
            self.report(after, source, id, What::Failed(reason.into()));
        }
    }

    fn ear(&mut self, from_ms: u64) -> Ear {
        let id = self.next_id;
        self.next_id += 1;
        Ear {
            id,
            of: id,
            from_ms,
            text: Vec::new(),
            last_word_ms: from_ms,
            closed: false,
            final_ms: None,
        }
    }

    fn start_recognizer(&mut self) {
        let Some((of, from)) = self.woken.take() else {
            self.recognizer = Some(self.ear(self.now + START_MS));
            return;
        };
        let ear = self.ear(from);
        self.recognizer = Some(Ear { of, ..ear });
        // The sound since then, at once.
        let missed: Vec<String> = self
            .sounds
            .iter()
            .filter(|s| s.began >= from)
            .map(|s| s.word.clone())
            .collect();
        for word in missed {
            self.recognizer_hears(&word);
        }
    }

    // ---- what listens --------------------------------------------------------------------------------

    /// An engine without text listens for the wake phrase.
    pub fn has_engine(&self) -> bool {
        matches!(self.kind, Recognizer::KeywordEngine { .. })
    }

    /// The kind of the recogniser that gives text.
    fn text_kind(&self) -> Recognizer {
        match self.kind {
            Recognizer::KeywordEngine { .. } => Recognizer::ClosingRepeat,
            kind => kind,
        }
    }

    /// The text of a closing repeat or a final.
    fn written(writes_out: bool, words: &[String]) -> String {
        let text = words.join(" ");
        if !writes_out || text.is_empty() {
            return text;
        }
        let digits = [
            (" seven thirty", " 7:30"),
            (" five", " 5"),
            (" fifty percent", " 50%"),
        ];
        let text = digits
            .iter()
            .fold(text, |text, (said, written)| text.replace(said, written));
        format!("{text}.")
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
    fn sound(&mut self, word: &str, began: u64, person: bool) {
        let ear = self
            .wake
            .as_ref()
            .or(self.recognizer.as_ref().filter(|e| e.final_ms.is_none()))
            .filter(|e| began >= e.from_ms)
            .map(|e| e.of);
        self.sounds.push(Sound {
            began,
            ended: self.now,
            word: word.to_owned(),
            person,
            ear,
        });
        if self.wake.as_ref().is_some_and(|e| began >= e.from_ms) {
            if self.has_engine() {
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
        if !self.sounds.last().is_some_and(|s| name(&s.word)) {
            return;
        }
        // (Never from before the arming: `MicrophoneRoute` keeps its sound only.)
        let armed = self.wake.as_ref().unwrap();
        let from = if self.kind == (Recognizer::KeywordEngine { sure: true }) {
            self.now
        } else {
            (self.now - LEAD_MS).max(armed.from_ms)
        };
        let id = armed.id;
        self.report(RESULT_MS, Source::Wake, id, What::Detected(from));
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
            let (kind, ended) = (line.kind, line.words.is_empty().then_some(line.id));
            if let (Some(word), true) = (word, self.loudspeaker) {
                let said = word.trim_matches(|c: char| !c.is_alphanumeric());
                let heard = self.mishears.iter().find(|(as_said, _)| *as_said == said);
                match heard {
                    Some((_, "")) => {}
                    Some((_, heard)) => self.sound(heard, began, false),
                    None => self.sound(&word, began, false),
                }
            }
            if let Some(utterance_id) = ended {
                self.line_ended = Some(self.now);
                if kind == UtteranceKind::Answer {
                    self.answer_ended = Some(self.now);
                }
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
                    closing.push((source, ear.id, Self::written(self.writes_out, &ear.text)));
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
        let (id, text) = (ear.id, Self::written(self.writes_out, &ear.text));
        let late = ear.closed || text.is_empty();
        let what = match self.late_final {
            _ if !late => What::Final(text),
            LateFinal::Empty => What::Final(String::new()),
            LateFinal::Repeat => What::Final(text),
            LateFinal::Failure => What::Failed(NO_SPEECH.into()),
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
            if matches!(report.what, What::Partial(_)) {
                for sound in &mut self.sounds {
                    if sound.ended + RESULT_MS == self.now {
                        sound.ear = None;
                    }
                }
            }
            return;
        }
        if matches!(&report.what, What::Failed(reason) if reason == NO_SPEECH)
            && current
                .as_ref()
                .is_some_and(|e| e.final_ms.is_none() && !e.text.is_empty())
        {
            return;
        }
        let ends = match report.what {
            What::Failed(_) => true,
            // The wake word goes on after a final.
            What::Final(_) => report.source == Source::Recognizer,
            What::Detected(_) | What::Partial(_) => false,
        };
        if ends {
            *current = None;
        }
        if let What::Detected(from) = &report.what {
            self.woken = Some((report.id, *from));
        }
        let sure = self.kind == Recognizer::KeywordEngine { sure: true };
        self.send(match report.what {
            What::Detected(_) => VoiceEvent::WakeDetected { sure },
            What::Partial(text) => VoiceEvent::PartialTranscript { text },
            What::Final(text) => VoiceEvent::FinalTranscript { text },
            What::Failed(reason) => VoiceEvent::RecognizerFailed { reason },
        });
        self.woken = None;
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
