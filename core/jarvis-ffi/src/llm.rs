//! `LocalModel`: the engine that runs a language model inside the app
//! (`jarvis_llm::LocalModel`), for Swift.
//!
//! `open`, `warmUp` and `generate` block for as long as the work takes (seconds): the shell
//! calls them on a thread of its own, never on the main thread or in Swift's cooperative
//! pool. One call runs at a time and the others wait for it. `cancel` returns at once, may
//! be called from any thread, and ends the running call and those waiting for it.
//!
//! iOS ends an app in the background that uses too much of the processor, so a call waits
//! now and then unless Jarvis is on the screen. The shell says which it is with
//! `setInFront`: right after opening (a model begins in the background) and at every change.
//! `progress` tells how far a call is and whether it is waiting; a reply says how long it
//! waited in all.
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
use crate::types::ChatTurn;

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
    /// Keep a copy of the weights that is rearranged for speed. It counts against the app's
    /// memory limit, unlike the mapped file (`localModelMemory` says how much).
    #[uniffi(default = false)]
    pub repack_weights: bool,
    /// Let Accelerate use as many threads as it likes for a prompt, whatever `threads` says.
    /// Off, its work stays on the thread of the call. Which is better on a phone is not known
    /// yet: more threads may be quicker and cost more processor time.
    #[uniffi(default = false)]
    pub accelerate_spreads: bool,
}

/// What a model takes of the memory, in bytes (`localModelMemory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LocalModelMemory {
    /// What counts against the app's memory limit: the sum of the three after the next one.
    pub counted_bytes: u64,
    /// Weights used where they are in the mapped file. iOS does not count them and may drop
    /// and reread them.
    pub mapped_bytes: u64,
    /// The copy of the weights (`repackWeights`).
    pub repacked_bytes: u64,
    /// The context: what the model keeps of the prompt and the reply.
    pub context_bytes: u64,
    /// Room for results in between and for the vocabulary.
    pub working_bytes: u64,
}

/// How the start of the prompt that did not change since the last call is reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PrefixReuse {
    /// Everything up to the first token that differs is kept.
    Truncate,
    /// The state after the system prompt is saved once and restored for each call that does not
    /// go on from the last one (recurrent, hybrid and sliding-window models).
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
    /// The threads it is evaluated with.
    #[uniffi(default = 0)]
    pub threads: u32,
    /// What the built-in llama.cpp was compiled to use of the processor, in its own words, and
    /// the devices it found. On an iPhone `DOTPROD = 1`, `MATMUL_INT8 = 1` and the device
    /// `BLAS` (Accelerate) must be in it: without them it is several times slower.
    /// `Accelerate on one thread` follows where that is so (`accelerateSpreads`).
    #[uniffi(default = "")]
    pub system_info: String,
}

/// Whose processor time a `LocalCpuLimit` counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LocalCpuScope {
    /// The whole app's, all threads together, whatever they do.
    App,
    /// Only that of the thread that computes, over all calls; the others work beside it and
    /// are never busier.
    Thread,
}

/// A limit on the use of the processor while Jarvis is not in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LocalCpuLimit {
    /// Whose use counts.
    pub scope: LocalCpuScope,
    /// The most milliseconds of processor time ...
    pub cpu_ms: u32,
    /// ... in any window of this many milliseconds, at most 600 000.
    pub window_ms: u32,
}

/// What a model is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LocalPhase {
    /// Nothing.
    Idle,
    /// Evaluating a prompt.
    Prompt,
    /// Writing a reply.
    Reply,
}

/// How far the running call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LocalProgress {
    /// What it is doing.
    pub phase: LocalPhase,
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
    /// What was said before in this conversation, oldest first (`ModelRequest.turns`): it is
    /// not evaluated again.
    #[uniffi(default = [])]
    pub turns: Vec<ChatTurn>,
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
    /// Milliseconds spent on the prompt, without waiting.
    pub prompt_ms: u64,
    /// Milliseconds spent on the reply, without waiting.
    pub reply_ms: u64,
    /// Why the reply ended.
    pub stop: LocalStop,
    /// Milliseconds waited in both because of a limit on processor time.
    #[uniffi(default = 0)]
    pub waited_ms: u64,
    /// How often the app had to wait for storage meanwhile because a page was not in memory.
    /// Hundreds in every reply mean that iOS takes the mapped weights away because memory is
    /// short; a model is then many times slower.
    #[uniffi(default = 0)]
    pub page_reads: u64,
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

/// How much memory a model file would take with these options, before it is opened. Reads the
/// file's description and vocabulary (up to a second), not its weights; blocks. Compare
/// `countedBytes` with what iOS leaves the app (`os_proc_available_memory`). The errors are
/// those of `LocalModel.open`, and only a file known to be good may be asked about here too.
#[uniffi::export]
pub fn local_model_memory(
    path: String,
    options: LocalModelOptions,
) -> Result<LocalModelMemory, LocalModelError> {
    contained("local_model_memory", || {
        Ok(l::LocalModel::memory_need(Path::new(&path), &options.into())?.into())
    })
}

