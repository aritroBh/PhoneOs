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
    /// Keep a copy of the weights in memory, rearranged for speed (llama.cpp's "repacking").
    /// It counts against the app's memory limit, unlike the mapped file: up to the size of
    /// the file. On an iPhone llama.cpp's own code then reads the prompt instead of
    /// Accelerate, which is slower by published figures; replies gain up to a tenth.
    pub repack_weights: bool,
    /// Lets Accelerate use as many threads as it likes for the matrix products of a prompt.
    /// It knows nothing of `threads`: llama.cpp tells its number to other such libraries, not
    /// to Accelerate. Off, those products stay on the thread of the call, so that no more
    /// than `threads` ever work. More of them may be quicker and cost more processor time,
    /// which is what a call in the background runs out of; neither was measured on a phone.
    pub accelerate_spreads: bool,
}

/// How the part of the prompt that did not change since the last call is reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefixReuse {
    /// The model's memory lets a tail be removed: everything up to the first token that
    /// differs is kept.
    Truncate,
    /// It does not (recurrent, hybrid and sliding-window models): the state after the system
    /// prompt is saved once and restored for each call that does not go on from the last one.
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
    /// The threads it is evaluated with.
    pub threads: u32,
    /// What the built-in llama.cpp was compiled to use of the processor, in its own words, and
    /// the devices it found (`CPU : NEON = 1 | DOTPROD = 1 | MATMUL_INT8 = 1 | ... | devices:
    /// BLAS, CPU`). On an iPhone the last two features and `BLAS`, which is Accelerate, must
    /// be there: without them it is several times slower. `Accelerate on one thread` follows
    /// where that is so ([`ModelOptions::accelerate_spreads`]).
    pub system_info: String,
}

/// What a model takes of the memory, in bytes. Known before it is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryNeed {
    /// Weights used where they are in the mapped file. iOS does not count them against the
    /// app and may drop and reread them.
    pub mapped_bytes: u64,
    /// Weights copied into memory ([`ModelOptions::repack_weights`]).
    pub repacked_bytes: u64,
    /// The context: attention cache, recurrent state, and the state saved after the system
    /// prompt.
    pub context_bytes: u64,
    /// Room for the results in between and for the vocabulary (this part is an estimate).
    pub working_bytes: u64,
}

impl MemoryNeed {
    /// What counts against the app's memory limit: everything but the mapped weights.
    pub fn counted_bytes(&self) -> u64 {
        self.repacked_bytes + self.context_bytes + self.working_bytes
    }
}

/// Whose processor time a [`CpuLimit`] counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuScope {
    /// The whole app's, all threads together, whatever they do.
    App,
    /// Only that of the thread that computes, over all calls; the others work beside it and
    /// are never busier.
    Thread,
}

/// A limit on the use of the processor while Jarvis is not in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuLimit {
    /// Whose use counts.
    pub scope: CpuScope,
    /// The most milliseconds of processor time ...
    pub cpu_ms: u32,
    /// ... in any window of this many milliseconds, at most 600 000.
    pub window_ms: u32,
}

impl CpuLimit {
    /// What holds unless the app says otherwise: 30 seconds of the whole app in any 60. iOS
    /// ends an app in the background at 48. It most likely counts each thread by itself;
    /// until that is shown on the phone, all of them count together
    /// (`docs/research/iphone/cpu-limit.md`).
    pub const STRICT: Self = Self {
        scope: CpuScope::App,
        cpu_ms: 30_000,
        window_ms: 60_000,
    };
}

/// What a model is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// Nothing.
    #[default]
    Idle,
    /// Evaluating a prompt.
    Prompt,
    /// Writing a reply.
    Reply,
}

/// How far the running call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Progress {
    /// What it is doing.
    pub phase: Phase,
    /// Tokens in the whole prompt.
    pub prompt_tokens: u32,
    /// How many of them are done, the reused ones included.
    pub prompt_tokens_done: u32,
    /// Tokens of the reply so far.
    pub reply_tokens: u32,
    /// Milliseconds this call has waited for the processor limit so far.
    pub waited_ms: u64,
    /// When it is waiting now: the milliseconds that is expected to take still.
    pub waiting_ms: Option<u64>,
}

/// One exchange of the conversation a request goes on from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    /// The user part, as [`Request::user`] had it.
    pub user: String,
    /// The model's reply, as [`Reply::text`] had it.
    pub reply: String,
}

/// One model call.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The system prompt, identical at every step.
    pub system: String,
    /// What was said before, oldest first; empty when a conversation starts. The prompt is
    /// `system`, every turn, then `user`, each in the template's marks. The turns of a request
    /// are the ones of the request before with that request's user part and its reply added, or
    /// none: so everything before `user` is in the context already, as the tokens that were
    /// evaluated and generated, and no kind of memory has to take anything back
    /// ([`PrefixReuse::SavedState`] included). For that an earlier reply is written as it was
    /// generated, the empty thinking block before it too.
    ///
    /// As with `user`, nothing in a turn can become a control token.
    pub turns: Vec<Turn>,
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
    /// Milliseconds spent on the prompt, without waiting.
    pub prompt_ms: u64,
    /// Milliseconds spent on the reply, without waiting.
    pub reply_ms: u64,
    /// Milliseconds waited in both because of a [`CpuLimit`].
    pub waited_ms: u64,
    /// How often the process had to wait for storage meanwhile because a page was not in
    /// memory. Hundreds in every reply mean that the system takes the mapped weights away
    /// because memory is short; a model is then many times slower.
    pub page_reads: u64,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_weights_do_not_count_against_the_limit() {
        let need = MemoryNeed {
            mapped_bytes: 1_000,
            repacked_bytes: 200,
            context_bytes: 30,
            working_bytes: 4,
        };
        assert_eq!(need.counted_bytes(), 234);
    }
}
