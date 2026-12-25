//! The model object callers hold.

use std::path::Path;

use crate::calls::Beat;
use crate::types::{
    CpuLimit, LlmError, MemoryNeed, ModelInfo, ModelOptions, Progress, Reply, Request,
};
#[cfg(feature = "llama")]
use crate::{
    calls::{on_own_thread, Calls},
    clock,
    engine::Engine,
    llama::{self, Facts, Llama, ModelFile, Purpose},
    pace::{Call, Pacer},
    processor,
    template::{self, Frame, Template},
};

/// Whether this build can run a model at all (feature `llama`).
pub fn built_in() -> bool {
    cfg!(feature = "llama")
}

/// One open model.
///
/// Calls block until they are done. One runs at a time and the others wait for it; each runs
/// on a thread of its own, so the caller's stack may be small.
///
/// A model begins in the background: its calls then keep to [`CpuLimit::STRICT`]. An app that
/// is on the screen says so with [`LocalModel::set_in_front`], right after opening.
pub struct LocalModel {
    info: ModelInfo,
    #[cfg(feature = "llama")]
    calls: Calls<Engine<Llama>>,
    #[cfg(feature = "llama")]
    pacer: Pacer<clock::System>,
    /// [`ModelOptions::accelerate_spreads`].
    #[cfg(feature = "llama")]
    accelerate_spreads: bool,
    /// Without llama.cpp there is no model to hold: this type has no values.
    #[cfg(not(feature = "llama"))]
    calls: std::convert::Infallible,
}

impl std::fmt::Debug for LocalModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalModel")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

#[cfg(not(feature = "llama"))]
impl LocalModel {
    /// Opens a model file (GGUF). This build has no llama.cpp: always
    /// [`LlmError::NotBuiltIn`].
    pub fn open(_path: &Path, _options: &ModelOptions) -> Result<Self, LlmError> {
        Err(LlmError::NotBuiltIn)
    }

    /// How much memory a model file would take. This build has no llama.cpp: always
    /// [`LlmError::NotBuiltIn`].
    pub fn memory_need(_path: &Path, _options: &ModelOptions) -> Result<MemoryNeed, LlmError> {
        Err(LlmError::NotBuiltIn)
    }

    /// Evaluates the system prompt ahead of the first request.
    pub fn warm_up(&self, _system: &str) -> Result<u32, LlmError> {
        match self.calls {}
    }

    /// Answers one request.
    pub fn generate(&self, _request: &Request) -> Result<Reply, LlmError> {
        match self.calls {}
    }

    /// Ends the running call and those waiting for it.
    pub fn cancel(&self) {
        match self.calls {}
    }

    /// Whether Jarvis is on the screen.
    pub fn set_in_front(&self, _in_front: bool) {
        match self.calls {}
    }

    /// Who is told that a call goes on.
    pub fn set_beat(&self, _beat: Option<Beat>) {
        match self.calls {}
    }

    /// The limits on processor time in the background.
    pub fn set_cpu_limits(&self, _limits: &[CpuLimit]) -> Result<(), LlmError> {
        match self.calls {}
    }

    /// How far the running call is.
    pub fn progress(&self) -> Progress {
        match self.calls {}
    }
}

