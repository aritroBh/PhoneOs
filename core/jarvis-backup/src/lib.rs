//! The owner's backup: one file that takes skills, workflows, learned routines, rules and, when
//! asked for, past tasks from one installation of Jarvis to the next.
//!
//! A new signing account gives Jarvis a new bundle id, and iOS then starts it with empty
//! storage. The file is how the owner takes their things along, and a copy for when the phone
//! breaks.
//!
//! - `format`: the bytes, their versions and checksums; making and reading a file.
//! - `crypt`: from a passphrase to an encrypted file (Argon2id, ChaCha20-Poly1305).
//! - `part`: the kinds of parts, their versions and size limits. What has no kind can be in no
//!   file: keys, paired devices, pictures, the model, the apps the owner allowed.
//! - `collect`: what goes into a file from the phone's stores, and what of them stays out.
//! - `restore`: what a file changes on a phone. A file is read as if somebody else had made it.
//!
//! The settings and the past tasks are the shell's types: this crate carries them as checked
//! JSON (size, number of values, depth) and `JarvisKit` reads them.
//!
//! Like the rest of the core: no IO, no clock, no randomness of its own (the shell passes
//! random bytes), no panics.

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

pub mod collect;
pub mod crypt;
pub mod error;
pub mod format;
pub mod part;
pub mod restore;
mod routine;
mod scan;

pub use collect::{collect, Collected, LeftOut, Phone, Why};
pub use crypt::{passphrase_problem, Cost, MIN_ENTROPY_LEN, MIN_PASSPHRASE_CHARS};
pub use error::{BackupError, PassphraseProblem};
pub use format::{
    open, peek, seal, Contents, Made, Peek, Protection, FORMAT_VERSION, MAX_BODY_BYTES,
    MAX_FILE_BYTES,
};
pub use part::{Part, PartKind};
pub use restore::{Backup, Fate, Merged, Plan, RoutineLine, SkillLine, Take, WorkflowLine};