/// The limit on processor time that every model keeps in the background unless it is given
/// others: 30 seconds of the whole app in any 60.
#[uniffi::export]
pub fn local_model_strict_limit() -> LocalCpuLimit {
    l::CpuLimit::STRICT.into()
}

/// Hears that a model works (`LocalModel.setBeat`).
#[uniffi::export(with_foreign)]
pub trait LocalModelBeat: Send + Sync {
    /// A call goes on. On the thread it runs on: return at once, and call nothing of the model.
    fn beat(&self);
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

    /// Says whether Jarvis is on the screen, from any thread, also while a call runs. In front
    /// calls never wait; in the background they keep to the limits on processor time. A model
    /// begins in the background, so an app on the screen says so right after `open`.
    pub fn set_in_front(&self, in_front: bool) {
        self.model.set_in_front(in_front);
    }

    /// Who is told, about once a second, that a call goes on, while it computes and while it
    /// rests; nil for nobody. An app that iOS suspends cannot say so, and its timers may come
    /// late while it runs: this is how the shell tells the two apart. It holds for the calls that
    /// begin from now on.
    pub fn set_beat(&self, beat: Option<Arc<dyn LocalModelBeat>>) {
        self.model
            .set_beat(beat.map(|beat| -> l::Beat { Arc::new(move || beat.beat()) }));
    }

    /// Replaces the limits on processor time in the background (`localModelStrictLimit`), from
    /// any thread, also while a call runs. All of them hold at once; with an empty list calls
    /// never wait. `Unsupported` for a limit that cannot be kept (0 ms, or a window above ten
    /// minutes); the old ones then stay.
    pub fn set_cpu_limits(&self, limits: Vec<LocalCpuLimit>) -> Result<(), LocalModelError> {
        let limits: Vec<l::CpuLimit> = limits.into_iter().map(Into::into).collect();
        Ok(self.model.set_cpu_limits(&limits)?)
    }

    /// How far the running call is, from any thread; does not wait for the call.
    pub fn progress(&self) -> LocalProgress {
        self.model.progress().into()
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
            repack_weights: o.repack_weights,
            accelerate_spreads: o.accelerate_spreads,
        }
    }
}

impl From<l::MemoryNeed> for LocalModelMemory {
    fn from(m: l::MemoryNeed) -> Self {
        Self {
            counted_bytes: m.counted_bytes(),
            mapped_bytes: m.mapped_bytes,
            repacked_bytes: m.repacked_bytes,
            context_bytes: m.context_bytes,
            working_bytes: m.working_bytes,
        }
    }
}

impl From<LocalCpuLimit> for l::CpuLimit {
    fn from(c: LocalCpuLimit) -> Self {
        Self {
            scope: match c.scope {
                LocalCpuScope::App => l::CpuScope::App,
                LocalCpuScope::Thread => l::CpuScope::Thread,
            },
            cpu_ms: c.cpu_ms,
            window_ms: c.window_ms,
        }
    }
}

impl From<l::CpuLimit> for LocalCpuLimit {
    fn from(c: l::CpuLimit) -> Self {
        Self {
            scope: match c.scope {
                l::CpuScope::App => LocalCpuScope::App,
                l::CpuScope::Thread => LocalCpuScope::Thread,
            },
            cpu_ms: c.cpu_ms,
            window_ms: c.window_ms,
        }
    }
}

impl From<l::Progress> for LocalProgress {
    fn from(p: l::Progress) -> Self {
        Self {
            phase: match p.phase {
                l::Phase::Idle => LocalPhase::Idle,
                l::Phase::Prompt => LocalPhase::Prompt,
                l::Phase::Reply => LocalPhase::Reply,
            },
            prompt_tokens: p.prompt_tokens,
            prompt_tokens_done: p.prompt_tokens_done,
            reply_tokens: p.reply_tokens,
            waited_ms: p.waited_ms,
            waiting_ms: p.waiting_ms,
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
            threads: i.threads,
            system_info: i.system_info,
        }
    }
}

impl From<LocalRequest> for l::Request {
    fn from(r: LocalRequest) -> Self {
        let turn = |t: ChatTurn| l::Turn {
            user: t.user,
            reply: t.reply,
        };
        Self {
            system: r.system,
            turns: r.turns.into_iter().map(turn).collect(),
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
            waited_ms: r.waited_ms,
            page_reads: r.page_reads,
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
            repack_weights: false,
            accelerate_spreads: false,
        };
        let path = "/nonexistent.gguf".to_owned();
        let need = local_model_memory(path.clone(), options);
        assert_eq!(need, Err(LocalModelError::NotBuiltIn));
        let opened = LocalModel::open(path, options);
        assert_eq!(opened.err(), Some(LocalModelError::NotBuiltIn));
    }

    #[test]
    fn a_limit_crosses_both_ways() {
        let strict = local_model_strict_limit();
        assert_eq!(l::CpuLimit::from(strict), l::CpuLimit::STRICT);
        for scope in [LocalCpuScope::App, LocalCpuScope::Thread] {
            let limit = LocalCpuLimit {
                scope,
                cpu_ms: 7_000,
                window_ms: 15_000,
            };
            assert_eq!(LocalCpuLimit::from(l::CpuLimit::from(limit)), limit);
        }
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
