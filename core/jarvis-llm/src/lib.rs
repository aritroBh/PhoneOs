//! The engine that runs a language model inside the Jarvis app.
//!
//! [`LocalModel`] opens one model file and answers one request at a time. A request is what
//! the core asks for at every step: a system prompt that is identical at every step, what was
//! said before, a user part, and the grammar the reply must follow.
//!
//! * The system prompt is evaluated once and reused at every later step (`engine.rs`).
//! * The reply follows the grammar and ends when the grammar is complete (`sampler.rs`).
//! * The user part holds text from the screen. Nothing in it can become a control token
//!   (`prompt.rs`).
//! * A call can be cancelled at any point, also in the middle of a long prompt (`calls.rs`).
//! * While Jarvis is in the background, calls wait so that the app stays under a limit on
//!   processor time: iOS would end it otherwise (`pace.rs`).
//!
//! # Why the processor and not the GPU
//!
//! Jarvis runs in the background while it drives another app, and iOS refuses GPU work from
//! an app in the background. So the engine uses llama.cpp's processor code only; Metal is
//! switched off where the library is built (`jarvis-ffi/scripts/build-xcframework.sh`) and
//! nothing is ever offered to a GPU.
//!
//! # With and without llama.cpp
//!
//! llama.cpp is compiled in with the feature `llama`. Without it the whole interface is there
//! and [`LocalModel::open`] fails with [`LlmError::NotBuiltIn`], so callers and their tests
//! build anywhere.

#![warn(missing_docs)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]
// Without llama.cpp only the tests use the engine.
#![cfg_attr(not(any(test, feature = "llama")), allow(dead_code))]

mod backend;
mod calls;
#[cfg(feature = "llama")]
mod clock;
mod engine;
#[cfg(test)]
mod fake;
mod forced;
#[cfg(feature = "fuzz")]
#[doc(hidden)]
pub mod fuzz;
mod gbnf;
#[cfg(feature = "llama")]
mod llama;
mod model;
mod pace;
mod processor;
mod prompt;
mod sampler;
mod template;
mod types;

pub use calls::Beat;
pub use forced::asked_for;
pub use model::{built_in, LocalModel};
pub use types::{
    CpuLimit, CpuScope, LlmError, MemoryNeed, ModelInfo, ModelOptions, Phase, PrefixReuse,
    Progress, Reply, Request, Stop, Template, Turn,
};
