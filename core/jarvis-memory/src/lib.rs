//! Memory for the Jarvis core: learned flows (record and replay), user profile, task log and
//! versioned JSON persistence of the [`MemoryStore`].
//!
//! The crate does no IO and reads no clock: timestamps are passed in, and the shell persists
//! the JSON bytes produced by [`MemoryStore::to_json`].
//!
//! Learned flows are decided in two places: what a run teaches in [`Recorder::finish`], and
//! what is done again in [`Replayer::next_on`]. [`words`] splits requests and labels into
//! words, [`intent`] makes keys of them, `request` reads what a request asks for, `private`
//! finds what must not be kept, [`look`] compares screens without keeping their text, and
//! [`describe`] tells the owner what a routine does.

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod describe;
pub mod flow;
pub mod intent;
pub mod log;
pub mod look;
mod private;
pub mod profile;
pub mod recorder;
pub mod replayer;
mod request;
pub mod store;
pub mod words;

pub use flow::{flow_id, fnv1a64, Bindings, Flow, FlowAction, FlowStep, FlowText, MAX_FLOW_TEXT};
pub use intent::{intent_key, match_slotted, renormalize_key, EQUIVALENT_PHRASES, FILLER_PHRASES};
pub use log::{LogEntry, LogStep, TaskLog};
pub use look::{Around, Look, Site};
pub use private::{kept_task, KeptTask};
pub use profile::{
    placeholder_key, profile_placeholder, Profile, ProfileField, PLACEHOLDER_CLOSE,
    PLACEHOLDER_OPEN, PLACEHOLDER_PREFIX,
};
pub use recorder::{RecordedStep, Recorder};
pub use replayer::{Divergence, Next, Replayer};
pub use request::{asks_for_a_deed, Request};
pub use store::{
    FlowStore, MemoryError, MemoryStore, UpsertOutcome, MAX_APPROVED_APPS, MAX_BUNDLE_ID_LEN,
    MAX_STORED_VALUES, SCHEMA_VERSION,
};
