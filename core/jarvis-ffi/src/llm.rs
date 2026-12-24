//! `LocalModel`: the engine that runs a language model inside the app
//! (`jarvis_llm::LocalModel`), for Swift.
//!
//! `open`, `warmUp` and `generate` block for as long as the work takes (seconds): the shell
//! calls them on a thread of its own, never on the main thread or in Swift's cooperative
//! pool. One call runs at a time and the others wait for it. `cancel` returns at once, may
//! be called from any thread, and ends the running call and those waiting for it.
//!
//! Whether llama.cpp is in the library is decided at build time (feature
//! `jarvis-llm/llama`, turned on by `scripts/build-xcframework.sh`). Without it
//! `localModelsBuiltIn()` is false and `open` throws `LocalModelError.NotBuiltIn`; the rest
//! of the interface is the same, so the shell compiles against either library.
//!
//! The records mirror `jarvis-llm`'s types one to one. A panic is thrown as
//! `LocalModelError.Failed`.

use std::path::Path;
use std::sync::Arc;

use jarvis_llm as l;

use crate::error::JarvisError;
use crate::guard::guarded;

/// How the system and user texts are wrapped into the prompt the model was trained on.
// New cases go last: UniFFI encodes variants by position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LocalModelTemplate {
    /// Recognise the template from the model file's own chat template; `Unsupported` when it
    /// is none of the ones below.
    FromFile,
    /// `<|im_start|>` turns (Qwen3 Instruct and many others).
    ChatMl,
    /// The same with an empty thinking block at the start of the reply, for models that
    /// think unless told not to (Qwen3.5).
    ChatMlNoThink,
    /// `<start_of_turn>` turns (Gemma 2 and 3).
    Gemma,
    /// `<|start_header_id|>` turns (Llama 3).
    Llama3,
    /// `<|turn>` turns (Gemma 4), with thinking left off.
    Gemma4,
}

/// How to open a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LocalModelOptions {
    /// Context window in tokens: prompt plus reply.
    pub context_tokens: u32,
    /// CPU threads; 0 chooses for the machine.
    pub threads: u32,
    /// The prompt template.
    pub template: LocalModelTemplate,
}

/// How the start of the prompt that did not change since the last call is reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PrefixReuse {
    /// Everything up to the first token that differs is kept.
    Truncate,
    /// The state after the system prompt is saved once and restored for each call
    /// (recurrent, hybrid and sliding-window models).
    SavedState,
}

/// What is known about an open model.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalModelInfo {
    /// The name in the file, or the architecture when it has none.
    pub name: String,
    /// The architecture (`qwen3`, `gemma4`, ...).
    pub architecture: String,
    /// Number of parameters.
    pub parameters: u64,
    /// The context window the model was trained with.
    pub trained_context_tokens: u32,
    /// The template in use, never `fromFile`.
    pub template: LocalModelTemplate,
    /// How the unchanged start of the prompt is reused.
    pub prefix_reuse: PrefixReuse,
}

/// One model call.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LocalRequest {
    /// The system prompt, identical at every step (`ModelRequest.system`).
    pub system: String,
    /// The user part (`ModelRequest.user`). Nothing in it can become a control token.
    pub user: String,
    /// GBNF grammar the reply must follow (`ModelRequest.grammar`).
    pub grammar: Option<String>,
    /// The most tokens the reply may have (`ModelRequest.maxTokens`).
    pub max_reply_tokens: u32,
    /// Sampling temperature; 0 always takes the likeliest token.
    pub temperature: f32,
    /// Seed of the sampler, used when the temperature is above 0.
    pub seed: u64,
}

/// Why the reply ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LocalStop {
    /// The model ended its turn, or the grammar is complete.
    EndOfReply,
    /// The reply reached `maxReplyTokens` and may be cut off.
    MaxTokens,
}

/// The answer to one `LocalRequest`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalReply {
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
    pub stop: LocalStop,
}

