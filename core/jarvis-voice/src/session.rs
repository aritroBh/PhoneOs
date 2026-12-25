//! [`VoiceSession`]: the voice state machine.
//!
//! ```text
//!            wake phrase (alone) / push to talk
//!   Idle ───────────────────────────────────────────────▶ Listening
//!    ▲  ◀── no speech, too long, not caught, stop, busy ──┘   │ final transcript, or
//!    │                                                        │ the endpoint over the
//!    │        "Hey Jarvis, <request>" (one final)             │ last partial
//!    │  ─────────────────────────────────────────┐            ▼
//!    │                          push to talk ─▶ Confirming ── Start (touch) ─┐
//!    │                                          (transcript row)             │
//!    │                                                  hands-free ──────────┤
//!    │                                                                       ▼
//!    │◀──────────── refused / start timeout ───────────────────────────── Starting
//!    │                                                       Started(its request id)
//!    │◀──── finished / failed / stopped ──────────────────────────────── TaskRunning
//! ```
//!
//! From Starting a refusal or the timeout leads back to Confirming when the start was a touch
//! on Start: the text is the owner's.
//!
//! Speaking overlays every phase: while an utterance is in flight, and for
//! [`SPEAKING_TAIL_MS`] after the last one ended, transcripts are ignored except the stop
//! words; while a model-written answer is read and for [`ECHO_WINDOW_MS`] after it ended,
//! heard text can only stop. Who listens is part of the state too: the wake word
//! (`Mic::Wake`, armed only in Idle, or in a Listening exchange that it opened), the
//! recogniser (`Mic::Recognizer`, one utterance at a time, restarted for barge-in while the
//! voice-started task runs, and in Idle for a moment after a report of the wake-word engine,
//! to find the phrase or the stop words in the same sound), or nothing. The audio session is
//! active exactly while something listens or speaks; with the owner's setting for other apps
//! also in between, because iOS lets a microphone go on behind another app and never lets it be
//! opened there ([`VoiceSession::may_go_on`]).
//!
//! Every `StartTask` carries a fresh request id; only a `Started` reported with that id
//! ([`VoiceEvent::RequestTask`]) is the voice task. Any other start is a task started
//! elsewhere, and a late start of an earlier request (after the start timeout) is stopped.

use jarvis_proto::TaskOrigin;

use crate::echo::{not_own, stops_besides_own, without_own};
use crate::parse::{
    clean_request, contained_in, contains_wake_word, ends_with_wake_phrase, first_wake_phrase,
    holds_stop, only_stop_words, parse_after_report, parse_reported, parse_utterance, stop_follows,
    wake_phrase_said_again, wake_then_stop, word_list, Utterance, BEFORE_NAME,
    MAX_TRANSCRIPT_CHARS,
};
use crate::phrases::{
    answer_line, clean_spoken, APPROVAL_ON_PHONE, BUSY, COULD_NOT, DONE, DONE_ANSWER_ON_PHONE,
    DONE_IN_PART, NOT_CAUGHT, NOT_LISTENING, NOT_READY, ON_IT, STOPPED, TOO_LONG,
};
use crate::stream::Stream;
use crate::types::{
    AppScene, CueKind, SpeakAnswers, TaskEvent, UtteranceKind, VoiceEffect, VoiceEvent, VoicePhase,
    VoiceSettings, VoiceStatus,
};

/// Listening with no speech at all for this long ends the exchange ("I did not catch
/// that."). Also how long the stop words are listened for after the wake-word engine heard
/// the wake phrase while a task runs or Jarvis speaks.
pub const LISTEN_NO_SPEECH_MS: u64 = 8_000;
/// After a report of the wake-word engine the recogniser has this long to find the wake phrase
/// in the sound too; without it nothing opens and the engine listens again. An assumption, not
/// measured on a phone: on-device recognition gives its first words in about a second, and
/// needs longer when it has not run for a while.
pub const PHRASE_CHECK_MS: u64 = 4_000;
/// Silence after the last partial transcript for this long ends the utterance: the last
/// partial is taken as the request (marked `endpointed`). Push to talk: measured from the
/// release. Outside Listening (barge-in while the voice task starts and runs, the wake
/// word's stream while another task runs) the same endpoint applies to the stop words only.
pub const ENDPOINT_SILENCE_MS: u64 = 1_500;
/// An utterance (from its first partial, or from the press for push to talk) longer than
/// this is refused ("That was too long."), never cut.
pub const MAX_UTTERANCE_MS: u64 = 20_000;
/// A request longer than this many characters is refused ("That was too long."), never
/// cut.
pub const MAX_REQUEST_CHARS: usize = 300;
/// After Jarvis stops speaking, transcripts are still ignored (except the stop words) for
/// this long: the room's echo of its own voice.
pub const SPEAKING_TAIL_MS: u64 = 400;
/// A transcript contained in a line Jarvis finished saying less than this long ago is
/// ignored (its own voice, heard late). While an answer (model-written text) is read and
/// for this long after it ended, heard text can only stop: no task starts and no listening
/// exchange opens, whatever the words.
pub const ECHO_WINDOW_MS: u64 = 5_000;
/// An utterance with no `SpeechFinished` after this long counts as finished (a lost
/// callback must not mute the microphone for good).
pub const MAX_SPEAKING_MS: u64 = 60_000;
/// No `Started`/`StartRefused`/`NotReady` for the request this long after `StartTask`: the start
/// counts as failed ("I could not do that.", once); a later start of that request is
/// stopped.
pub const START_TIMEOUT_MS: u64 = 10_000;
/// When the wake word or the barge-in recogniser failed soon after it was started
/// ([`FAILED_START_MS`]), it is started again no sooner than this (and again after every
/// failure, for as long as it is wanted; but see [`MAX_FAILED_STARTS`]).
pub const WAKE_RETRY_MS: u64 = 5_000;
/// What fails sooner than this after it was started, with nothing heard, may not be able to
/// listen at all (a permission is missing, Siri and Dictation are switched off). What fails
/// later has listened ("No speech detected" in a quiet room) and is started again at once.
pub const FAILED_START_MS: u64 = 3_000;
/// So many failed starts in a row, and the wake word is not armed again before the owner does
/// something: every try takes the audio session from other apps.
pub const MAX_FAILED_STARTS: u32 = 3;
/// After the audio session was taken (a call, Siri, an alarm) or refused, it is asked for again
/// by itself after these times, each counted from the one before: 1, 3, 7, 12 and 20 seconds
/// after it was lost. The end of an interruption is not always reported, and sometimes too
/// early. Only while Jarvis is in front and something would listen.
pub const SESSION_RETRY_MS: [u64; 5] = [1_000, 2_000, 4_000, 5_000, 8_000];
/// "Try it" ends by itself when the wake phrase was not heard for this long.
pub const TRIAL_MS: u64 = 30_000;

/// Requests remembered as "a stop was heard while it was starting" after their start
/// timed out (so their late start says "Stopped."): the most recent ones.
const MAX_REMEMBERED_STOPS: usize = 16;

/// Who listens now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mic {
    Off,
    Wake,
    Recognizer,
}

/// An open listening exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listen {
    /// Push to talk (else hands-free).
    ptt: bool,
    /// Push to talk: the button is still held.
    pressed: bool,
    /// When listening for this request began.
    since_ms: u64,
    /// When the first speech of the request was heard.
    speech_ms: Option<u64>,
    /// What was heard of the request so far.
    last_partial: Option<String>,
    /// When its words last changed.
    heard_ms: u64,
    /// Push to talk: when the button was released.
    released_ms: Option<u64>,
    /// The "listening" sound was played for it.
    cued: bool,
    /// The transcript holds the wake phrase too, in whatever spelling: the wake-word engine was
    /// not sure, and the recogniser had to find it.
    holds_phrase: bool,
    /// The words it had until a pause that came before any request.
    phrase: Vec<String>,
}

/// The recogniser hears on after the wake-word engine has just heard the wake phrase.
#[derive(Debug, Clone, Copy)]
struct Check {
    since_ms: u64,
    /// There was something to stop (a task started elsewhere, a line being said): only the
    /// stop words are read, and nothing opens.
    stops_only: bool,
    /// The sound holds the wake phrase again: the engine was not sure of it.
    holds_phrase: bool,
}

impl Listen {
    fn new(ptt: bool, now: u64) -> Self {
        Self {
            ptt,
            pressed: ptt,
            since_ms: now,
            speech_ms: None,
            last_partial: None,
            heard_ms: now,
            released_ms: None,
            cued: false,
            holds_phrase: false,
            phrase: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Idle,
    Listening(Listen),
    Confirming {
        text: String,
    },
    /// `row`: the text the owner touched Start for. It is on the row again when the start is
    /// refused or never answers.
    Starting {
        since_ms: u64,
        request: u64,
        row: Option<String>,
    },
    TaskRunning {
        question: bool,
        request: u64,
    },
}

/// A transcript that waits for the owner's touch on Start while something else goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    text: String,
    /// It is on the phone now, not what is said meanwhile.
    shown: bool,
}

/// A line being said.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InFlight {
    id: u64,
    words: Vec<String>,
    kind: UtteranceKind,
    started_ms: u64,
}

/// A late start of an earlier voice request, being stopped (never adopted).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Late {
    request: u64,
    /// A stop was heard while it was starting: "Stopped." when it has.
    say_stopped: bool,
}

/// An utterance in a stop context made only of stop and wake phrases, waiting for the
/// endpoint (its words unchanged for [`ENDPOINT_SILENCE_MS`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingStop {
    /// Its words (compared as words: "Stop" and "Stop." are one).
    words: Vec<String>,
    /// A wake phrase comes right before a stop phrase in what is not read yet.
    wake: bool,
    since_ms: u64,
}

