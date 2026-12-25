//! A model that runs inside this process, through the engine the app uses (`jarvis-llm`).
//!
//! The engine is part of every build, llama.cpp only of one with
//! `--features jarvis-llm/llama`; without it opening a model says so.

use std::path::Path;

use jarvis_llm::{LlmError, LocalModel, ModelOptions, Reply, Request, Template, Turn};
use jarvis_proto::{ModelOutput, ModelRequest, RequestKind};

use crate::model::{Model, ModelError, ModelUsage};

/// The templates by their names on the command line.
pub const TEMPLATES: [(&str, Template); 6] = [
    ("from-file", Template::FromFile),
    ("chatml", Template::ChatMl),
    ("chatml-no-think", Template::ChatMlNoThink),
    ("gemma", Template::Gemma),
    ("llama3", Template::Llama3),
    ("gemma4", Template::Gemma4),
];

/// A model file, open.
#[derive(Debug)]
pub struct InProcessModel {
    model: LocalModel,
    temperature: f32,
    seed: u64,
    usage: Option<ModelUsage>,
    note: Option<String>,
}

impl InProcessModel {
    /// Opens a model file (GGUF).
    pub fn open(path: &Path, options: &ModelOptions) -> Result<Self, String> {
        let model = LocalModel::open(path, options).map_err(|e| match e {
            LlmError::NotBuiltIn => "this build cannot run a model itself; rebuild with \
                 `--release --features jarvis-llm/llama`"
                .to_owned(),
            e => format!("{}: {e}", path.display()),
        })?;
        // On a phone the engine rests now and then, because iOS ends an app that uses too much
        // of the processor in the background. Nobody does that here.
        model.set_in_front(true);
        Ok(Self {
            model,
            temperature: 0.0,
            seed: 0,
            usage: None,
            note: None,
        })
    }

    /// Samples at this temperature; 0 always takes the likeliest token.
    #[must_use]
    pub fn with_sampling(mut self, temperature: f32, seed: u64) -> Self {
        self.temperature = temperature;
        self.seed = seed;
        self
    }

    fn count(reply: &Reply) -> ModelUsage {
        ModelUsage {
            calls: 1,
            prompt_tokens: reply.prompt_tokens.into(),
            evaluated_tokens: reply
                .prompt_tokens
                .saturating_sub(reply.reused_tokens)
                .into(),
            reply_tokens: reply.reply_tokens.into(),
            prompt_ms: reply.prompt_ms,
            reply_ms: reply.reply_ms,
        }
    }
}

impl Model for InProcessModel {
    fn generate(&mut self, req: &ModelRequest) -> Result<ModelOutput, ModelError> {
        self.note = (req.kind == RequestKind::Vision || req.image.is_some()).then(|| {
            "vision request sent as text only (the simulator has no screenshots)".to_owned()
        });
        let reply = self
            .model
            .generate(&Request {
                system: req.system.clone(),
                turns: req
                    .turns
                    .iter()
                    .map(|t| Turn {
                        user: t.user.clone(),
                        reply: t.reply.clone(),
                    })
                    .collect(),
                user: req.user.clone(),
                grammar: req.grammar.clone(),
                max_reply_tokens: req.max_tokens,
                temperature: self.temperature,
                seed: self.seed,
            })
            .map_err(|e| ModelError::Local(e.to_string()))?;
        self.usage = Some(Self::count(&reply));
        Ok(ModelOutput { text: reply.text })
    }

    fn name(&self) -> String {
        let info = self.model.info();
        format!(
            "{} in process ({:?} template, {:?})",
            info.name, info.template, info.prefix_reuse
        )
    }

    fn take_note(&mut self) -> Option<String> {
        self.note.take()
    }

    fn take_real_ms(&mut self) -> Option<u64> {
        self.usage.map(|u| u.prompt_ms.saturating_add(u.reply_ms))
    }

    fn take_usage(&mut self) -> Option<ModelUsage> {
        self.usage.take()
    }

    /// The engine enforces the grammar itself.
    fn response_format(&self) -> Option<String> {
        Some("gbnf".to_owned())
    }
}