/// Every error a `LocalModel` call can throw.
// New cases go last: UniFFI encodes variants by position.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum LocalModelError {
    /// This library was built without llama.cpp.
    #[error("this build cannot run local models")]
    NotBuiltIn,
    /// The model file cannot be read or is damaged.
    #[error("the model file cannot be used: {reason}")]
    BadFile {
        /// What is wrong with it.
        reason: String,
    },
    /// The model or the options are ones the engine does not run.
    #[error("not supported: {reason}")]
    Unsupported {
        /// What is not supported.
        reason: String,
    },
    /// The prompt does not fit beside the reply: shorten it to `limit` tokens and ask again.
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
    /// `cancel` ended the call.
    #[error("cancelled")]
    Cancelled,
    /// Anything else, a caught panic included.
    #[error("the model failed: {reason}")]
    Failed {
        /// What happened.
        reason: String,
    },
}

/// Whether this library can run a model at all (llama.cpp was compiled in).
#[uniffi::export]
pub fn local_models_built_in() -> bool {
    l::built_in()
}

/// One open model (see the module documentation for threads and `cancel`). The model file
/// must stay where it is and unchanged while the object lives: it is mapped, not read.
#[derive(Debug, uniffi::Object)]
pub struct LocalModel {
    model: l::LocalModel,
}

#[uniffi::export]
impl LocalModel {
    /// Opens a model file (GGUF). The shell checks the file's SHA-256 first: only files known
    /// to be good are opened.
    #[uniffi::constructor]
    pub fn open(path: String, options: LocalModelOptions) -> Result<Arc<Self>, LocalModelError> {
        contained("LocalModel.open", || {
            let model = l::LocalModel::open(Path::new(&path), &options.into())?;
            Ok(Arc::new(Self { model }))
        })
    }

    /// What is known about the model.
    pub fn info(&self) -> LocalModelInfo {
        self.model.info().clone().into()
    }

    /// Evaluates the system prompt ahead of the first request, and returns how many tokens
    /// that took (0 when it was already evaluated).
    pub fn warm_up(&self, system: String) -> Result<u32, LocalModelError> {
        contained("LocalModel.warm_up", || Ok(self.model.warm_up(&system)?))
    }

    /// Answers one request.
    pub fn generate(&self, request: LocalRequest) -> Result<LocalReply, LocalModelError> {
        contained("LocalModel.generate", || {
            Ok(self.model.generate(&request.into())?.into())
        })
    }

    /// Ends the running call and the calls waiting for it, from any thread: they throw
    /// `Cancelled`, the running one within about 100 ms. A call made afterwards is not
    /// affected.
    pub fn cancel(&self) {
        self.model.cancel();
    }
}

/// Runs `f`, turning a panic into `Failed` (UniFFI would crash the app, see `guard.rs`).
fn contained<T>(
    what: &str,
    f: impl FnOnce() -> Result<T, LocalModelError>,
) -> Result<T, LocalModelError> {
    match guarded(what, || Ok(f())) {
        Ok(result) => result,
        Err(JarvisError::Internal { message }) => Err(LocalModelError::Failed { reason: message }),
        Err(other) => Err(LocalModelError::Failed {
            reason: other.to_string(),
        }),
    }
}

impl From<LocalModelTemplate> for l::Template {
    fn from(t: LocalModelTemplate) -> Self {
        match t {
            LocalModelTemplate::FromFile => Self::FromFile,
            LocalModelTemplate::ChatMl => Self::ChatMl,
            LocalModelTemplate::ChatMlNoThink => Self::ChatMlNoThink,
            LocalModelTemplate::Gemma => Self::Gemma,
            LocalModelTemplate::Llama3 => Self::Llama3,
            LocalModelTemplate::Gemma4 => Self::Gemma4,
        }
    }
}

impl From<l::Template> for LocalModelTemplate {
    fn from(t: l::Template) -> Self {
        match t {
            l::Template::FromFile => Self::FromFile,
            l::Template::ChatMl => Self::ChatMl,
            l::Template::ChatMlNoThink => Self::ChatMlNoThink,
            l::Template::Gemma => Self::Gemma,
            l::Template::Llama3 => Self::Llama3,
            l::Template::Gemma4 => Self::Gemma4,
        }
    }
}