/// The voice state machine. Create one per app run; feed it every [`VoiceEvent`] with the
/// shell's monotonic `now_ms` and carry out the effects in order.
#[derive(Debug, Clone)]
pub struct VoiceSession {
    settings: VoiceSettings,
    now: u64,
    locked: bool,
    /// Jarvis active, covered (inactive) or in the background.
    scene: AppScene,
    /// Between an interruption's begin and end.
    interrupted: bool,
    /// An interruption ended without "should resume": nothing is armed again until Jarvis
    /// comes to the front, the settings change or the mic button is pressed.
    resume_blocked: bool,
    phase: Phase,
    mic: Mic,
    audio_active: bool,
    speaking: Vec<InFlight>,
    /// Lines finished recently (their words, when they ended), for the echo check.
    recent: Vec<(Vec<String>, u64)>,
    /// Transcripts are ignored (but the stop words) until this time.
    quiet_until: u64,
    /// Heard text can only stop until this time (an answer was read; see
    /// [`ECHO_WINDOW_MS`]).
    answer_until: u64,
    next_utterance: u64,
    /// The id the next `StartTask` carries.
    next_request: u64,
    /// A task started elsewhere (or a late start being stopped) runs.
    other_task: bool,
    /// Voice asked to stop the voice task (Starting or TaskRunning); "Stopped." is said when
    /// it has.
    stop_requested: bool,
    /// Voice asked to stop a task started elsewhere; "Stopped." is said when it has.
    other_stop_requested: bool,
    /// Timed-out requests a stop was heard for (most recent last).
    stopped_requests: Vec<u64>,
    /// A late start of an earlier request runs and is being stopped.
    late: Option<Late>,
    /// The barge-in recogniser may not start before this time (it failed).
    barge_in_retry_at: u64,
    /// The wake word may not be armed before this time (it failed).
    wake_retry_at: u64,
    /// When what listens now was started.
    mic_since_ms: u64,
    /// How often in a row what listens failed as soon as it was started.
    failed_starts: u32,
    /// The phone shows why nothing listens ([`VoiceEffect::ListeningFailed`]).
    shows_failure: bool,
    /// The audio session was lost: when it is asked for again, and how often it was already.
    session_retry: Option<(u64, usize)>,
    /// It is asked for again in this step.
    asks_again: bool,
    /// It was last asked for by itself: `interrupted` and `resume_blocked` as they were before,
    /// for the case that it is refused.
    asked_again: Option<(bool, bool)>,
    /// What listens now may go on behind another app: it was opened in front, for the owner's
    /// setting, and has not been given up since. What has taken it there (a call) does not end
    /// that before it is clear that it stays away: iOS may let it go on afterwards.
    may_go_on: bool,
    /// The same, before the audio session was last asked for: what is refused was never opened.
    went_on: bool,
    /// The transcript that waits for Start beside the phases, while the wake word goes on
    /// listening (with the owner's setting for other apps; without it, [`Phase::Confirming`]).
    row: Option<Row>,
    /// The owner tries whether the wake phrase is heard, until then: it is reported, and
    /// whatever else is heard does nothing, now and later.
    trial_until: Option<u64>,
    /// A partial stop outside Listening, waiting for the endpoint.
    pending_stop: Option<PendingStop>,
    /// The wake-word engine reported the wake phrase, and the recogniser is looking for it (or
    /// for the stop words). Only in Idle, and in Confirming while a task started elsewhere
    /// runs.
    check: Option<Check>,
    /// What the current recognition has heard (one utterance on the recogniser, or the wake
    /// word's stream until its next final).
    stream: Stream,
}

/// Effects of one step.
#[derive(Default)]
struct Out(Vec<VoiceEffect>);

impl Out {
    fn push(&mut self, e: VoiceEffect) {
        self.0.push(e);
    }
}

impl Default for VoiceSession {
    fn default() -> Self {
        Self::new(VoiceSettings::default())
    }
}

impl VoiceSession {
    /// A session with `settings`, nothing listening, the phone unlocked and Jarvis in front
    /// (the shell reports otherwise with the first events). Call [`Self::step`] with
    /// [`VoiceEvent::Tick`] once to arm the wake word if the settings say so.
    pub fn new(settings: VoiceSettings) -> Self {
        Self {
            settings,
            now: 0,
            locked: false,
            scene: AppScene::Active,
            interrupted: false,
            resume_blocked: false,
            phase: Phase::Idle,
            mic: Mic::Off,
            audio_active: false,
            speaking: Vec::new(),
            recent: Vec::new(),
            quiet_until: 0,
            answer_until: 0,
            next_utterance: 1,
            next_request: 1,
            other_task: false,
            stop_requested: false,
            other_stop_requested: false,
            stopped_requests: Vec::new(),
            late: None,
            barge_in_retry_at: 0,
            wake_retry_at: 0,
            mic_since_ms: 0,
            failed_starts: 0,
            shows_failure: false,
            session_retry: None,
            asks_again: false,
            asked_again: None,
            may_go_on: false,
            went_on: false,
            row: None,
            trial_until: None,
            pending_stop: None,
            check: None,
            stream: Stream::default(),
        }
    }

    /// The settings in use.
    pub fn settings(&self) -> VoiceSettings {
        self.settings
    }

    /// Where the session stands, for the UI.
    pub fn status(&self) -> VoiceStatus {
        VoiceStatus {
            phase: match &self.phase {
                Phase::Idle => match &self.row {
                    Some(row) => VoicePhase::Confirming {
                        text: row.text.clone(),
                    },
                    None => VoicePhase::Idle,
                },
                Phase::Listening(_) => VoicePhase::Listening,
                Phase::Confirming { text } => VoicePhase::Confirming { text: text.clone() },
                Phase::Starting { .. } => VoicePhase::Starting,
                Phase::TaskRunning { question, .. } => VoicePhase::TaskRunning {
                    question_pending: *question,
                },
            },
            wake_armed: self.mic == Mic::Wake,
            recognizing: self.mic == Mic::Recognizer,
            speaking: !self.speaking.is_empty(),
            other_task_running: self.other_task,
            interrupted: self.interrupted,
            keeps_microphone: self.keeps_the_microphone(),
            needs_owner: self.waits_for_the_owner(),
            tries_again: self.tries_again(),
            can_try: self.may_try(),
            trying: self.trying(),
        }
    }

    /// Feeds one event at `now_ms` (monotonic; a time earlier than one already seen counts
    /// as that one) and returns the effects to carry out, in order. Total: never panics.
    pub fn step(&mut self, now_ms: u64, event: VoiceEvent) -> Vec<VoiceEffect> {
        self.now = self.now.max(now_ms);
        let mut out = Out::default();
        self.asks_again = false;
        self.expire();
        // Time alone may have ended what made the words count for nothing (an answer's echo).
        self.drop_spent_recognition(&mut out);
        let was_stop_context = self.stop_context();
        let another_ran = self.other_task;
        match event {
            VoiceEvent::WakeDetected { sure } => self.on_wake_detected(&mut out, sure),
            VoiceEvent::PushToTalk { pressed } => self.on_push_to_talk(&mut out, pressed),
            VoiceEvent::PartialTranscript { text } => self.on_partial(&mut out, &text),
            VoiceEvent::FinalTranscript { text } => self.on_final(&mut out, &text),
            VoiceEvent::RecognizerFailed { reason } => self.on_recognizer_failed(&mut out, reason),
            VoiceEvent::SpeechFinished { utterance_id } => self.on_speech_finished(utterance_id),
            VoiceEvent::Tick => self.on_tick(&mut out),
            VoiceEvent::Task(task) => self.on_task(&mut out, None, task),
            VoiceEvent::RequestTask { request, event } => {
                self.on_task(&mut out, Some(request), event);
            }
            VoiceEvent::LockChanged { locked } => self.on_lock(&mut out, locked),
            VoiceEvent::ForegroundChanged { active } => self.on_scene(
                &mut out,
                if active {
                    AppScene::Active
                } else {
                    AppScene::Background
                },
            ),
            VoiceEvent::SceneChanged { scene } => self.on_scene(&mut out, scene),
            VoiceEvent::AudioInterrupted {
                began,
                should_resume,
            } => self.on_interruption(&mut out, began, should_resume),
            VoiceEvent::AudioRefused => self.on_audio_refused(&mut out),
            VoiceEvent::MicrophoneLost => self.on_microphone_lost(&mut out),
            VoiceEvent::RouteChanged => self.stop_speaking(&mut out),
            VoiceEvent::SettingsChanged(settings) => self.on_settings(&mut out, settings),
            VoiceEvent::TranscriptConfirmed { text } => self.on_confirmed(&mut out, &text),
            VoiceEvent::TranscriptDiscarded => self.clear_row(&mut out),
            VoiceEvent::TryWakeWord { on } => self.on_try(&mut out, on),
        }
        // A request is listened for only while the microphone may run: what was heard of it is
        // discarded, not started when it may again.
        if matches!(self.phase, Phase::Listening(_)) && !self.can_listen() {
            self.end_exchange(&mut out, None);
        }
        self.settle_trial();
        self.settle_row(&mut out);
        if !was_stop_context && self.stop_context() {
            // What the current stream heard before the stop context began is not read as a
            // stop for it.
            self.consume_stream();
        } else if !another_ran && self.other_task && matches!(self.phase, Phase::Listening(_)) {
            // The same while a request is listened for, which goes on.
            self.stream.mark_stops_read();
        }
        self.drop_spent_recognition(&mut out);
        self.reconcile(&mut out);
        if out
            .0
            .iter()
            .any(|e| matches!(e, VoiceEffect::StartRecognizer | VoiceEffect::ArmWakeWord))
        {
            // A new recognition (or arming) starts with nothing heard.
            self.reset_stream();
            self.mic_since_ms = self.now;
        }
        out.0
    }

    /// The current stream's words so far are read: none is read as a stop again.
    fn consume_stream(&mut self) {
        self.stream.mark_read();
        self.pending_stop = None;
    }

    /// The current stream ended (a final, a failure) or a new one starts.
    fn reset_stream(&mut self) {
        self.stream = Stream::default();
        self.pending_stop = None;
    }

    /// Words heard while they could start nothing (another task ran, an answer echoed, Jarvis
    /// was covered), and those of an exchange that has ended, never start anything later:
    /// before the wake phrase counts again, the recognition that heard them is replaced
    /// (`reconcile` starts the new one in the same step, and the shell drops what the old one
    /// still reports). So is one whose text has grown longer than what is read of it.
    fn drop_spent_recognition(&mut self, out: &mut Out) {
        let listening = matches!(self.phase, Phase::Listening(_));
        let spent = (self.stream.stale && self.wake_phrase_counts())
            || (self.stream.is_too_long() && !listening);
        if !spent {
            return;
        }
        match self.mic {
            Mic::Off => return,
            Mic::Wake => out.push(VoiceEffect::DisarmWakeWord),
            Mic::Recognizer => out.push(VoiceEffect::StopRecognizer),
        }
        self.mic = Mic::Off;
        self.reset_stream();
        // The sound in which the wake-word engine heard the phrase went with it.
        self.check = self.check.filter(|c| c.stops_only);
    }

