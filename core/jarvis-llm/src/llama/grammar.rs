//! llama.cpp's grammars (GBNF).

use std::ffi::CString;

use llama_cpp_sys_2 as sys;

use super::file::ModelFile;
use super::log;
use super::shim::{self, Message};
use crate::backend::{Candidate, Grammar, Token};
use crate::types::LlmError;

/// A GBNF grammar at some point of a reply.
pub(crate) struct LlamaGrammar {
    sampler: *mut sys::llama_sampler,
    /// One token per byte, then one that ends the turn.
    probes: Vec<Candidate>,
}

// SAFETY: as for `Llama`: used by one thread at a time, through `&mut self`.
unsafe impl Send for LlamaGrammar {}

impl LlamaGrammar {
    /// `text` has passed `gbnf::check`, which keeps from the parser what it cannot survive.
    pub(super) fn new(model: &ModelFile, text: &str) -> Result<Self, LlmError> {
        let bad = |reason: String| LlmError::BadGrammar { reason };
        let text = CString::new(text).map_err(|e| bad(e.to_string()))?;
        let mut message = Message::new();
        let (error, size) = message.parts();
        log::forget();
        // SAFETY: both strings are zero-ended and live through the call, the vocabulary
        // belongs to the model, and `error` has room for `size` bytes.
        let sampler = unsafe {
            shim::jarvis_llm_grammar(model.vocab, text.as_ptr(), c"root".as_ptr(), error, size)
        };
        if sampler.is_null() {
            return Err(bad(message.thrown().unwrap_or_else(log::last)));
        }
        let end = (0..)
            .zip(&model.kinds)
            .find(|(_, k)| k.end)
            .map(|(token, _)| token);
        let probes = match end {
            Some(end) if !model.bytes.is_empty() => model
                .bytes
                .iter()
                .copied()
                .chain([end])
                .map(|token| Candidate { token, score: 0.0 })
                .collect(),
            _ => Vec::new(),
        };
        Ok(Self { sampler, probes })
    }
}

impl Drop for LlamaGrammar {
    fn drop(&mut self) {
        // SAFETY: made by `jarvis_llm_grammar`, freed once.
        unsafe { sys::llama_sampler_free(self.sampler) }
    }
}

impl Grammar for LlamaGrammar {
    fn filter(&mut self, candidates: &mut [Candidate]) -> Result<(), LlmError> {
        if candidates.is_empty() {
            return Ok(());
        }
        let mut data: Vec<sys::llama_token_data> = candidates
            .iter()
            .map(|c| sys::llama_token_data {
                id: c.token,
                logit: c.score,
                p: 0.0,
            })
            .collect();
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: the grammar is live, `data` has the length given (not zero), every token in
        // it is one of the vocabulary's, and `error` has room for `size` bytes.
        let done = unsafe {
            shim::jarvis_llm_grammar_filter(
                self.sampler,
                data.as_mut_ptr(),
                data.len(),
                error,
                size,
            )
        };
        if !done {
            return Err(LlmError::Failed {
                reason: message.thrown().unwrap_or_default(),
            });
        }
        // The order is kept: a grammar only sets scores.
        for (c, d) in candidates.iter_mut().zip(&data) {
            c.score = d.logit;
        }
        Ok(())
    }

    fn accept(&mut self, token: Token) -> Result<(), LlmError> {
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: the grammar is live and `error` has room for `size` bytes. The engine never
        // passes a token that ends the turn, which is asserted against here.
        let done = unsafe { shim::jarvis_llm_grammar_accept(self.sampler, token, error, size) };
        if done {
            Ok(())
        } else {
            Err(LlmError::Failed {
                reason: message.thrown().unwrap_or_default(),
            })
        }
    }

    /// Asks about one token per byte instead of the whole vocabulary: whatever may follow
    /// starts with some byte, and that byte's token is then allowed.
    fn is_complete(&mut self) -> Result<bool, LlmError> {
        if self.probes.is_empty() {
            return Ok(false);
        }
        let mut probes = self.probes.clone();
        self.filter(&mut probes)?;
        let mut allowed = probes.iter().map(|c| c.score > f32::NEG_INFINITY);
        let may_end = allowed.next_back() == Some(true);
        Ok(may_end && !allowed.any(|a| a))
    }
}
