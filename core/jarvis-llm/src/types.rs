//! What goes in and out of the engine.

use thiserror::Error;

/// How the system and user texts are wrapped into the prompt the model was trained on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Template {
    /// Recognise the template from the model file's own chat template. A file whose template
    /// is none of the ones below is [`LlmError::Unsupported`].
    FromFile,
    /// `<|im_start|>` turns (Qwen3 Instruct and many others).
    ChatMl,
    /// `<|im_start|>` turns with an empty thinking block written into the reply's start, for
    /// models that think unless told not to (Qwen3.5).
    ChatMlNoThink,
    /// `<start_of_turn>` turns (Gemma 2 and 3). These models have no system turn: the system
    /// text opens the user turn.
    Gemma,
    /// `<|start_header_id|>` turns (Llama 3).
    Llama3,
    /// `<|turn>` turns (Gemma 4), with thinking left off.
    Gemma4,
}

/// How to open a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelOptions {
    /// Context window in tokens: prompt plus reply.
    pub context_tokens: u32,
    /// CPU threads; 0 chooses for the machine.
    pub threads: u32,
    /// The prompt template.
    pub template: Template,
}

/// How the part of the prompt that did not change since the last call is reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefixReuse {
    /// The model's memory lets a tail be removed: everything up to the first token that
    /// differs is kept.
    Truncate,
    /// It does not (recurrent, hybrid and sliding-window models): the state after the system
    /// prompt is saved once and restored for each call.
    SavedState,
}

/// What is known about an open model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// The name in the file, or the architecture when it has none.
    pub name: String,
    /// The architecture (`qwen3`, `gemma4`, ...).
    pub architecture: String,
    /// Number of parameters.
    pub parameters: u64,
    /// The context window the model was trained with.
    pub trained_context_tokens: u32,
    /// The template in use, never [`Template::FromFile`].
    pub template: Template,
    /// How the unchanged start of the prompt is reused.
    pub prefix_reuse: PrefixReuse,
}

/// One model call.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The system prompt, identical at every step.
    pub system: String,
    /// The user part. Holds text from the screen: it is data, and nothing in it can become
    /// one of the template's control tokens.
    pub user: String,
    /// GBNF grammar the reply must follow; its start rule is `root`.
    pub grammar: Option<String>,
    /// The most tokens the reply may have.
    pub max_reply_tokens: u32,
    /// Sampling temperature; 0 always takes the likeliest token.
    pub temperature: f32,
    /// Seed of the sampler, used when the temperature is above 0.
    pub seed: u64,
}

/// Why the reply ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The model ended its turn, or the grammar is complete.
    EndOfReply,
    /// The reply reached its limit and may be cut off.
    MaxTokens,
}

/// The answer to one [`Request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// The reply, without template markers.
    pub text: String,
    /// Tokens in the whole prompt.
    pub prompt_tokens: u32,
    /// How many of them were not evaluated again.
    pub reused_tokens: u32,
    /// Tokens in the reply.
    pub reply_tokens: u32,
    /// Milliseconds spent on the prompt.
    pub prompt_ms: u64,
    /// Milliseconds spent on the reply.
    pub reply_ms: u64,
    /// Why the reply ended.
    pub stop: Stop,
}

/// Why a call failed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LlmError {
    /// This build has no inference library.
    #[error("this build cannot run local models")]
    NotBuiltIn,
    /// The model file cannot be read or is damaged.
    #[error("the model file cannot be used: {reason}")]
    BadFile {
        /// What is wrong with it.
        reason: String,
    },
    /// The model or the options are ones this engine does not run.
    #[error("not supported: {reason}")]
    Unsupported {
        /// What is not supported.
        reason: String,
    },
    /// The prompt does not fit beside the reply. The caller shortens it and asks again.
    #[error("the prompt has {prompt_tokens} tokens; at most {limit} fit")]
    TooLong {
        /// Tokens in the prompt.
        prompt_tokens: u32,
        /// The most tokens a prompt may have with this context and reply limit.
        limit: u32,
    },
    /// The grammar cannot be parsed.
    #[error("the grammar cannot be used: {reason}")]
    BadGrammar {
        /// What is wrong with it.
        reason: String,
    },
    /// [`LocalModel::cancel`](crate::LocalModel::cancel) ended the call.
    #[error("cancelled")]
    Cancelled,
    /// Anything else.
    #[error("the model failed: {reason}")]
    Failed {
        /// What happened.
        reason: String,
    },
}