    /// "Hey Jarvis" opens an exchange now.
    fn wake_phrase_counts(&self) -> bool {
        self.phase == Phase::Idle
            && !self.trying()
            && self.check.is_none_or(|c| !c.stops_only)
            && !self.other_task
            && self.hands_free()
            && !self.answer_window()
    }

    // -----------------------------------------------------------------------------------
    // Listening.
    // -----------------------------------------------------------------------------------

    fn on_wake_detected(&mut self, out: &mut Out, sure: bool) {
        // Only the armed wake word reports it; a late report after disarming is stale. In
        // Confirming it is armed for the task that runs meanwhile, never for a request.
        let idle = self.phase == Phase::Idle;
        if self.mic != Mic::Wake || !(idle || self.row_waits_while_another_runs()) {
            return;
        }
        self.it_listens(out);
        if self.trying() {
            self.heard_in_trial(out, sure);
            return;
        }
        // Something to stop is heard for, covered or not.
        let stops_only = self.other_task || !self.speaking.is_empty();
        if !stops_only && (self.quiet() || self.answer_window() || !self.hands_free()) {
            return;
        }
        self.swap_to_recognizer(out);
        if sure && !stops_only {
            self.open_after_report(out, false);
        } else {
            // It can be wrong: nothing is said or shown before the recogniser agrees.
            self.check = Some(Check {
                since_ms: self.now,
                stops_only,
                holds_phrase: !sure,
            });
        }
    }

    /// A report of the wake-word engine opens the exchange, on the recogniser that runs.
    /// `holds_phrase`: its sound begins before the wake phrase, not after it.
    fn open_after_report(&mut self, out: &mut Out, holds_phrase: bool) {
        self.check = None;
        self.phase = Phase::Listening(Listen {
            holds_phrase,
            ..Listen::new(false, self.now)
        });
        self.cue(out);
    }

    /// What was heard, read. What the wake-word engine wanted a second witness for holds the
    /// wake phrase, and may begin with words said before it.
    fn read(&self, text: &str) -> Utterance {
        let mut heard = match &self.phase {
            Phase::Listening(l) if l.holds_phrase => parse_reported(text, &l.phrase),
            _ if self.check.is_some_and(|c| c.holds_phrase) => parse_after_report(text),
            _ => parse_utterance(text),
        };
        // The engine heard the phrase for sure, and its sound is not repeated.
        heard.wake |= self.check.is_some_and(|c| !c.holds_phrase);
        heard.too_long |= self.stream.is_cut();
        heard
    }

    /// The recogniser takes the microphone from whoever has it.
    fn swap_to_recognizer(&mut self, out: &mut Out) {
        match self.mic {
            Mic::Wake => out.push(VoiceEffect::DisarmWakeWord),
            Mic::Recognizer => out.push(VoiceEffect::StopRecognizer),
            Mic::Off => {}
        }
        out.push(VoiceEffect::StartRecognizer);
        self.mic = Mic::Recognizer;
        self.pending_stop = None;
        self.check = None;
    }

    fn on_push_to_talk(&mut self, out: &mut Out, pressed: bool) {
        if !pressed {
            match &mut self.phase {
                // "Stop listening" while the exchange that "Hey Jarvis" opened is on the
                // screen: the owner does not want it.
                Phase::Listening(l) if !l.ptt => self.end_exchange(out, None),
                Phase::Listening(l) if l.pressed => {
                    l.pressed = false;
                    l.released_ms = Some(self.now);
                    if self.mic == Mic::Recognizer {
                        out.push(VoiceEffect::FinishRecognizer);
                    }
                }
                _ => {}
            }
            return;
        }
        // A new exchange only while Jarvis is active (a touch cannot land on it while it is
        // covered or in the background).
        if self.locked || !self.active() {
            return;
        }
        match self.phase {
            Phase::Idle | Phase::Confirming { .. } => {
                self.clear_row(out);
                self.owner_acts();
                self.stop_speaking(out);
                self.listen_for_request(out, true);
            }
            Phase::Listening(_) | Phase::Starting { .. } | Phase::TaskRunning { .. } => {}
        }
    }

    // -----------------------------------------------------------------------------------
    // "Try it".
    // -----------------------------------------------------------------------------------

    fn trying(&self) -> bool {
        self.trial_until.is_some()
    }

    /// The owner tries whether the wake phrase is heard, or has seen enough. Only where a touch
    /// can land, and only while nothing else goes on.
    fn on_try(&mut self, out: &mut Out, on: bool) {
        if on && self.may_try() {
            self.trial_until = Some(self.now.saturating_add(TRIAL_MS));
            self.owner_acts();
            self.stop_speaking(out);
            self.close_check(out);
        } else {
            self.end_trial();
        }
    }

    fn may_try(&self) -> bool {
        let free = matches!(self.phase, Phase::Idle | Phase::Confirming { .. });
        self.settings.wake_word && free && !self.other_task && !self.locked && self.active()
    }

    /// The trial ends when something else begins, when nothing can listen, and by itself after a
    /// while.
    fn settle_trial(&mut self) {
        let over = self.trial_until.is_some_and(|until| self.now >= until);
        let blocked = self.interrupted || self.resume_blocked;
        if over || blocked || !self.may_try() {
            self.end_trial();
        }
    }

    /// What was said in the trial starts nothing afterwards: the wake-word engine may report it
    /// only now, and a recogniser that has heard it is replaced ([`Stream::stale`]).
    fn end_trial(&mut self) {
        if self.trial_until.take().is_some() {
            let tail = self.now.saturating_add(SPEAKING_TAIL_MS);
            self.quiet_until = self.quiet_until.max(tail);
        }
    }

    /// The recogniser listens for the wake phrase (where the wake-word engine cannot): it counts
    /// where it counts otherwise, at the start of an utterance, and once.
    fn hear_in_trial(&mut self, out: &mut Out, text: &str) {
        self.stream.hear(self.now, text, false);
        if self.stream.is_empty() {
            return;
        }
        self.it_listens(out);
        self.stream.stale = true;
        if first_wake_phrase(self.stream.utterance(), false).is_some_and(|p| p.start == 0) {
            self.consume_stream();
            self.heard_in_trial(out, true);
        }
    }

    fn heard_in_trial(&mut self, out: &mut Out, sure: bool) {
        self.trial_until = Some(self.now.saturating_add(TRIAL_MS));
        out.push(VoiceEffect::WakeWordHeard { sure });
    }

    /// Opens (or reopens) Listening for a request on the recogniser, with the cue.
    fn listen_for_request(&mut self, out: &mut Out, ptt: bool) {
        self.swap_to_recognizer(out);
        self.phase = Phase::Listening(Listen::new(ptt, self.now));
        self.cue(out);
    }

    /// The sound that says "I am listening", once in an exchange.
    fn cue(&mut self, out: &mut Out) {
        if let Phase::Listening(l) = &mut self.phase {
            if !l.cued {
                l.cued = true;
                out.push(VoiceEffect::PlayCue(CueKind::Listening));
            }
        }
    }

    /// "Hey Jarvis" and a pause: the request comes next, on the recognition that goes on (one
    /// started now would miss what is said while it starts).
    fn listen_on(&mut self, out: &mut Out) {
        if let Phase::Listening(l) = &mut self.phase {
            *l = Listen {
                cued: l.cued,
                holds_phrase: l.holds_phrase,
                phrase: l.last_partial.as_deref().map(word_list).unwrap_or_default(),
                ..Listen::new(l.ptt, self.now)
            };
        }
        self.cue(out);
    }

    fn on_partial(&mut self, out: &mut Out, text: &str) {
        if self.mic == Mic::Off {
            return;
        }
        if self.trying() {
            self.hear_in_trial(out, text);
            return;
        }
        let open = matches!(self.phase, Phase::Listening(_));
        let started_over = self.stream.hear(self.now, text, open);
        if !self.stream.is_empty() {
            self.it_listens(out);
        }
        let counts = self.wake_phrase_counts();
        if !counts && !open && !self.stream.is_empty() {
            self.stream.stale = true;
        }
        self.begin_at_wake_phrase();
        if self.stops_the_line(&self.stream) {
            self.stop_speaking(out);
        }
        if self.phase == Phase::Idle && self.quiet() && !self.stop_context() {
            // Over a line of Jarvis's nothing is asked for, and what was said then is taken
            // for no request later.
            self.stream.close();
            return;
        }
        if self.stop_context() {
            if started_over && self.pending_stop.is_some() {
                // Something else is being said: the stop words before it stand alone. A stop
                // in it says the same again.
                if self.wake_stop(&self.stream) || only_stop_words(self.stream.utterance()) {
                    self.stream.mark_read();
                }
                self.pending_stop_acts(out);
            } else {
                self.read_stop_partial(out);
            }
            return;
        }
        if self.stops_another_task(&self.stream) {
            self.stop(out, true);
            return;
        }
        let (text, heard) = self.request_so_far();
        if self.quiet() || self.is_echo(&heard) {
            return;
        }
        let now = self.now;
        if self.check.is_some() && heard.wake && counts {
            // The recogniser agrees with the wake-word engine.
            self.open_after_report(out, true);
        }
        match &mut self.phase {
            Phase::Idle => {
                // The wake word's own stream: a wake phrase opens the exchange and the same
                // stream goes on carrying the request. Not while an answer echoes and not
                // while Jarvis is covered.
                if !heard.wake || !counts {
                    return;
                }
                let mut l = Listen::new(false, now);
                l.speech_ms = Some(now);
                l.last_partial = Some(text);
                self.phase = Phase::Listening(l);
            }
            Phase::Listening(l) => {
                // The same words again (some recognisers repeat an utterance once it is over)
                // are no speech.
                let changed = self.stream.changed_ms();
                if changed < l.since_ms {
                    return;
                }
                l.speech_ms.get_or_insert(now);
                l.last_partial = Some(text);
                l.heard_ms = l.heard_ms.max(changed);
            }
            Phase::Confirming { .. } | Phase::Starting { .. } | Phase::TaskRunning { .. } => {
                return;
            }
        }
        if heard.too_long || heard.request.chars().count() > MAX_REQUEST_CHARS {
            self.end_exchange(out, Some(TOO_LONG));
        } else if !heard.request_is_empty() {
            out.push(show(&heard.request, false, false, false));
        }
    }