#[cfg(feature = "llama")]
impl LocalModel {
    /// Opens a model file (GGUF). The file is mapped into memory: it must stay where it is
    /// and must not change while the model lives.
    ///
    /// Only open files known to be good, by their SHA-256. A file that is no model, is cut
    /// short or contradicts itself is an error ([`LlmError::BadFile`]), also where llama.cpp
    /// asserts it (`core/fuzz/llm` opens broken ones by the thousand). But more than half of
    /// the small damages to a header are not noticed: wrong weights give wrong replies without
    /// any error, and a weight of a type an operation does not take ends the process with the
    /// first prompt.
    pub fn open(path: &Path, options: &ModelOptions) -> Result<Self, LlmError> {
        // Before the work of opening, so that it counts.
        let pacer = Pacer::new(clock::System, clock::uses());
        let repack = options.repack_weights;
        let (engine, info) = in_thread(|| {
            let opened = Opened::new(path, options, Purpose::Run { repack })?;
            let mut info = opened.info();
            if !options.accelerate_spreads && llama::accelerate_spreads(false) {
                info.system_info.push_str(" | Accelerate on one thread");
            }
            let (frame, reuse) = (opened.frame, opened.facts.prefix_reuse);
            let backend = Llama::new(opened.file, options.context_tokens, opened.threads)?;
            let engine = Engine::new(backend, frame, options.context_tokens, reuse);
            Ok((engine, info))
        })?;
        pacer.opened();
        Ok(Self {
            info,
            calls: Calls::new(engine),
            pacer,
            accelerate_spreads: options.accelerate_spreads,
        })
    }

    /// How much memory a model file would take with these options, without reading its weights
    /// (but its vocabulary, which takes up to a second). The errors are those of
    /// [`LocalModel::open`], and what that says about unknown files holds here too.
    pub fn memory_need(path: &Path, options: &ModelOptions) -> Result<MemoryNeed, LlmError> {
        let repack = options.repack_weights;
        in_thread(|| {
            let opened = Opened::new(path, options, Purpose::Measure { repack })?;
            let reuse = opened.facts.prefix_reuse;
            let mut need = Llama::need(opened.file, options.context_tokens, opened.threads, reuse)?;
            // Weights used in two places are counted twice there, and mapped once.
            let file = std::fs::metadata(path).map_or(u64::MAX, |file| file.len());
            need.mapped_bytes = need.mapped_bytes.min(file);
            Ok(need)
        })
    }

    /// Evaluates the system prompt ahead of the first request and returns how many tokens
    /// that took: 0 when it was already evaluated.
    pub fn warm_up(&self, system: &str) -> Result<u32, LlmError> {
        self.call(|engine, call| engine.warm_up(system, call))
    }

    /// Answers one request.
    pub fn generate(&self, request: &Request) -> Result<Reply, LlmError> {
        self.call(|engine, call| {
            let before = clock::page_reads();
            let mut reply = engine.generate(request, call)?;
            reply.page_reads = clock::page_reads().saturating_sub(before);
            Ok(reply)
        })
    }

