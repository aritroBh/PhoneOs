//! The model object callers hold.

use std::path::Path;

use crate::types::{LlmError, ModelInfo, ModelOptions, Reply, Request};

/// Whether this build can run a model at all.
pub fn built_in() -> bool {
    false
}

/// One open model. Calls block until they are done; one runs at a time and the others wait.
#[derive(Debug)]
pub struct LocalModel {
    info: ModelInfo,
}

impl LocalModel {
    /// Opens a model file (GGUF).
    pub fn open(_path: &Path, _options: &ModelOptions) -> Result<Self, LlmError> {
        Err(LlmError::NotBuiltIn)
    }

    /// What is known about the model.
    pub fn info(&self) -> &ModelInfo {
        &self.info
    }

    /// Evaluates the system prompt ahead of the first request and returns how many tokens
    /// that took: 0 when it was already evaluated.
    pub fn warm_up(&self, _system: &str) -> Result<u32, LlmError> {
        Err(LlmError::NotBuiltIn)
    }

    /// Answers one request.
    pub fn generate(&self, _request: &Request) -> Result<Reply, LlmError> {
        Err(LlmError::NotBuiltIn)
    }

    /// Ends the call that is running and the calls waiting for it, from any thread: they
    /// return [`LlmError::Cancelled`]. A call made afterwards is not affected.
    pub fn cancel(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Template;

    #[test]
    fn without_an_inference_library_open_says_so() {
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