    fn on_final(&mut self, out: &mut Out, text: &str) {
        if self.mic == Mic::Off {
            return;
        }
        if self.trying() {
            self.hear_in_trial(out, text);
            // The recognition is over (the wake word's stream starts a new one).
            self.reset_stream();
            return;
        }
        if self.mic == Mic::Recognizer {
            // One utterance per recognition: it has ended by itself.
            self.mic = Mic::Off;
        }
        let open = matches!(self.phase, Phase::Listening(_));
        let started_over = self.stream.hear(self.now, text, open);
        if !self.stream.is_empty() {
            self.it_listens(out);
        }
        self.begin_at_wake_phrase();
        let stops_the_line = self.stops_the_line(&self.stream);
        if stops_the_line {
            self.stop_speaking(out);
        }
        if started_over && self.stop_context() && self.pending_stop.is_some() {
            self.pending_stop_acts(out);
            self.reset_stream();
            return;
        }
        let blank = word_list(text).is_empty();
        let heard = if blank && !self.push_to_talk_heard() {
            Utterance::default()
        } else {
            // Push to talk ends with a touch: when the final holds no words (some recognisers
            // have none left after a pause), what was heard before it counts.
            self.request_so_far().1
        };
        // The recognition is over (the wake word's stream starts a new one).
        let stream = std::mem::take(&mut self.stream);
        self.pending_stop = None;
        let in_stop_context = self.stop_context();
        // The stop words come first: while Jarvis speaks, and even when they repeat what it
        // says (stopping is the safe direction). In a stop context they are read on the
        // words not read yet (see `read_stop_partial`).
        if in_stop_context {
            let wake_stop = self.wake_stop(&stream);
            if wake_stop || (self.bare_stop_allowed() && self.is_bare_stop(stream.utterance())) {
                self.stop(out, wake_stop);
                return;
            }
        } else if stops_the_line {
            return;
        } else if self.stops_another_task(&stream) {
            self.stop(out, true);
            return;
        } else if self.is_stop_for_now(&heard, stream.utterance()) {
            self.stop(out, heard.wake);
            return;
        }
        let check = self.check.take();
        if self.quiet() || self.is_echo(&heard) {
            return;
        }
        if check.is_some_and(|c| c.stops_only) {
            // Words that could only have stopped something: nothing starts.
            if self.other_task && self.hands_free() && heard.wake && !heard.request_is_empty() {
                self.say(out, BUSY, UtteranceKind::Status);
            }
            return;
        }
        // While an answer echoes, heard text only stops; a push-to-talk exchange goes on to
        // the row (a touch decides).
        if self.answer_window() && !matches!(&self.phase, Phase::Listening(l) if l.ptt) {
            return;
        }
        self.on_request_heard(out, &heard, blank);
    }

    /// What was heard of the request being listened for (before one is: of the utterance being
    /// said), as written and read: all of it, whatever the recogniser did with its text at
    /// the pauses.
    fn request_so_far(&self) -> (String, Utterance) {
        let text = self.stream.request_text();
        (text.to_owned(), self.read(text))
    }

    /// Without a touch a request begins with the wake phrase, also when that is said again
    /// after a pause. Jarvis's own words may have been heard around it in one breath ("I did
    /// not catch that. Hey Jarvis, open Mail"), and before it a few words of anybody's in the
    /// sound that the wake-word engine heard it in.
    fn begin_at_wake_phrase(&mut self) {
        let reported = match &self.phase {
            Phase::Listening(l) if l.ptt => return,
            Phase::Listening(l) => l.holds_phrase && l.phrase.is_empty(),
            _ => self.check.is_some_and(|c| c.holds_phrase),
        };
        let before = if reported { BEFORE_NAME - 1 } else { 0 };
        let said = self.stream.utterance();
        if first_wake_phrase(said, false).is_none() {
            return;
        }
        let (places, others): (Vec<usize>, Vec<String>) = not_own(said, &self.own_lines())
            .into_iter()
            .map(|(place, word)| (place, word.clone()))
            .unzip();
        if first_wake_phrase(&others, reported).is_none_or(|first| first.start > before) {
            return;
        }
        let Some(phrase) = wake_phrase_said_again(&others, reported) else {
            return;
        };
        let place = |word: usize| places.get(word).copied();
        if let (Some(first), Some(name)) = (place(phrase.start), place(phrase.end - 1)) {
            // (With a word of Jarvis's in it, it begins with the name.)
            let whole = name - first + 1 == phrase.len();
            self.stream.ask(if whole { first } else { name });
        }
    }

    /// Push to talk is open and has heard something.
    fn push_to_talk_heard(&self) -> bool {
        matches!(&self.phase, Phase::Listening(l) if l.ptt && l.last_partial.is_some())
    }

    /// The stop words, in a form that acts now outside a stop context: after the wake
    /// phrase, or while an exchange is open or Jarvis speaks. `last`: the words after the last
    /// pause. "Never mind" there takes a hands-free request back, and so does "Jarvis, stop"
    /// anywhere in it; a dictated one waits for the owner's touch with everything that was
    /// said.
    fn is_stop_for_now(&self, heard: &Utterance, last: &[String]) -> bool {
        let dictated = matches!(&self.phase, Phase::Listening(l) if l.ptt);
        let taken_back = only_stop_words(last) || wake_then_stop(&heard.request_words).is_some();
        (heard.is_stop() || (taken_back && !dictated)) && (heard.wake || self.bare_stop_allowed())
    }

    /// "Jarvis, stop" while a request is listened for and a task started elsewhere runs: said
    /// to that task, whatever else is being said.
    fn stops_another_task(&self, stream: &Stream) -> bool {
        self.other_task
            && matches!(self.phase, Phase::Listening(_))
            && wake_then_stop(stream.unread()).is_some()
    }

    /// A stop without the wake phrase acts: while an exchange is open (barge-in on the voice
    /// task) or Jarvis speaks, and right after the wake-word engine heard the wake phrase. A
    /// row that waits for Start is no such exchange: what is stopped is another task.
    fn bare_stop_allowed(&self) -> bool {
        let open = !matches!(self.phase, Phase::Idle | Phase::Confirming { .. });
        open || self.quiet() || self.check.is_some()
    }

    /// A transcript waits for Start while a task started elsewhere runs: the stop words are
    /// for that task.
    fn row_waits_while_another_runs(&self) -> bool {
        self.other_task && matches!(self.phase, Phase::Confirming { .. })
    }

    /// What is not read yet holds a stop said to Jarvis: a wake phrase right before a stop
    /// phrase (the recogniser may have dropped it from its text in between), or, when the
    /// wake-word engine has just heard the wake phrase, a stop phrase at the start. Jarvis's
    /// own words may stand in between.
    fn wake_stop(&self, stream: &Stream) -> bool {
        let heard = stream.unread();
        let others = self.without_own(heard);
        let after_engine = |words: &[String]| self.check.is_some() && stop_follows(words);
        wake_then_stop(heard).is_some()
            || wake_then_stop(&others).is_some()
            || after_engine(&others)
            || (after_engine(heard) && self.stops_besides_own(heard))
            || stream.stops_after_a_pause()
    }

    /// Nothing but stop words was said, by anybody but Jarvis.
    fn is_bare_stop(&self, said: &[String]) -> bool {
        only_stop_words(said)
            || (only_stop_words(&self.without_own(said)) && self.stops_besides_own(said))
    }

    /// Somebody says stop while Jarvis speaks: what it says ends at once, whatever else is
    /// heard (its own words are, and not always rightly), and after the wake phrase even when
    /// the stop word may be its own. A task needs one of the forms of
    /// [`Self::read_stop_partial`].
    fn stops_the_line(&self, stream: &Stream) -> bool {
        let heard = stream.since_line();
        let called = if self.check.is_some() {
            Some(heard)
        } else {
            first_wake_phrase(heard, false).and_then(|phrase| heard.get(phrase.end..))
        };
        !self.speaking.is_empty()
            && (self.stops_besides_own(heard) || called.is_some_and(holds_stop))
    }

    fn stops_besides_own(&self, heard: &[String]) -> bool {
        stops_besides_own(heard, &self.own_lines())
    }

    /// The lines whose words may be in what is heard now: those being said, and those that
    /// have just ended.
    fn own_lines(&self) -> Vec<&[String]> {
        self.speaking
            .iter()
            .map(|u| u.words.as_slice())
            .chain(self.recent.iter().map(|(words, _)| words.as_slice()))
            .collect()
    }

    /// `heard` without what Jarvis said itself.
    fn without_own(&self, heard: &[String]) -> Vec<String> {
        without_own(heard, &self.own_lines())
    }

    /// The stop words that waited for silence act.
    fn pending_stop_acts(&mut self, out: &mut Out) {
        if let Some(p) = self.pending_stop.take() {
            self.stop(out, p.wake);
        }
    }

    /// A partial in a stop context (barge-in while the voice task starts or runs, the wake
    /// word's stream while another task runs), read on the words not read yet. Stopping is
    /// the safe direction, so neither the echo rule nor the speaking tail holds it:
    ///
    /// - a wake phrase right before a stop phrase, with other words around it ("...the
    ///   weather tonight. Jarvis, stop", "Jarvis, stop the weather..."): stops at once (a
    ///   playing video never gives the silence an endpoint needs);
    /// - an utterance of stop and wake phrases only ("Stop, stop!", "Jarvis, stop"), where a
    ///   wake phrase comes right before a stop or a bare stop is allowed: stops once its
    ///   words have not changed for [`ENDPOINT_SILENCE_MS`] (or on the final);
    /// - anything else ("...and then I told him to stop"): nothing, and a waiting stop is
    ///   dropped.
    ///
    /// A stop acted on marks the stream's words read, so it acts once.
    fn read_stop_partial(&mut self, out: &mut Out) {
        if let Some(check) = &mut self.check {
            if ends_with_wake_phrase(self.stream.unread()) {
                // The wake phrase again: what follows it is listened for as long as after the
                // first.
                check.since_ms = self.now;
            }
        }
        let wake_stop = self.wake_stop(&self.stream);
        let said = self.stream.utterance();
        // Other words not read yet stand before it only when a wake phrase is among them.
        let alone =
            self.is_bare_stop(said) && (!wake_stop || self.is_bare_stop(self.stream.unread()));
        // What Jarvis goes on saying is no other word.
        let words = if only_stop_words(said) {
            said.to_vec()
        } else {
            self.without_own(said)
        };
        let same = self.pending_stop.as_ref().is_some_and(|p| p.words == words);
        if alone && (wake_stop || same || self.bare_stop_allowed()) {
            if !same {
                self.pending_stop = Some(PendingStop {
                    words,
                    wake: wake_stop,
                    since_ms: self.now,
                });
            }
        } else if wake_stop {
            self.consume_stream();
            self.stop(out, true);
        } else {
            self.pending_stop = None;
        }
    }

