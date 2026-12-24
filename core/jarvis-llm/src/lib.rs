//! The engine that runs a language model inside the Jarvis app.
//!
//! [`LocalModel`] opens one model file and answers one request at a time. A request is what
//! the core asks for at every step: a system prompt that is identical at every step, a user
//! part, and the grammar the reply must follow.
//!
//! This build has no inference library in it: [`LocalModel::open`] fails with
//! [`LlmError::NotBuiltIn`] and [`built_in`] is false. The interface is complete, so callers
//! can be written and tested against it.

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

mod model;
mod types;

pub use model::{built_in, LocalModel};
pub use types::{LlmError, ModelInfo, ModelOptions, PrefixReuse, Reply, Request, Stop, Template};
