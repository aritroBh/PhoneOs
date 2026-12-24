//! The model object callers hold.

use std::path::Path;

use crate::types::{LlmError, ModelInfo, ModelOptions, Reply, Request};
#[cfg(feature = "llama")]
use crate::{calls::Calls, engine::Engine, llama::Llama};

/// Whether this build can run a model at all (feature `llama`).
pub fn built_in() -> bool {
    cfg!(feature = "llama")
}

/// One open model.
///
/// Calls block until they are done. One runs at a time and the others wait for it; each runs
/// on a thread of its own, so the caller's stack may be small.
pub struct LocalModel {
    info: ModelInfo,
    #[cfg(feature = "llama")]
    calls: Calls<Engine<Llama>>,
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
}

#[cfg(feature = "llama")]
impl LocalModel {
    /// Opens a model file (GGUF). The file is mapped into memory: it must stay where it is
    /// and must not change while the model lives.
    ///
    /// Only open files known to be good, by their SHA-256. llama.cpp reports a file that is
    /// no model, is cut short or contradicts itself ([`LlmError::BadFile`]), but it trusts
    /// much of what a file says: wrong numbers in its header can end the process with a
    /// failed assertion or fill the memory, and wrong weights give wrong replies without any
    /// error.
    pub fn open(path: &Path, options: &ModelOptions) -> Result<Self, LlmError> {
        crate::calls::on_own_thread(|| Self::open_here(path, options))
            .unwrap_or_else(|reason| Err(LlmError::Failed { reason }))
    }

    fn open_here(path: &Path, options: &ModelOptions) -> Result<Self, LlmError> {
        use crate::template::{self, Template};

        if crate::llama::needs_matrix_product()
            && crate::processor::has_matrix_product() == Some(false)
        {
            return Err(LlmError::Unsupported {
                reason: "this phone's processor is too old for the built-in engine (A15 or newer)"
                    .to_owned(),
            });
        }
        let threads = crate::processor::threads(options.threads)?;
        let file = crate::llama::ModelFile::open(path, false)?;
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
        let backend = Llama::new(file, options.context_tokens, threads)?;
        let reuse = facts.prefix_reuse;
        Ok(Self {
            info: ModelInfo {
                name: facts.name,
                architecture: facts.architecture,
                parameters: facts.parameters,
                trained_context_tokens: facts.trained_context_tokens,
                template,
                prefix_reuse: reuse,
            },
            calls: Calls::new(Engine::new(backend, frame, options.context_tokens, reuse)),
        })
    }

    /// Evaluates the system prompt ahead of the first request and returns how many tokens
    /// that took: 0 when it was already evaluated.
    pub fn warm_up(&self, system: &str) -> Result<u32, LlmError> {
        self.calls.run(Engine::reset, |engine, cancelled| {
            engine.warm_up(system, cancelled)
        })
    }

    /// Answers one request.
    pub fn generate(&self, request: &Request) -> Result<Reply, LlmError> {
        self.calls.run(Engine::reset, |engine, cancelled| {
            engine.generate(request, cancelled)
        })
    }

    /// Ends the running call and the calls waiting for it, from any thread: they return
    /// [`LlmError::Cancelled`]. A call made afterwards is not affected.
    pub fn cancel(&self) {
        self.calls.cancel();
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
        };
        let opened = LocalModel::open(Path::new("/nonexistent.gguf"), &options);
        assert_eq!(opened.err(), Some(LlmError::NotBuiltIn));
    }
}