    /// Where only the stop words are read (from finals, and from partials at the endpoint).
    fn stop_context(&self) -> bool {
        match self.phase {
            Phase::Starting { .. } | Phase::TaskRunning { .. } => true,
            Phase::Idle => self.other_task || (self.check.is_some() && !self.speaking.is_empty()),
            Phase::Confirming { .. } => self.other_task,
            Phase::Listening(_) => false,
        }
    }

    /// A whole utterance (a final transcript, or the last partial at the endpoint).
    fn on_request_heard(&mut self, out: &mut Out, heard: &Utterance, endpointed: bool) {
        // Covered (or in the background without the owner's setting): the wake phrase gets no
        // exchange and nothing is said ("I am busy." included). A push-to-talk exchange
        // already open goes on to its row.
        if !self.hands_free() && !matches!(&self.phase, Phase::Listening(l) if l.ptt) {
            return;
        }
        match &self.phase {
            Phase::Idle => {
                if !heard.wake {
                    return;
                }
                if heard.too_long {
                    self.say(out, TOO_LONG, UtteranceKind::Status);
                } else if heard.request_is_empty() {
                    if self.other_task_blocks_listening() {
                        self.say(out, BUSY, UtteranceKind::Status);
                    } else {
                        self.listen_for_request(out, false);
                    }
                } else {
                    self.handle_request(out, &heard.request, false, endpointed);
                }
            }
            Phase::Listening(l) => {
                let ptt = l.ptt;
                if heard.too_long {
                    self.end_exchange(out, Some(TOO_LONG));
                } else if heard.request_is_empty() {
                    if heard.wake && !ptt && self.mic != Mic::Off && endpointed {
                        self.listen_on(out);
                    } else if heard.wake && !ptt {
                        // Its recognition has ended.
                        self.listen_for_request(out, false);
                    } else {
                        self.end_exchange(out, Some(NOT_CAUGHT));
                    }
                } else {
                    self.handle_request(out, &heard.request, ptt, endpointed);
                }
            }
            Phase::Starting { .. } | Phase::TaskRunning { .. } => {
                // Rule 8, and rule 2: nothing heard while a task runs does anything but stop
                // it; a spoken "yes" to a pending question is ignored like any other words.
                if heard.wake && !heard.request_is_empty() {
                    self.say(out, BUSY, UtteranceKind::Status);
                }
            }
            Phase::Confirming { .. } => {}
        }
    }

    /// The request is heard in full: refuse it, show it for a touch, or start it.
    fn handle_request(&mut self, out: &mut Out, request: &str, ptt: bool, endpointed: bool) {
        if request.chars().count() > MAX_REQUEST_CHARS {
            self.end_exchange(out, Some(TOO_LONG));
            return;
        }
        if self.other_task {
            if ptt {
                // What the owner dictated is not lost: it waits for Start.
                self.stop_recognizer(out);
                self.wait_for_start(out, request, endpointed);
                self.say(out, BUSY, UtteranceKind::Status);
            } else {
                self.end_exchange(out, Some(BUSY));
            }
            return;
        }
        let answer_window = self.answer_window();
        if !ptt && (answer_window || !self.hands_free()) {
            // Never reached (hands-free listening does not open in the window); kept so no
            // path starts a task from what the room may be echoing.
            self.end_exchange(out, None);
            return;
        }
        self.stop_recognizer(out);
        // Covered or in the window: even with confirmation off, a push-to-talk request waits
        // for a touch on Start.
        if ptt && (self.settings.confirm_push_to_talk || answer_window || !self.active()) {
            self.wait_for_start(out, request, endpointed);
            return;
        }
        out.push(show(request, true, false, endpointed));
        self.start_task(out, request, TaskOrigin::Voice);
    }

    /// The transcript row with Start.
    fn wait_for_start(&mut self, out: &mut Out, text: &str, endpointed: bool) {
        out.push(show(text, true, true, endpointed));
        self.phase = Phase::Confirming {
            text: text.to_owned(),
        };
    }

    /// A transcript is on the phone and waits for Start.
    fn row_waits(&self) -> bool {
        matches!(self.phase, Phase::Confirming { .. })
            || (self.phase == Phase::Idle && self.row.is_some())
    }

    /// The transcript that waits for Start goes.
    fn clear_row(&mut self, out: &mut Out) {
        if self.row_waits() {
            out.push(VoiceEffect::ClearTranscript);
            self.row = None;
            self.phase = Phase::Idle;
        }
    }

    /// Nothing is listened for while a transcript waits for Start. With the owner's setting for
    /// other apps that would switch the microphone off, and behind another app it could not be
    /// switched on again. So the row then waits beside the phases, and "Hey Jarvis" is heard:
    /// what is said takes its place on the phone, and it is there again afterwards.
    fn settle_row(&mut self, out: &mut Out) {
        let beside = self.listens_in_background() || self.trying();
        match &mut self.phase {
            Phase::Confirming { text } if beside => {
                let text = std::mem::take(text);
                self.row = Some(Row { text, shown: true });
                self.phase = Phase::Idle;
                return;
            }
            Phase::Idle => {}
            Phase::Confirming { .. }
            | Phase::Listening(_)
            | Phase::Starting { .. }
            | Phase::TaskRunning { .. } => {
                if let Some(row) = &mut self.row {
                    row.shown = false;
                }
                return;
            }
        }
        let Some(row) = &mut self.row else {
            return;
        };
        // (What was said may have come and gone in this one step.)
        let replaced = out.0.iter().any(|e| {
            matches!(
                e,
                VoiceEffect::ShowTranscript { .. } | VoiceEffect::ClearTranscript
            )
        });
        if !std::mem::replace(&mut row.shown, true) || replaced {
            out.push(show(&row.text, true, true, false));
        }
        if !beside {
            if let Some(Row { text, .. }) = self.row.take() {
                self.phase = Phase::Confirming { text };
            }
        }
    }

    fn start_task(&mut self, out: &mut Out, text: &str, origin: TaskOrigin) {
        let request = self.next_request;
        self.next_request = self.next_request.saturating_add(1);
        out.push(VoiceEffect::StartTask {
            text: text.to_owned(),
            origin,
            request,
        });
        self.stop_requested = false;
        self.barge_in_retry_at = 0;
        self.pending_stop = None;
        self.phase = Phase::Starting {
            since_ms: self.now,
            request,
            row: (origin == TaskOrigin::Phone).then(|| text.to_owned()),
        };
    }

    /// The start was refused, or never answered: `line` is said. The text that the owner
    /// touched Start for is on the row again; not after a stop, which means it.
    fn start_failed(&mut self, out: &mut Out, line: &str) {
        let row = match &mut self.phase {
            Phase::Starting { row, .. } => row.take(),
            _ => None,
        };
        self.phase = Phase::Idle;
        let stopped = std::mem::take(&mut self.stop_requested);
        if let Some(text) = row.filter(|_| !stopped) {
            self.wait_for_start(out, &text, false);
        }
        self.say(out, line, UtteranceKind::Status);
    }

    fn on_confirmed(&mut self, out: &mut Out, text: &str) {
        // A touch on Start lands only while Jarvis is active; a confirmation reported while
        // it is covered or in the background leaves the row waiting.
        if !self.row_waits() || !self.active() {
            return;
        }
        if text.chars().nth(MAX_TRANSCRIPT_CHARS).is_some() {
            // The row stays, with what the owner wrote.
            self.say(out, TOO_LONG, UtteranceKind::Status);
            return;
        }
        let request = clean_request(text);
        if request.is_empty() {
            self.clear_row(out);
        } else if request.chars().count() > MAX_REQUEST_CHARS {
            self.say(out, TOO_LONG, UtteranceKind::Status);
        } else if self.other_task {
            self.say(out, BUSY, UtteranceKind::Status);
        } else {
            // The row's Start is used: it shows what runs, with no Start any more.
            self.row = None;
            out.push(show(&request, true, false, false));
            // Confirmed by touch: the owner's own words.
            self.start_task(out, &request, TaskOrigin::Phone);
        }
    }

    fn on_recognizer_failed(&mut self, out: &mut Out, reason: String) {
        if self.mic == Mic::Off {
            return;
        }
        let soon = self.now.saturating_sub(self.mic_since_ms) < FAILED_START_MS;
        let retry_at = if soon {
            self.now.saturating_add(WAKE_RETRY_MS)
        } else {
            self.now
        };
        // (After the second tap "nothing was said" comes as soon.)
        let let_go = matches!(&self.phase, Phase::Listening(l) if l.released_ms.is_some());
        let failed_start = soon && !let_go && self.stream.is_empty();
        match self.mic {
            Mic::Off => {}
            Mic::Wake => {
                self.mic = Mic::Off;
                self.reset_stream();
                self.wake_retry_at = retry_at;
                if matches!(self.phase, Phase::Listening(_)) {
                    self.end_exchange(out, Some(NOT_CAUGHT));
                }
                if self.fails_for_good(failed_start) {
                    self.failed_starts = 0;
                    self.resume_blocked = true;
                    self.show_failure(out, reason);
                }
            }
            Mic::Recognizer => {
                self.mic = Mic::Off;
                self.reset_stream();
                // The wake word is armed again; the owner can say it again.
                self.check = None;
                let shown = match self.phase {
                    Phase::Starting { .. } | Phase::TaskRunning { .. } => {
                        self.fails_for_good(failed_start)
                    }
                    Phase::Listening(_) => failed_start,
                    // (A noise that the wake-word engine took for the phrase has no words.)
                    Phase::Idle | Phase::Confirming { .. } => false,
                };
                if shown {
                    self.show_failure(out, reason);
                }
                match self.phase {
                    Phase::Listening(_) if failed_start => {
                        self.end_exchange(out, Some(NOT_LISTENING));
                    }
                    Phase::Listening(_) => self.listening_failed(out),
                    Phase::TaskRunning { .. } | Phase::Starting { .. } => {
                        // Barge-in comes back as often as it fails.
                        self.barge_in_retry_at = retry_at;
                    }
                    Phase::Idle | Phase::Confirming { .. } => {}
                }
            }
        }
    }

