//! What goes into and comes out of a [`crate::VoiceSession`].

use jarvis_proto::TaskOrigin;

/// When the task's answer text (which can hold screen content) may be read aloud.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeakAnswers {
    /// Never (the default): Jarvis says "Done." and the answer stays on the phone.
    #[default]
    Never,
    /// While the phone is unlocked. Never while it is locked, in any setting.
    WhenUnlocked,
}

/// The owner's voice settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceSettings {
    /// Listen for the wake phrase ("Hey Jarvis"). Off by default; push to talk works
    /// without it.
    pub wake_word: bool,
    /// When the answer is read aloud.
    pub speak_answers: SpeakAnswers,
    /// Push to talk shows the transcript and waits for a touch on Start, which starts it as
    /// the owner's words (`TaskOrigin::Phone`). On by default. Off, a push-to-talk request
    /// starts without a touch, as `TaskOrigin::Voice`.
    pub confirm_push_to_talk: bool,
    /// With the wake phrase on: keep listening for it while other apps are used
    /// ([`AppScene::Background`]). Off by default. Never while the phone is locked or the
    /// audio session is interrupted.
    pub listen_in_background: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            wake_word: false,
            speak_answers: SpeakAnswers::Never,
            confirm_push_to_talk: true,
            listen_in_background: false,
        }
    }
}

/// What the shell reports about the task Jarvis runs (whoever started it). Which task it is
/// travels beside it: [`VoiceEvent::RequestTask`] for the task of a voice request (the id
/// of its [`VoiceEffect::StartTask`]), [`VoiceEvent::Task`] for any other task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskEvent {
    /// A task started. Only a start reported with the id of the request the core waits for
    /// is the voice task; any other start is a task started elsewhere (Ask, a workflow, a
    /// paired device), and a late start of an earlier voice request is stopped.
    Started,
    /// The shell refused [`VoiceEffect::StartTask`]; `busy` when another task or a workflow
    /// holds the slot.
    StartRefused {
        /// Something else runs.
        busy: bool,
    },
    /// The shell looked before the start of [`VoiceEffect::StartTask`]'s task and found that
    /// something it needs is missing (the runner, a model). Nothing of it ran, and the phone
    /// shows what is missing. Like [`Self::StartRefused`], with words of its own.
    NotReady,
    /// The task waits for the owner's approval or answer on the phone.
    WaitingForApproval,
    /// That question was answered or withdrawn (on the phone; never by voice).
    ApprovalAnswered,
    /// The task finished well. `answer` is its summary (it can hold screen content).
    FinishedOk {
        /// The model's final answer, if any.
        answer: Option<String>,
    },
    /// A workflow is over, and at least one of its steps failed.
    FinishedInPart,
    /// The task ended without doing what was asked.
    Failed,
    /// The task was stopped (by voice, the Stop button or a paired device).
    Stopped,
}