impl From<LocalModelOptions> for l::ModelOptions {
    fn from(o: LocalModelOptions) -> Self {
        Self {
            context_tokens: o.context_tokens,
            threads: o.threads,
            template: o.template.into(),
        }
    }
}

impl From<l::PrefixReuse> for PrefixReuse {
    fn from(p: l::PrefixReuse) -> Self {
        match p {
            l::PrefixReuse::Truncate => Self::Truncate,
            l::PrefixReuse::SavedState => Self::SavedState,
        }
    }
}

impl From<l::ModelInfo> for LocalModelInfo {
    fn from(i: l::ModelInfo) -> Self {
        Self {
            name: i.name,
            architecture: i.architecture,
            parameters: i.parameters,
            trained_context_tokens: i.trained_context_tokens,
            template: i.template.into(),
            prefix_reuse: i.prefix_reuse.into(),
        }
    }
}

impl From<LocalRequest> for l::Request {
    fn from(r: LocalRequest) -> Self {
        Self {
            system: r.system,
            user: r.user,
            grammar: r.grammar,
            max_reply_tokens: r.max_reply_tokens,
            temperature: r.temperature,
            seed: r.seed,
        }
    }
}

impl From<l::Stop> for LocalStop {
    fn from(s: l::Stop) -> Self {
        match s {
            l::Stop::EndOfReply => Self::EndOfReply,
            l::Stop::MaxTokens => Self::MaxTokens,
        }
    }
}

impl From<l::Reply> for LocalReply {
    fn from(r: l::Reply) -> Self {
        Self {
            text: r.text,
            prompt_tokens: r.prompt_tokens,
            reused_tokens: r.reused_tokens,
            reply_tokens: r.reply_tokens,
            prompt_ms: r.prompt_ms,
            reply_ms: r.reply_ms,
            stop: r.stop.into(),
        }
    }
}

impl From<l::LlmError> for LocalModelError {
    fn from(e: l::LlmError) -> Self {
        match e {
            l::LlmError::NotBuiltIn => Self::NotBuiltIn,
            l::LlmError::BadFile { reason } => Self::BadFile { reason },
            l::LlmError::Unsupported { reason } => Self::Unsupported { reason },
            l::LlmError::TooLong {
                prompt_tokens,
                limit,
            } => Self::TooLong {
                prompt_tokens,
                limit,
            },
            l::LlmError::BadGrammar { reason } => Self::BadGrammar { reason },
            l::LlmError::Cancelled => Self::Cancelled,
            l::LlmError::Failed { reason } => Self::Failed { reason },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_without_llama_cpp_says_so() {
        assert!(!local_models_built_in());
        let options = LocalModelOptions {
            context_tokens: 4096,
            threads: 0,
            template: LocalModelTemplate::FromFile,
        };
        let opened = LocalModel::open("/nonexistent.gguf".to_owned(), options);
        assert_eq!(opened.err(), Some(LocalModelError::NotBuiltIn));
    }

    #[test]
    fn a_panic_is_a_failed_call_not_a_crash() {
        let r: Result<(), LocalModelError> = contained("LocalModel.generate", || {
            #[allow(clippy::panic)]
            {
                panic!("boom");
            }
        });
        assert_eq!(
            r.err(),
            Some(LocalModelError::Failed {
                reason: "LocalModel.generate: boom".to_owned()
            })
        );
    }

    #[test]
    fn every_template_crosses_both_ways() {
        for t in [
            LocalModelTemplate::FromFile,
            LocalModelTemplate::ChatMl,
            LocalModelTemplate::ChatMlNoThink,
            LocalModelTemplate::Gemma,
            LocalModelTemplate::Llama3,
            LocalModelTemplate::Gemma4,
        ] {
            assert_eq!(LocalModelTemplate::from(l::Template::from(t)), t);
        }
    }
}