    fn show_failure(&mut self, out: &mut Out, reason: String) {
        self.shows_failure = true;
        out.push(VoiceEffect::ListeningFailed { reason });
    }

    /// What was started has heard something, or has not failed for a while.
    fn it_listens(&mut self, out: &mut Out) {
        self.failed_starts = 0;
        if std::mem::take(&mut self.shows_failure) {
            out.push(VoiceEffect::ListeningWorks);
        }
    }

    /// What is started again and again by itself failed, `at_once` or later: whether that was
    /// once too often.
    fn fails_for_good(&mut self, at_once: bool) -> bool {
        self.failed_starts = if at_once {
            self.failed_starts.saturating_add(1)
        } else {
            0
        };
        self.failed_starts >= MAX_FAILED_STARTS
    }

    /// The recogniser failed in an exchange. What push to talk has heard waits for Start
    /// (whatever the settings: a failure starts nothing); else the exchange ends.
    fn listening_failed(&mut self, out: &mut Out) {
        let dictated = match &self.phase {
            Phase::Listening(l) if l.ptt => l.last_partial.as_deref().map(parse_utterance),
            _ => None,
        };
        match dictated {
            Some(heard) if !heard.request_is_empty() && !heard.is_stop() => {
                self.wait_for_start(out, &heard.request, true);
            }
            _ => self.end_exchange(out, Some(NOT_CAUGHT)),
        }
    }

    /// Stop words: whatever is open ends; a running task is asked to stop. `wake`: said
    /// after the wake phrase.
    fn stop(&mut self, out: &mut Out, wake: bool) {
        self.stop_speaking(out);
        self.pending_stop = None;
        self.close_check(out);
        match self.phase {
            Phase::Listening(Listen { ptt, .. }) => {
                self.end_exchange(out, None);
                // Said to the task that runs; after the microphone button without the wake
                // phrase too.
                if self.other_task && (wake || ptt) {
                    self.stop_other_task(out);
                }
            }
            Phase::Confirming { .. } if self.other_task => self.stop_other_task(out),
            Phase::Confirming { .. } => {
                out.push(VoiceEffect::ClearTranscript);
                self.phase = Phase::Idle;
            }
            Phase::Starting { .. } => {
                // Kept for the voice task: its start is stopped at once when it arrives.
                self.stop_requested = true;
                if !self.other_task {
                    out.push(VoiceEffect::StopTask);
                } else if wake {
                    // What runs is another task: only "Jarvis, stop" stops it (rule 8).
                    self.stop_other_task(out);
                }
            }
            Phase::TaskRunning { .. } => {
                out.push(VoiceEffect::StopTask);
                self.stop_requested = true;
            }
            Phase::Idle => {
                if self.other_task {
                    self.stop_other_task(out);
                }
            }
        }
    }

    /// Asks the task started elsewhere to stop.
    fn stop_other_task(&mut self, out: &mut Out) {
        out.push(VoiceEffect::StopTask);
        self.other_stop_requested = true;
    }

    /// Closes the exchange (back to Idle), saying `line` if given.
    fn end_exchange(&mut self, out: &mut Out, line: Option<&str>) {
        if matches!(self.phase, Phase::Listening(_)) {
            self.stop_recognizer(out);
            if !self.stream.is_empty() {
                // The wake word's own stream heard this exchange.
                self.stream.stale = true;
            }
            out.push(VoiceEffect::ClearTranscript);
            if line.is_none() && !self.interrupted {
                out.push(VoiceEffect::PlayCue(CueKind::Ended));
            }
        } else if matches!(self.phase, Phase::Confirming { .. }) {
            out.push(VoiceEffect::ClearTranscript);
        }
        self.phase = Phase::Idle;
        if let Some(line) = line {
            self.say(out, line, UtteranceKind::Status);
        }
    }

    /// The recogniser looks for the phrase or the stop words no longer (the wake word is armed
    /// again).
    fn close_check(&mut self, out: &mut Out) {
        if self.check.take().is_some() {
            self.pending_stop = None;
            self.stop_recognizer(out);
        }
    }

    fn stop_recognizer(&mut self, out: &mut Out) {
        if self.mic == Mic::Recognizer {
            out.push(VoiceEffect::StopRecognizer);
            self.mic = Mic::Off;
        }
    }

    // -----------------------------------------------------------------------------------
    // Time.
    // -----------------------------------------------------------------------------------

    /// Lines past [`MAX_SPEAKING_MS`] count as finished; old lines leave the echo memory.
    fn expire(&mut self) {
        let now = self.now;
        let (done, still): (Vec<InFlight>, Vec<InFlight>) = std::mem::take(&mut self.speaking)
            .into_iter()
            .partition(|u| now.saturating_sub(u.started_ms) >= MAX_SPEAKING_MS);
        self.speaking = still;
        if !done.is_empty() {
            for u in done {
                self.retire(u);
            }
            if self.speaking.is_empty() {
                self.quiet_until = now.saturating_add(SPEAKING_TAIL_MS);
            }
        }
        self.recent
            .retain(|(_, ended)| now.saturating_sub(*ended) < ECHO_WINDOW_MS);
    }

    fn on_tick(&mut self, out: &mut Out) {
        let now = self.now;
        // The endpoint over a partial stop (barge-in, the wake word's stream while another
        // task runs).
        let check_ends = self.check.is_some_and(|c| {
            let most = if c.stops_only {
                LISTEN_NO_SPEECH_MS
            } else {
                PHRASE_CHECK_MS
            };
            now.saturating_sub(c.since_ms) >= most
        });
        if let Some(p) = &self.pending_stop {
            if check_ends || now.saturating_sub(p.since_ms) >= ENDPOINT_SILENCE_MS {
                if self.stop_context() {
                    self.stream.mark_read();
                    self.pending_stop_acts(out);
                }
                self.pending_stop = None;
            }
        }
        if check_ends {
            self.close_check(out);
        }
        self.answer_busy(out);
        if self.mic != Mic::Off && now.saturating_sub(self.mic_since_ms) >= FAILED_START_MS {
            self.it_listens(out);
        }
        self.ask_for_the_session_again();
        match &self.phase {
            Phase::Listening(l) => {
                let l = l.clone();
                let since_speech = l.speech_ms.map(|s| now.saturating_sub(s));
                if since_speech.is_some_and(|d| d >= MAX_UTTERANCE_MS)
                    || (l.ptt && now.saturating_sub(l.since_ms) >= MAX_UTTERANCE_MS)
                {
                    self.end_exchange(out, Some(TOO_LONG));
                } else if l.ptt {
                    if let Some(released) = l.released_ms {
                        if now.saturating_sub(released) >= ENDPOINT_SILENCE_MS {
                            self.endpoint(out, l.last_partial.as_deref());
                        }
                    }
                } else if l.speech_ms.is_none() {
                    if now.saturating_sub(l.since_ms) >= LISTEN_NO_SPEECH_MS {
                        self.end_exchange(out, Some(NOT_CAUGHT));
                    }
                } else if now.saturating_sub(l.heard_ms) >= ENDPOINT_SILENCE_MS {
                    self.endpoint(out, l.last_partial.as_deref());
                }
            }
            Phase::Starting {
                since_ms, request, ..
            } => {
                if now.saturating_sub(*since_ms) >= START_TIMEOUT_MS {
                    let request = *request;
                    if self.stop_requested {
                        // Its late start, if it comes, is stopped and says "Stopped.".
                        self.stopped_requests.push(request);
                        if self.stopped_requests.len() > MAX_REMEMBERED_STOPS {
                            self.stopped_requests.remove(0);
                        }
                    }
                    self.start_failed(out, COULD_NOT);
                }
            }
            Phase::Idle | Phase::Confirming { .. } | Phase::TaskRunning { .. } => {}
        }
    }

    /// "Hey Jarvis, <request>" while a task started elsewhere runs: "I am busy.", once, when
    /// the words have not changed for [`ENDPOINT_SILENCE_MS`].
    fn answer_busy(&mut self, out: &mut Out) {
        let stops_only = self.phase == Phase::Idle || self.row_waits_while_another_runs();
        if !self.other_task
            || !stops_only
            || !self.hands_free()
            || self.quiet()
            || self.answer_window()
            || self.now.saturating_sub(self.stream.changed_ms()) < ENDPOINT_SILENCE_MS
        {
            return;
        }
        let heard = self.read(self.stream.utterance_text());
        if heard.wake && !heard.request_is_empty() && !heard.is_stop() {
            self.consume_stream();
            self.close_check(out);
            self.say(out, BUSY, UtteranceKind::Status);
        }
    }

    /// The endpoint: the last partial is the utterance.
    fn endpoint(&mut self, out: &mut Out, last_partial: Option<&str>) {
        let Some(text) = last_partial else {
            self.end_exchange(out, Some(NOT_CAUGHT));
            return;
        };
        let heard = self.read(text);
        if self.is_stop_for_now(&heard, self.stream.utterance()) {
            self.stop(out, heard.wake);
            return;
        }
        self.on_request_heard(out, &heard, true);
    }

    // -----------------------------------------------------------------------------------
    // The task.
    // -----------------------------------------------------------------------------------

    /// The request the voice task holds (Starting or TaskRunning).
    fn current_request(&self) -> Option<u64> {
        match self.phase {
            Phase::Starting { request, .. } | Phase::TaskRunning { request, .. } => Some(request),
            Phase::Idle | Phase::Listening(_) | Phase::Confirming { .. } => None,
        }
    }

    /// `request` is one this session issued.
    fn issued(&self, request: Option<u64>) -> bool {
        request.is_some_and(|r| r >= 1 && r < self.next_request)
    }