/// One input to [`crate::VoiceSession::step`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceEvent {
    /// The wake-word engine (`jarvis-wake`) heard the phrase; it has no text. The recogniser is
    /// started. Where the recogniser itself is the wake word, its transcripts arrive as
    /// [`Self::PartialTranscript`]/[`Self::FinalTranscript`] while the wake word is armed
    /// instead.
    WakeDetected {
        /// The engine can be believed alone, and the shell gives the recogniser the sound from
        /// the end of the phrase on: all it writes is the request. Otherwise it gives the sound
        /// from shortly before the phrase on, and nothing opens before the name is in the
        /// recogniser's text too.
        sure: bool,
    },
    /// The mic button: pressed starts listening, released ends the request.
    PushToTalk {
        /// `true` on press, `false` on release.
        pressed: bool,
    },
    /// A partial transcript from the listening stream (the recogniser or the wake word).
    PartialTranscript {
        /// The text so far.
        text: String,
    },
    /// The final transcript of one utterance. After it the recogniser has stopped by itself
    /// (the wake word keeps listening).
    FinalTranscript {
        /// The whole utterance.
        text: String,
    },
    /// The recogniser or the wake word failed; it is not listening any more.
    RecognizerFailed {
        /// Why, as the system says it (never spoken; see [`VoiceEffect::ListeningFailed`]).
        reason: String,
    },
    /// An utterance from [`VoiceEffect::Speak`] ended (finished, or stopped).
    SpeechFinished {
        /// Its id.
        utterance_id: u64,
    },
    /// Time passed (the shell ticks a few times a second while voice is on).
    Tick,
    /// What a task that is not a voice request's did (Ask, a workflow, a paired device):
    /// the shell has no request id for it.
    Task(TaskEvent),
    /// What the task the shell started for [`VoiceEffect::StartTask`] `request` did. The shell
    /// passes the id through from the effect to every event of that task; a start the
    /// shell made for anything else is reported as [`Self::Task`].
    RequestTask {
        /// The `request` of the `StartTask` this task was started for.
        request: u64,
        /// What it did.
        event: TaskEvent,
    },
    /// The phone locked or unlocked.
    LockChanged {
        /// Locked now.
        locked: bool,
    },
    /// Jarvis came to the front or left it: `true` is [`AppScene::Active`], `false`
    /// [`AppScene::Background`] (a shell that knows the covered state sends
    /// [`Self::SceneChanged`]). In the background Jarvis listens only with
    /// [`VoiceSettings::listen_in_background`].
    ForegroundChanged {
        /// In front now.
        active: bool,
    },
    /// Jarvis's scene: active, covered (inactive) or in the background.
    SceneChanged {
        /// The scene now.
        scene: AppScene,
    },
    /// The audio session was interrupted (a phone call, Siri, an alarm) or the interruption
    /// ended.
    AudioInterrupted {
        /// `true` when it began, `false` when it ended.
        began: bool,
        /// On the end: the system says Jarvis may resume.
        should_resume: bool,
    },
    /// The audio session could not be activated: nothing listens and nothing is said.
    AudioRefused,
    /// The microphone stopped by itself and could not be started again where Jarvis is now (behind
    /// another app iOS refuses that), without an interruption being reported.
    MicrophoneLost,
    /// The audio route changed (headphones unplugged): speaking stops.
    RouteChanged,
    /// The owner changed the voice settings.
    SettingsChanged(VoiceSettings),
    /// The owner touched Start on the transcript row (possibly after editing it).
    TranscriptConfirmed {
        /// The text as it stands in the row.
        text: String,
    },
    /// The owner dismissed the transcript row.
    TranscriptDiscarded,
    /// "Try it": the owner wants to see whether the wake phrase is heard. While it goes on
    /// ([`VoiceStatus::trying`]) the phrase is reported ([`VoiceEffect::WakeWordHeard`]), and
    /// nothing that is heard starts, stops or shows anything, then or later.
    TryWakeWord {
        /// Begin (when [`VoiceStatus::can_try`]), or end.
        on: bool,
    },
}

/// Where Jarvis is on the screen, as the shell's scene reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppScene {
    /// In front and not covered: hands-free requests start, answers may be read.
    #[default]
    Active,
    /// In front but covered (a permission alert, Control Centre, Notification Centre, the
    /// App Switcher): the microphone stays on and the stop words still work, but the wake
    /// phrase gets no exchange (nothing is said, nothing starts), no new push to talk opens,
    /// a confirmation does not start, and no answer is read. A push-to-talk exchange already
    /// open goes on to its row.
    Inactive,
    /// In the background: nothing listens, unless the owner's setting
    /// [`VoiceSettings::listen_in_background`] says otherwise. Then the wake phrase, its
    /// request and the stop words work as in front; no answer is read.
    Background,
}

/// The sound played when Jarvis starts listening for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueKind {
    /// Listening for a request.
    Listening,
    /// Listening ended without a request.
    Ended,
}

/// What a spoken line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UtteranceKind {
    /// One of the fixed status phrases.
    Status,
    /// Holds (part of) the task's answer.
    Answer,
}