    /// Runs `work` when the calls before it are done, on a thread of its own.
    fn call<T: Send>(
        &self,
        work: impl FnOnce(&mut Engine<Llama>, &Call<'_, clock::System>) -> Result<T, LlmError> + Send,
    ) -> Result<T, LlmError> {
        self.calls.run(Engine::reset, |engine, cancelled| {
            // The setting belongs to the thread that makes it.
            llama::accelerate_spreads(self.accelerate_spreads);
            work(engine, &self.pacer.call(cancelled))
        })
    }

    /// Ends the running call and the calls waiting for it, from any thread: they return
    /// [`LlmError::Cancelled`]. A call made afterwards is not affected.
    pub fn cancel(&self) {
        self.calls.cancel();
        self.pacer.wake();
    }

    /// Says whether Jarvis is on the screen, from any thread, also while a call runs. In
    /// front, calls never wait; in the background they keep to the limits on processor time,
    /// with what is used from then on. A model begins in the background.
    pub fn set_in_front(&self, in_front: bool) {
        self.pacer.set_in_front(in_front);
    }

    /// Who is told that a call goes on: about once a second, on the thread the call runs on,
    /// while it computes and while it rests. For whoever has to tell a call that takes long from
    /// an app that iOS has suspended: its own timers may come late. `beat` returns at once and
    /// calls nothing of this model. It holds for the calls that begin from now on.
    pub fn set_beat(&self, beat: Option<Beat>) {
        self.calls.set_beat(beat);
    }

    /// Replaces the limits on processor time in the background ([`CpuLimit::STRICT`]), from
    /// any thread, also while a call runs. All of them hold at once; without any, calls never
    /// wait.
    pub fn set_cpu_limits(&self, limits: &[CpuLimit]) -> Result<(), LlmError> {
        self.pacer.set_limits(limits)
    }

    /// How far the running call is, from any thread; does not wait for the call.
    pub fn progress(&self) -> Progress {
        self.pacer.progress()
    }
}

impl LocalModel {
    /// What is known about the model.
    pub fn info(&self) -> &ModelInfo {
        &self.info
    }
}

/// llama.cpp makes room for a multiple of this many tokens, so less saves nothing.
#[cfg(feature = "llama")]
const MIN_CONTEXT_TOKENS: u32 = 256;

/// A model file with options that go with it.
#[cfg(feature = "llama")]
struct Opened {
    file: ModelFile,
    facts: Facts,
    template: Template,
    frame: Frame,
    threads: u32,
}

#[cfg(feature = "llama")]
impl Opened {
    fn new(path: &Path, options: &ModelOptions, purpose: Purpose) -> Result<Self, LlmError> {
        if llama::needs_matrix_product() && processor::has_matrix_product() == Some(false) {
            return Err(LlmError::Unsupported {
                reason: "this phone's processor is too old for the built-in engine (A15 or newer)"
                    .to_owned(),
            });
        }
        let threads = processor::threads(options.threads)?;
        let file = ModelFile::open(path, purpose)?;
        let facts = file.facts()?;
        let most = facts.trained_context_tokens;
        if !(MIN_CONTEXT_TOKENS..=most).contains(&options.context_tokens) {
            return Err(LlmError::Unsupported {
                reason: format!(
                    "a context of {} tokens; this model takes {MIN_CONTEXT_TOKENS} to {most}",
                    options.context_tokens
                ),
            });
        }
        let template = match options.template {
            Template::FromFile => facts
                .chat_template
                .as_deref()
                .and_then(template::recognise)
                .ok_or_else(|| LlmError::Unsupported {
                    reason: "the model file's chat template is not one of the known ones"
                        .to_owned(),
                })?,
            named => named,
        };
        let frame = template::frame(template).ok_or(LlmError::NotBuiltIn)?;
        template::check(&frame, &file)?;
        Ok(Self {
            file,
            facts,
            template,
            frame,
            threads,
        })
    }

    fn info(&self) -> ModelInfo {
        ModelInfo {
            name: self.facts.name.clone(),
            architecture: self.facts.architecture.clone(),
            parameters: self.facts.parameters,
            trained_context_tokens: self.facts.trained_context_tokens,
            template: self.template,
            prefix_reuse: self.facts.prefix_reuse,
            threads: self.threads,
            system_info: llama::system_info().to_owned(),
        }
    }
}

/// Runs `work` on a thread with room enough; a panic there is an error here.
#[cfg(feature = "llama")]
fn in_thread<T: Send>(work: impl FnOnce() -> Result<T, LlmError> + Send) -> Result<T, LlmError> {
    on_own_thread(work).unwrap_or_else(|reason| Err(LlmError::Failed { reason }))
}

#[cfg(all(test, not(feature = "llama")))]
mod tests {
    use super::*;
    use crate::types::Template;

    #[test]
    fn without_llama_cpp_open_says_so() {
        assert!(!built_in());
        let options = ModelOptions {
            context_tokens: 4096,
            threads: 0,
            template: Template::FromFile,
            repack_weights: false,
            accelerate_spreads: false,
        };
        let path = Path::new("/nonexistent.gguf");
        let opened = LocalModel::open(path, &options);
        assert_eq!(opened.err(), Some(LlmError::NotBuiltIn));
        let need = LocalModel::memory_need(path, &options);
        assert_eq!(need, Err(LlmError::NotBuiltIn));
    }
}