    fn on_task(&mut self, out: &mut Out, request: Option<u64>, event: TaskEvent) {
        let ours = request.is_some() && request == self.current_request();
        let late = !ours && request.is_some() && self.late.as_ref().map(|l| l.request) == request;
        // An event for an earlier request that is neither the voice task nor the late start
        // being stopped (a start after it was refused, an end after it ended): stale.
        let stale = !ours && !late && self.issued(request);
        match event {
            TaskEvent::Started => {
                if ours {
                    if let Phase::Starting { request, .. } = self.phase {
                        self.phase = Phase::TaskRunning {
                            question: false,
                            request,
                        };
                        // The shell runs one task at a time: once the voice task has started
                        // nothing else runs, whatever an earlier start (with an id never
                        // issued, or a late one being stopped) made this believe.
                        self.other_task = false;
                        self.other_stop_requested = false;
                        self.late = None;
                        if self.stop_requested {
                            out.push(VoiceEffect::StopTask);
                        } else {
                            self.say(out, ON_IT, UtteranceKind::Status);
                        }
                    }
                } else if let Some(r) = request.filter(|_| self.issued(request)) {
                    // A late start of an earlier voice request (after its start timed out, or
                    // reported again): stopped at once, never adopted as running.
                    out.push(VoiceEffect::StopTask);
                    let say_stopped = match self.stopped_requests.iter().position(|x| *x == r) {
                        Some(i) => {
                            self.stopped_requests.remove(i);
                            true
                        }
                        None => false,
                    };
                    self.late = Some(Late {
                        request: r,
                        say_stopped,
                    });
                    self.other_task = true;
                    self.other_stop_requested = false;
                } else {
                    // Started elsewhere (no request id of ours): never the voice task, never
                    // spoken for, never listened for.
                    self.other_task = true;
                    self.other_stop_requested = false;
                }
            }
            TaskEvent::StartRefused { .. } | TaskEvent::NotReady => {
                if ours && matches!(self.phase, Phase::Starting { .. }) {
                    let line = match event {
                        TaskEvent::StartRefused { busy: true } => BUSY,
                        TaskEvent::NotReady => NOT_READY,
                        _ => COULD_NOT,
                    };
                    self.start_failed(out, line);
                }
            }
            TaskEvent::WaitingForApproval => {
                if !ours {
                    return;
                }
                if let Phase::TaskRunning { question, .. } = &mut self.phase {
                    if !*question {
                        *question = true;
                        if !self.stop_requested {
                            self.say(out, APPROVAL_ON_PHONE, UtteranceKind::Status);
                        }
                    }
                }
            }
            TaskEvent::ApprovalAnswered => {
                if !ours {
                    return;
                }
                if let Phase::TaskRunning { question, .. } = &mut self.phase {
                    *question = false;
                }
            }
            TaskEvent::FinishedOk { .. }
            | TaskEvent::FinishedInPart
            | TaskEvent::Failed
            | TaskEvent::Stopped => {
                if ours {
                    self.task_ended(out);
                    match event {
                        TaskEvent::FinishedOk { answer } => {
                            self.say_finished(out, answer.as_deref());
                        }
                        TaskEvent::FinishedInPart => {
                            self.say(out, DONE_IN_PART, UtteranceKind::Status);
                        }
                        TaskEvent::Stopped => self.say(out, STOPPED, UtteranceKind::Status),
                        _ => self.say(out, COULD_NOT, UtteranceKind::Status),
                    }
                } else if late {
                    let asked = self.late.take().is_some_and(|l| l.say_stopped)
                        || self.other_stop_requested;
                    self.other_ended();
                    if asked && event == TaskEvent::Stopped {
                        self.say(out, STOPPED, UtteranceKind::Status);
                    }
                } else if !stale {
                    let asked = self.other_stop_requested;
                    self.other_ended();
                    if asked && event == TaskEvent::Stopped {
                        self.say(out, STOPPED, UtteranceKind::Status);
                    }
                }
            }
        }
    }

    fn task_ended(&mut self, out: &mut Out) {
        self.stop_recognizer(out);
        self.phase = Phase::Idle;
        self.stop_requested = false;
        self.barge_in_retry_at = 0;
        self.pending_stop = None;
        self.other_task = false;
        self.late = None;
    }

    fn other_ended(&mut self) {
        self.other_task = false;
        self.other_stop_requested = false;
        self.late = None;
        self.pending_stop = None;
    }

    /// "Done." and, when the setting, the lock and the front allow it, the answer.
    fn say_finished(&mut self, out: &mut Out, answer: Option<&str>) {
        let answer = answer.map(clean_spoken).filter(|a| !a.is_empty());
        let Some(answer) = answer else {
            self.say(out, DONE, UtteranceKind::Status);
            return;
        };
        if self.locked || !self.active() {
            self.say(out, DONE_ANSWER_ON_PHONE, UtteranceKind::Status);
            return;
        }
        match self.settings.speak_answers {
            SpeakAnswers::Never => self.say(out, DONE, UtteranceKind::Status),
            SpeakAnswers::WhenUnlocked => match answer_line(&answer) {
                Some(line) => self.say(out, &line, UtteranceKind::Answer),
                None => self.say(out, DONE_ANSWER_ON_PHONE, UtteranceKind::Status),
            },
        }
    }

    // -----------------------------------------------------------------------------------
    // Speaking.
    // -----------------------------------------------------------------------------------

    fn say(&mut self, out: &mut Out, text: &str, kind: UtteranceKind) {
        // Not over a phone call, not into a request that is being listened for, and never a
        // line that holds the wake word (every line is composed here, so this only guards
        // against a mistake).
        let listening = matches!(self.phase, Phase::Listening(_));
        if self.interrupted || listening || contains_wake_word(text) {
            return;
        }
        if self.speaking.is_empty() {
            self.stream.line_begins();
        }
        let id = self.next_utterance;
        self.next_utterance = self.next_utterance.saturating_add(1);
        self.speaking.push(InFlight {
            id,
            words: word_list(text),
            kind,
            started_ms: self.now,
        });
        out.push(VoiceEffect::Speak {
            utterance_id: id,
            text: text.to_owned(),
            kind,
        });
    }

    fn on_speech_finished(&mut self, id: u64) {
        let Some(pos) = self.speaking.iter().position(|u| u.id == id) else {
            return;
        };
        let u = self.speaking.remove(pos);
        self.retire(u);
        if self.speaking.is_empty() {
            self.quiet_until = self.now.saturating_add(SPEAKING_TAIL_MS);
        }
    }

    /// A line has ended (finished, stopped or expired): into the echo memory; an answer opens
    /// the window in which heard text can only stop.
    fn retire(&mut self, u: InFlight) {
        if u.kind == UtteranceKind::Answer {
            self.answer_until = self
                .answer_until
                .max(self.now.saturating_add(ECHO_WINDOW_MS));
        }
        self.recent.push((u.words, self.now));
    }

    fn stop_speaking(&mut self, out: &mut Out) {
        if self.speaking.is_empty() {
            return;
        }
        out.push(VoiceEffect::StopSpeaking);
        let now = self.now;
        for u in std::mem::take(&mut self.speaking) {
            self.retire(u);
        }
        self.quiet_until = now.saturating_add(SPEAKING_TAIL_MS);
    }

    /// Jarvis speaks, or just stopped.
    fn quiet(&self) -> bool {
        !self.speaking.is_empty() || self.now < self.quiet_until
    }

    /// An answer is being read, or ended less than [`ECHO_WINDOW_MS`] ago.
    fn answer_window(&self) -> bool {
        self.now < self.answer_until
            || self
                .speaking
                .iter()
                .any(|u| u.kind == UtteranceKind::Answer)
    }

    fn speaking_answer(&self) -> bool {
        self.speaking
            .iter()
            .any(|u| u.kind == UtteranceKind::Answer)
    }

    /// The transcript is (part of) a line Jarvis is saying or just said.
    fn is_echo(&self, heard: &Utterance) -> bool {
        self.speaking
            .iter()
            .map(|u| &u.words)
            .chain(self.recent.iter().map(|(w, _)| w))
            .any(|spoken| contained_in(&heard.words, spoken))
    }

    // -----------------------------------------------------------------------------------
    // The phone and the audio session.
    // -----------------------------------------------------------------------------------

    fn on_lock(&mut self, out: &mut Out, locked: bool) {
        self.locked = locked;
        if !locked {
            return;
        }
        // Never an answer while locked, not even one that began before.
        if self.speaking_answer() {
            self.stop_speaking(out);
        }
        if matches!(self.phase, Phase::Listening(_)) {
            self.end_exchange(out, None);
        }
    }

    fn on_scene(&mut self, out: &mut Out, scene: AppScene) {
        self.scene = scene;
        if scene == AppScene::Active {
            self.owner_acts();
            return;
        }
        // An answer is read only while Jarvis is active (fixed phrases may finish).
        if self.speaking_answer() {
            self.stop_speaking(out);
        }
        if scene == AppScene::Inactive {
            // Covered: the microphone stays on (the stop words still work) but a hands-free
            // exchange starts nothing; push to talk is the owner's touch and goes on.
            if matches!(&self.phase, Phase::Listening(l) if !l.ptt) {
                self.end_exchange(out, None);
            }
            return;
        }
        if matches!(self.phase, Phase::Listening(_)) {
            self.end_exchange(out, None);
        }
        // With the owner's setting the stop words go on being heard over the voice task.
        if !self.can_listen() {
            self.stop_recognizer(out);
        }
    }

    /// Jarvis is active (in front and not covered).
    fn active(&self) -> bool {
        self.scene == AppScene::Active
    }

    /// The wake phrase works while other apps are used.
    fn listens_in_background(&self) -> bool {
        self.settings.wake_word && self.settings.listen_in_background
    }

    /// A request may be made and started without a touch: Jarvis is active, or in the
    /// background with the owner's setting on. Never while it is covered.
    fn hands_free(&self) -> bool {
        match self.scene {
            AppScene::Active => true,
            AppScene::Inactive => false,
            AppScene::Background => self.listens_in_background() && self.can_listen(),
        }
    }

    /// The owner came back to Jarvis, touched the microphone button or changed the voice
    /// settings: whatever kept voice off is tried anew. (When a call still has the audio
    /// session, it is refused.)
    fn owner_acts(&mut self) {
        self.interrupted = false;
        self.resume_blocked = false;
        self.session_retry = None;
        self.failed_starts = 0;
    }

    fn on_interruption(&mut self, out: &mut Out, began: bool, should_resume: bool) {
        if !began {
            // (One that has already ended with something the owner did is over: "do not go on"
            // says nothing about now.)
            if self.interrupted || should_resume {
                self.resume_blocked = !should_resume;
            }
            self.interrupted = false;
            self.session_retry = None;
            return;
        }
        self.session_is_gone(out);
        self.session_retry = first_retry(self.now);
    }

    /// The audio session could not be activated. It is asked for again as after an
    /// interruption; until then only the owner brings the microphone back.
    fn on_audio_refused(&mut self, out: &mut Out) {
        self.may_go_on &= self.went_on;
        let before = self.asked_again.take();
        self.session_is_gone(out);
        if let Some((interrupted, resume_blocked)) = before {
            self.interrupted = interrupted;
            self.resume_blocked = resume_blocked;
        } else {
            self.interrupted = false;
            self.resume_blocked = true;
            self.session_retry = first_retry(self.now);
        }
    }