/// One output of [`crate::VoiceSession::step`], carried out by the shell in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceEffect {
    /// Start listening for the wake phrase.
    ArmWakeWord,
    /// Stop listening for the wake phrase.
    DisarmWakeWord,
    /// Start one recognition (one utterance; it ends with a final transcript).
    StartRecognizer,
    /// End the audio of the current recognition and deliver its final transcript (push to
    /// talk released).
    FinishRecognizer,
    /// Cancel the current recognition (no more transcripts from it).
    StopRecognizer,
    /// Play a cue.
    PlayCue(CueKind),
    /// Say `text` aloud.
    Speak {
        /// Id echoed by [`VoiceEvent::SpeechFinished`].
        utterance_id: u64,
        /// What to say (composed by the core; never contains the wake phrase).
        text: String,
        /// Status or answer.
        kind: UtteranceKind,
    },
    /// Stop everything being said.
    StopSpeaking,
    /// Show the transcript on the phone.
    ShowTranscript {
        /// The words.
        text: String,
        /// It is the request (not a partial).
        is_final: bool,
        /// The row waits for the owner's touch on Start (push to talk).
        needs_confirm: bool,
        /// The request is the last partial taken at the endpoint timeout, not a final
        /// transcript from the recogniser.
        endpointed: bool,
    },
    /// Remove the transcript row.
    ClearTranscript,
    /// Start a task through the shell's one task entry.
    StartTask {
        /// The request.
        text: String,
        /// `Voice` without a touch, `Phone` for a transcript the owner confirmed.
        origin: TaskOrigin,
        /// A fresh id (never reused in a session): the shell reports every event of the
        /// task it starts for this as [`VoiceEvent::RequestTask`] with it.
        request: u64,
    },
    /// Stop the running task (the same path as the Stop button).
    StopTask,
    /// Activate the audio session (before any listening or speaking). When that fails:
    /// [`VoiceEvent::AudioRefused`].
    ActivateAudioSession,
    /// The same, tried again after it was taken or refused. Nobody has touched anything, so it
    /// is refused while another app plays sound.
    RetryAudioSession,
    /// Deactivate it (nothing listens or speaks).
    DeactivateAudioSession,
    /// Jarvis cannot listen: show why until [`VoiceEffect::ListeningWorks`]. The wake word is
    /// not armed again before the owner does something; the stop words of a task that runs are
    /// tried again for as long as it does.
    ListeningFailed {
        /// The reason of [`VoiceEvent::RecognizerFailed`].
        reason: String,
    },
    /// What [`VoiceEffect::ListeningFailed`] said is over: Jarvis listens.
    ListeningWorks,
    /// The wake phrase was heard while the owner tries it.
    WakeWordHeard {
        /// Clearly. When not, Jarvis would look for the words in the sound before it listens
        /// ([`VoiceEvent::WakeDetected`]).
        sure: bool,
    },
}

/// Where a voice exchange stands (for the shell's UI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoicePhase {
    /// No exchange open.
    Idle,
    /// Listening for a request.
    Listening,
    /// A push-to-talk transcript waits for the owner's touch.
    Confirming {
        /// The transcript shown.
        text: String,
    },
    /// A task was asked for and has not started yet.
    Starting,
    /// The task voice started runs.
    TaskRunning {
        /// It waits for an answer on the phone.
        question_pending: bool,
    },
}

/// A summary of the session for the shell's UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceStatus {
    /// The exchange.
    pub phase: VoicePhase,
    /// The wake word listens.
    pub wake_armed: bool,
    /// The recogniser runs.
    pub recognizing: bool,
    /// Something is being said.
    pub speaking: bool,
    /// A task started elsewhere runs.
    pub other_task_running: bool,
    /// The audio session is interrupted.
    pub interrupted: bool,
    /// The microphone stays switched on, also while nothing listens for a moment: with the
    /// owner's setting for other apps ([`VoiceSettings::listen_in_background`]), because behind
    /// another app iOS lets it go on and never lets it start.
    pub keeps_microphone: bool,
    /// The wake word is on, nothing listens for it, and nothing will by itself: only when the
    /// owner is back in Jarvis, touches the microphone button or changes the voice settings.
    pub needs_owner: bool,
    /// The wake word is on, nothing listens for it, and it is tried again by itself soon.
    pub tries_again: bool,
    /// The wake word can be tried now ([`VoiceEvent::TryWakeWord`]).
    pub can_try: bool,
    /// The owner tries it.
    pub trying: bool,
}
