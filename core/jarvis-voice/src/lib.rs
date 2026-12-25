//! Voice for the Jarvis core: "Hey Jarvis, <request>" starts a task hands-free, Jarvis says
//! short status lines aloud, and "Jarvis, stop" stops it.
//!
//! Like the rest of the core this crate is **sans-IO**: [`VoiceSession`] is a state machine
//! the shell drives. Every input is a [`VoiceEvent`] with the shell's monotonic `now_ms`;
//! every output is a list of [`VoiceEffect`]s the shell carries out in order (start the
//! recogniser, speak a line, start a task). No clock, no IO, no threads, no randomness.
//! Every public entry point is total: no input panics.
//!
//! The adversary is what is on the screen **and what the phone or the room plays as
//! audio**: a video, a call on speaker, a web page read aloud, another person. The
//! microphone cannot tell the owner's voice from these. So:
//!
//! 1. A task started by voice without a touch is [`jarvis_proto::TaskOrigin::Voice`]: not
//!    the owner's words for any gate (as strict as a remote device's request). A transcript
//!    the owner confirmed by touch is `Phone`.
//! 2. A spoken word never approves anything. While a question is pending, voice can only
//!    stop the task or is ignored; there is no spoken "yes".
//! 3. "Stop", "cancel", "never mind", "abort" always work after the wake phrase, and
//!    without it while Jarvis speaks or a voice exchange is open (barge-in). In a stop
//!    context (the voice task starts or runs, or another task runs and the wake word's
//!    stream listens) they are read on the transcript's words not read yet: a wake phrase
//!    right before a stop phrase anywhere stops ("…the weather. Jarvis, stop", "Jarvis,
//!    stop the music"), at once when other words surround it; a transcript made only of
//!    stop and wake phrases ("Stop, stop!", "Stop, Jarvis!") stops where a bare stop may,
//!    on a final or once its words have not changed for [`ENDPOINT_SILENCE_MS`]. A bare
//!    stop inside other speech never stops. A stop acts once; words heard before the stop
//!    context began are not read as its stop. A line Jarvis says ends at once at any stop
//!    phrase that is not its own. A recogniser that fails during the task is started
//!    again as often as it fails. What a recogniser does with its text after a pause (some
//!    start it over, some keep everything) changes nothing: the words are cut at the
//!    pauses.
//! 4. Jarvis does not hear itself: while it speaks and for [`SPEAKING_TAIL_MS`] after,
//!    transcripts are ignored except the stop words, and a transcript contained in what it
//!    is saying or just said is ignored. While it reads a (model-written) answer and for
//!    [`ECHO_WINDOW_MS`] after, heard text can only stop: no task starts and no listening
//!    exchange opens. Its words, which the microphone hears without headphones, are left out
//!    before the stop words and the wake phrase are looked for. No line Jarvis says contains
//!    the wake phrase.
//! 5. What is spoken is an output to the room: fixed phrases ([`phrases`]); the task's
//!    answer only when [`SpeakAnswers::WhenUnlocked`] allows it, the phone is unlocked and
//!    Jarvis is active ([`AppScene::Active`]), cleaned and capped ([`answer_line`]).
//!    While Jarvis is covered ([`AppScene::Inactive`]) a hands-free request starts nothing
//!    and gets no reply; the stop words still work.
//! 6. Nothing starts from a partial transcript: only a final one, the endpoint timeout over
//!    the last partial (marked `endpointed`), or a transcript confirmed by touch. A
//!    transcript over [`MAX_TRANSCRIPT_CHARS`], or over [`MAX_PARSE_CHARS`] once its
//!    whitespace is collapsed, is refused, never cut. Words that could start nothing when
//!    they were said (another task ran, an answer echoed, Jarvis was covered, their
//!    exchange was over) never start anything later: the recognition that heard them is
//!    replaced before the wake phrase counts again.
//! 7. The wake phrase is off by default; push to talk works without it and, by default,
//!    shows the transcript for a touch on Start before anything runs. That row holds
//!    everything heard between the two taps, whatever the recogniser did with its text, and
//!    it is there again when the recogniser fails or the start is refused.
//! 8. While a task started elsewhere runs, a voice request is answered "I am busy." and
//!    nothing starts (a dictated one waits on the row); the stop words still stop it.
//! 9. Every `StartTask` carries a fresh request id; only a start the shell reports with it
//!    ([`VoiceEvent::RequestTask`]) is the voice task. A start without it is another task
//!    (never spoken for, never listened for); a late start of an earlier request is
//!    stopped.
//! 10. With [`VoiceSettings::listen_in_background`] the wake phrase also works while other
//!     apps are used. Never while the phone is locked, never while the audio session is
//!     interrupted; the origin, the one-task rule and the stop words are the same. Behind
//!     another app listening goes on and never begins, because iOS opens no microphone there: so
//!     with that setting the audio session is kept from one listen to the next, in front already
//!     ([`VoiceStatus::keeps_microphone`]), a row that waits for Start does not stop the wake
//!     phrase, and what is gone behind another app waits for the owner
//!     ([`VoiceStatus::needs_owner`]). After a call it is asked for again there, because iOS may
//!     let what it interrupted go on.
//! 11. The wake-word engine reports the phrase without words ([`VoiceEvent::WakeDetected`]).
//!     When it is sure the exchange opens at once, and the recogniser hears what follows the
//!     phrase. When it is not, the recogniser hears the phrase too and must find the name in
//!     it, within [`PHRASE_CHECK_MS`]; until then no cue is played and nothing is shown. While
//!     a task started elsewhere runs, or Jarvis speaks, only the stop words are read, for at
//!     most [`LISTEN_NO_SPEECH_MS`].
//! 12. Nothing that takes the microphone away switches voice off for good, and nothing that
//!     cannot listen is tried for ever. An interruption is over when its end is reported,
//!     when the owner comes back or touches something, or when the audio session can be had
//!     again ([`VoiceEffect::RetryAudioSession`], at [`SESSION_RETRY_MS`]). A wake word that
//!     fails [`MAX_FAILED_STARTS`] times within [`FAILED_START_MS`] of its start waits for the
//!     owner, and the phone shows why ([`VoiceEffect::ListeningFailed`]).
//! 13. The owner can try whether the wake phrase is heard ([`VoiceEvent::TryWakeWord`]): each
//!     time it is reported, clearly heard or not ([`VoiceEffect::WakeWordHeard`]), and nothing
//!     that is said meanwhile starts, stops or shows anything, then or later.
//!
//! See `docs/ARCHITECTURE.md`, section *Voice*, for the state machine and the residuals.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod echo;
pub mod parse;
pub mod phrases;
mod session;
mod stream;
mod types;

pub use parse::{
    contains_wake_word, only_stop_words, parse_after_report, parse_reported, parse_utterance,
    stop_follows, wake_then_stop, Utterance, MAX_PARSE_CHARS, MAX_TRANSCRIPT_CHARS, STOP_PHRASES,
    WAKE_PHRASES,
};
pub use phrases::{answer_line, clean_spoken, MAX_SPOKEN_ANSWER_CHARS};
pub use session::{
    VoiceSession, ECHO_WINDOW_MS, ENDPOINT_SILENCE_MS, FAILED_START_MS, LISTEN_NO_SPEECH_MS,
    MAX_FAILED_STARTS, MAX_REQUEST_CHARS, MAX_SPEAKING_MS, MAX_UTTERANCE_MS, PHRASE_CHECK_MS,
    SESSION_RETRY_MS, SPEAKING_TAIL_MS, START_TIMEOUT_MS, TRIAL_MS, WAKE_RETRY_MS,
};
pub use types::{
    AppScene, CueKind, SpeakAnswers, TaskEvent, UtteranceKind, VoiceEffect, VoiceEvent, VoicePhase,
    VoiceSettings, VoiceStatus,
};