    /// The microphone is gone, and no interruption was reported that could end: only the owner
    /// brings it back. (The audio session is still Jarvis's; `reconcile` gives it up.)
    fn on_microphone_lost(&mut self, out: &mut Out) {
        if self.interrupted {
            return;
        }
        if matches!(self.phase, Phase::Listening(_)) {
            self.end_exchange(out, None);
        }
        self.resume_blocked = true;
        self.session_retry = None;
    }

    /// Asks for the audio session again when it is time: `reconcile` then starts what listens.
    fn ask_for_the_session_again(&mut self) {
        let Some((at, times)) = self.session_retry else {
            return;
        };
        if !(self.interrupted || self.resume_blocked) {
            // It is there.
            self.session_retry = None;
        } else if self.now >= at && self.may_ask_again() && !self.locked && self.would_listen() {
            let next = times.saturating_add(1);
            self.session_retry = SESSION_RETRY_MS
                .get(next)
                .map(|after| (self.now.saturating_add(*after), next));
            self.asks_again = true;
            self.asked_again = Some((self.interrupted, self.resume_blocked));
            self.interrupted = false;
            self.resume_blocked = false;
        }
    }

    /// The audio session may be asked for by itself: Jarvis is in front, or something took it
    /// behind another app from what listened there.
    fn may_ask_again(&self) -> bool {
        self.active() || (self.scene == AppScene::Background && self.may_go_on)
    }

    /// Behind another app iOS lets a microphone go on but not start. So with the owner's setting
    /// for other apps it is not given up between two listens (a try is due), in front neither: the
    /// owner may leave Jarvis in that moment.
    fn keeps_the_microphone(&self) -> bool {
        self.audio_active && self.listens_in_background() && self.can_listen()
    }

    /// Nothing listens for the wake phrase that the owner has switched on, and no try is due.
    fn waits_for_the_owner(&self) -> bool {
        let blocked = self.resume_blocked && self.session_retry.is_none();
        let closed =
            self.scene == AppScene::Background && self.listens_in_background() && !self.may_go_on;
        self.settings.wake_word && self.mic == Mic::Off && (blocked || closed)
    }

    /// Nothing listens for the wake phrase that the owner has switched on, and the next try comes
    /// by itself.
    fn tries_again(&self) -> bool {
        let session = self.session_retry.is_some() && self.may_ask_again();
        let wake = self.can_listen() && self.now < self.wake_retry_at;
        self.settings.wake_word && self.mic == Mic::Off && !self.locked && (session || wake)
    }

    /// The system has taken the audio session, or does not give it.
    fn session_is_gone(&mut self, out: &mut Out) {
        self.interrupted = true;
        // A Listening exchange cut by an interruption is discarded, never started later.
        if matches!(self.phase, Phase::Listening(_)) {
            self.end_exchange(out, None);
        }
        self.stop_recognizer(out);
        if self.mic == Mic::Wake {
            out.push(VoiceEffect::DisarmWakeWord);
            self.mic = Mic::Off;
        }
        self.stop_speaking(out);
        // The system deactivated the session.
        self.audio_active = false;
    }

    fn on_settings(&mut self, out: &mut Out, settings: VoiceSettings) {
        self.settings = settings;
        self.owner_acts();
        if settings.speak_answers == SpeakAnswers::Never && self.speaking_answer() {
            self.stop_speaking(out);
        }
        // Hands-free off: an open hands-free exchange is discarded (nothing starts at its
        // endpoint). Push to talk is the owner's touch and goes on.
        if !settings.wake_word {
            if let Phase::Listening(l) = &self.phase {
                if !l.ptt {
                    self.end_exchange(out, None);
                }
            }
        }
    }

    /// The microphone may run at all.
    fn can_listen(&self) -> bool {
        (self.scene != AppScene::Background || (self.listens_in_background() && self.may_go_on))
            && !self.locked
            && !self.interrupted
            && !self.resume_blocked
    }

    /// While a task started elsewhere runs, the wake phrase alone does not open an exchange
    /// on the wake word's stream (only "Jarvis, stop" acts).
    fn other_task_blocks_listening(&self) -> bool {
        self.other_task
    }

    /// With the audio session something would listen by itself now: the wake word, or the
    /// barge-in recogniser.
    fn would_listen(&self) -> bool {
        let wake = self.settings.wake_word && self.now >= self.wake_retry_at;
        match self.phase {
            Phase::Idle => wake,
            Phase::Confirming { .. } => wake && self.other_task,
            Phase::Listening(_) => false,
            Phase::Starting { .. } | Phase::TaskRunning { .. } => {
                !self.other_task && self.now >= self.barge_in_retry_at
            }
        }
    }

    /// Brings the wake word, the barge-in recogniser and the audio session in line with the
    /// state. The activation goes first, the deactivation last.
    fn reconcile(&mut self, out: &mut Out) {
        // The stop words are listened for only while something can be stopped.
        let nothing_to_stop = !self.other_task && self.speaking.is_empty();
        let may_check = self.phase == Phase::Idle || self.row_waits_while_another_runs();
        if !(self.settings.wake_word && self.can_listen() && may_check)
            || (nothing_to_stop && self.check.is_some_and(|c| c.stops_only))
        {
            self.close_check(out);
        }
        let wake_wanted = self.settings.wake_word
            && self.can_listen()
            && self.now >= self.wake_retry_at
            && match &self.phase {
                Phase::Idle => self.check.is_none(),
                // An exchange the wake word's own stream opened goes on on that stream.
                Phase::Listening(l) => !l.ptt && self.mic == Mic::Wake,
                // A row waits for a touch: nothing is listened for, but "Jarvis, stop" while
                // a task started elsewhere runs.
                Phase::Confirming { .. } => self.other_task && self.check.is_none(),
                Phase::Starting { .. } | Phase::TaskRunning { .. } => false,
            };
        // Barge-in listens for the voice task only: not while what runs is another task.
        let task_phase = matches!(
            self.phase,
            Phase::Starting { .. } | Phase::TaskRunning { .. }
        );
        let barge_in_wanted = task_phase && self.can_listen() && !self.other_task;
        if self.mic == Mic::Wake && !wake_wanted {
            out.push(VoiceEffect::DisarmWakeWord);
            self.mic = Mic::Off;
        }
        // The recogniser runs only for a request (Listening), for barge-in, or after a report
        // of the wake-word engine.
        let recognizer_wanted = match self.phase {
            Phase::Listening(_) => self.can_listen(),
            Phase::Starting { .. } | Phase::TaskRunning { .. } => barge_in_wanted,
            Phase::Idle | Phase::Confirming { .. } => self.check.is_some(),
        };
        if self.mic == Mic::Recognizer && !recognizer_wanted {
            out.push(VoiceEffect::StopRecognizer);
            self.mic = Mic::Off;
        }
        if self.mic == Mic::Off {
            if wake_wanted && !matches!(self.phase, Phase::Listening(_)) {
                out.push(VoiceEffect::ArmWakeWord);
                self.mic = Mic::Wake;
            } else if barge_in_wanted && self.now >= self.barge_in_retry_at {
                // Barge-in while the voice-started task starts and runs: only the stop
                // words act.
                out.push(VoiceEffect::StartRecognizer);
                self.mic = Mic::Recognizer;
            }
        }
        let audio_wanted =
            self.mic != Mic::Off || !self.speaking.is_empty() || self.keeps_the_microphone();
        if audio_wanted && !self.audio_active && !self.interrupted {
            let effect = if self.asks_again {
                VoiceEffect::RetryAudioSession
            } else {
                self.asked_again = None;
                VoiceEffect::ActivateAudioSession
            };
            out.0.insert(0, effect);
            self.audio_active = true;
            self.went_on = self.may_go_on;
        } else if !audio_wanted && self.audio_active {
            out.push(VoiceEffect::DeactivateAudioSession);
            self.audio_active = false;
        }
        let taken = self.interrupted || self.session_retry.is_some();
        let open = (self.audio_active && !self.resume_blocked) || (self.may_go_on && taken);
        self.may_go_on = self.listens_in_background()
            && !self.locked
            && open
            && (self.scene != AppScene::Background || self.may_go_on);
    }
}

/// The audio session was lost at `now`.
fn first_retry(now: u64) -> Option<(u64, usize)> {
    SESSION_RETRY_MS
        .first()
        .map(|after| (now.saturating_add(*after), 0))
}

fn show(text: &str, is_final: bool, needs_confirm: bool, endpointed: bool) -> VoiceEffect {
    VoiceEffect::ShowTranscript {
        text: text.to_owned(),
        is_final,
        needs_confirm,
        endpointed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Both checks stand behind another one (named in each test). They are tested directly:
    // the day the outer check changes, they must hold alone.

    /// Hidden by `on_final` (nothing goes on while an answer echoes) and by
    /// `on_request_heard` (nothing while Jarvis is covered).
    #[test]
    fn a_spoken_request_starts_nothing_while_an_answer_echoes_or_jarvis_is_covered() {
        for (echoes, covered) in [(true, false), (false, true), (true, true), (false, false)] {
            let mut s = VoiceSession::new(VoiceSettings {
                wake_word: true,
                ..VoiceSettings::default()
            });
            s.now = 1_000;
            if echoes {
                s.answer_until = 2_000;
            }
            if covered {
                s.scene = AppScene::Inactive;
            }
            let mut out = Out::default();
            s.handle_request(&mut out, "order a pizza", false, false);
            let starts = out
                .0
                .iter()
                .any(|e| matches!(e, VoiceEffect::StartTask { .. }));
            assert_eq!(starts, !echoes && !covered, "{echoes} {covered}");
        }
    }

    /// Hidden by `quiet`, which every caller asks first: Jarvis speaks.
    #[test]
    fn an_answer_that_is_being_read_counts_as_its_echo() {
        let mut s = VoiceSession::new(VoiceSettings::default());
        let mut out = Out::default();
        s.say(&mut out, "It is 21 degrees.", UtteranceKind::Answer);
        assert!(s.answer_window());
        let mut s = VoiceSession::new(VoiceSettings::default());
        s.say(&mut out, STOPPED, UtteranceKind::Status);
        assert!(!s.answer_window());
    }
}
