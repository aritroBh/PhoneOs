//! llama.cpp as the engine's backend (feature `llama`).
//!
//! # What llama.cpp does with bad input
//!
//! It has three ways to fail, and only the first is harmless to a caller in Rust:
//!
//! * an error code: passed on;
//! * a C++ exception: caught in `shim.cpp` and passed on;
//! * a failed assertion: it ends the process, and nothing can stop that. So everything it
//!   asserts about its arguments is checked here first: how many tokens a call may take, how
//!   many fit in the context, that every token exists, that a grammar is not empty and never
//!   sees a token that ends the turn.
//!
//! What it asserts about a file cannot be checked first. While a file is opened, `shim.cpp`
//! turns a failed assertion into an exception, and so into an error. A damaged file can still
//! end the process later, with the first prompt (`LocalModel::open` says how).

#![allow(unsafe_code)]

mod file;
mod grammar;
mod log;
mod shim;
#[cfg(test)]
mod tests;

use std::ffi::{c_void, CStr};
use std::ptr;
use std::sync::{Arc, OnceLock};

use llama_cpp_sys_2 as sys;

use crate::backend::{Backend, EvalError, Token, Vocabulary};
use crate::types::{LlmError, MemoryNeed, PrefixReuse};
pub(crate) use file::{Facts, ModelFile, Purpose};
pub(crate) use grammar::LlamaGrammar;
use shim::Message;

/// Tokens evaluated in one go with llama.cpp's own matrix code. Larger pieces were no faster
/// (Qwen3.5-2B, 32 to 512 tokens), and a call that is cancelled waits for the matrix product it
/// is in, which takes longer the larger the piece.
const BATCH_TOKENS: u32 = 128;
/// The same with Accelerate. It is given all weights as 32-bit numbers, converted anew for
/// each piece, so few large pieces are faster.
const ACCELERATED_BATCH_TOKENS: u32 = 512;

/// What llama.cpp and this engine keep in memory for each token of the vocabulary, for every
/// model. 310 to 440 bytes were measured on Linux: vocabularies of 151 000 to 262 000 tokens
/// took 48 to 115 MB.
const VOCABULARY_TOKEN_BYTES: u64 = 420;

/// Whether this llama.cpp was compiled to use the 8-bit matrix product.
pub(crate) fn needs_matrix_product() -> bool {
    // SAFETY: returns a constant of the build.
    unsafe { sys::ggml_cpu_has_matmul_int8() != 0 }
}

/// What this llama.cpp was compiled to use of the processor, in its own words, and the
/// devices it found: `BLAS` stands for Accelerate.
pub(crate) fn system_info() -> &'static str {
    static INFO: OnceLock<String> = OnceLock::new();
    INFO.get_or_init(|| {
        // SAFETY: returns a zero-ended string in a static of llama.cpp, which the next call
        // would write again; there is only this one.
        let info = unsafe { CStr::from_ptr(sys::llama_print_system_info()) };
        // SAFETY: every index is below the count, and a device's name is a zero-ended string
        // that lives as long as the process.
        let devices = unsafe {
            (0..sys::ggml_backend_dev_count())
                .map(|i| CStr::from_ptr(sys::ggml_backend_dev_name(sys::ggml_backend_dev_get(i))))
                .map(CStr::to_string_lossy)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let info = info.to_string_lossy();
        format!("{} | devices: {devices}", info.trim_end_matches([' ', '|']))
    })
}

/// Whether a library for matrix products is built in (Accelerate on an iPhone).
fn accelerated() -> bool {
    // SAFETY: looks through llama.cpp's list of devices; null when none is of this kind.
    unsafe { !sys::ggml_backend_dev_by_type(sys::GGML_BACKEND_DEVICE_TYPE_ACCEL).is_null() }
}

/// Lets Accelerate use other threads for the matrix products asked for on this thread, or keeps
/// them on it. llama.cpp calls it on the thread that evaluates, and tells other such libraries
/// how many threads they may use, but not this one. Returns whether there was something to set.
pub(crate) fn accelerate_spreads(spreads: bool) -> bool {
    // SAFETY: changes a setting of this thread and nothing else.
    unsafe { shim::jarvis_llm_accelerate_spreads(spreads) }
}

/// A model with one context.
pub(crate) struct Llama {
    context: Context,
    /// Room for `batch_tokens` tokens.
    batch: Batch,
    batch_tokens: usize,
    context_tokens: usize,
    // Last: fields are dropped in order, and the context uses the model.
    file: ModelFile,
}

/// Owns a context, and says to its model that there is one.
struct Context(*mut sys::llama_context, #[allow(dead_code)] Arc<()>);

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: made by `jarvis_llm_context`, freed once, before its model.
        unsafe { sys::llama_free(self.0) }
    }
}

/// Owns the arrays of a batch.
struct Batch(sys::llama_batch);

impl Drop for Batch {
    fn drop(&mut self) {
        // SAFETY: made by `llama_batch_init`, freed once.
        unsafe { sys::llama_batch_free(self.0) }
    }
}

// SAFETY: llama.cpp keeps nothing about the thread that made a context; it asks only that one
// thread at a time uses it. Everything that changes it takes `&mut self`.
unsafe impl Send for Llama {}

impl Llama {
    /// A context of `context_tokens` tokens over `file`, evaluated by `threads` threads.
    pub fn new(file: ModelFile, context_tokens: u32, threads: u32) -> Result<Self, LlmError> {
        let threads = i32::try_from(threads).unwrap_or(i32::MAX);
        let batch_tokens = if accelerated() {
            ACCELERATED_BATCH_TOKENS
        } else {
            BATCH_TOKENS
        };
        // SAFETY: returns a plain struct.
        let mut params = unsafe { sys::llama_context_default_params() };
        params.n_ctx = context_tokens;
        params.n_batch = batch_tokens;
        params.n_ubatch = batch_tokens;
        params.n_seq_max = 1;
        // Only the last token's scores are ever asked for. One row of them is a megabyte for
        // a large vocabulary, and room is made for as many as are announced here.
        params.n_outputs_max = 1;
        params.n_threads = threads;
        params.n_threads_batch = threads;
        params.offload_kqv = false;
        params.op_offload = false;
        params.no_perf = true;
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: `file` holds a loaded model and outlives the context; `error` has
        // room for `size` bytes.
        let context = unsafe { shim::jarvis_llm_context(file.model, params, error, size) };
        if context.is_null() {
            return Err(LlmError::Failed {
                reason: message.thrown().unwrap_or_else(log::last),
            });
        }
        Ok(Self {
            context: Context(context, file.in_use.clone()),
            // SAFETY: allocates arrays for that many tokens with one sequence id each.
            batch: Batch(unsafe { sys::llama_batch_init(batch_tokens as i32, 0, 1) }),
            batch_tokens: batch_tokens as usize,
            context_tokens: context_tokens as usize,
            file,
        })
    }

    /// What a model would take with a context of `context_tokens`. `file` was opened to be
    /// measured: nothing is read or reserved.
    pub fn need(
        file: ModelFile,
        context_tokens: u32,
        threads: u32,
        reuse: PrefixReuse,
    ) -> Result<MemoryNeed, LlmError> {
        let vocabulary = file.token_count() as u64 * VOCABULARY_TOKEN_BYTES;
        let model = Self::new(file, context_tokens, threads)?;
        let mut need = model.memory()?;
        need.working_bytes += vocabulary;
        if reuse == PrefixReuse::SavedState {
            // What is saved is the part of the context that cannot be cut back: a recurrent
            // state, a window. It is as large in a longer context, so twice the length shows
            // how large the part is that does grow.
            let double = context_tokens.saturating_mul(2);
            let double = Self::new(model.into_file(), double, threads)?.memory()?;
            let growing = double.context_bytes.saturating_sub(need.context_bytes);
            need.context_bytes += need.context_bytes.saturating_sub(growing);
        }
        Ok(need)
    }

    /// The model without its context, which is gone by then: it reads the model once more
    /// while it goes.
    fn into_file(self) -> ModelFile {
        let Self { context, file, .. } = self;
        drop(context);
        file
    }

    /// What the model and its context take of the memory.
    fn memory(&self) -> Result<MemoryNeed, LlmError> {
        let mut memory = shim::Memory::default();
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: the context is live, `memory` has the layout of the struct in `shim.cpp`
        // and `error` room for `size` bytes.
        if !unsafe { shim::jarvis_llm_memory_of(self.context.0, &mut memory, error, size) } {
            return Err(LlmError::Failed {
                reason: message.thrown().unwrap_or_else(log::last),
            });
        }
        Ok(MemoryNeed {
            mapped_bytes: memory.plain,
            repacked_bytes: memory.repacked,
            context_bytes: memory.context,
            working_bytes: memory.compute + memory.converted,
        })
    }

    /// How many tokens the memory holds.
    fn held(&self) -> usize {
        // SAFETY: the context is live and has a memory.
        let last =
            unsafe { sys::llama_memory_seq_pos_max(sys::llama_get_memory(self.context.0), 0) };
        // -1 for an empty memory.
        usize::try_from(last + 1).unwrap_or(0)
    }
}

impl Vocabulary for Llama {
    fn tokenize(&self, text: &str, control: bool) -> Result<Vec<Token>, LlmError> {
        self.file.tokenize(text, control)
    }
    fn bytes(&self, token: Token) -> Vec<u8> {
        self.file.bytes(token)
    }
    fn is_protocol(&self, token: Token) -> bool {
        self.file.is_protocol(token)
    }
    fn is_end(&self, token: Token) -> bool {
        self.file.is_end(token)
    }
    fn start(&self) -> Option<Token> {
        self.file.start()
    }
    fn longest_token(&self) -> usize {
        self.file.longest_token()
    }
}

/// Asked by llama.cpp after every operation of an evaluation: whether to stop.
///
/// # Safety
///
/// `question` points to the `&dyn Fn() -> bool` that `evaluate` holds during the call.
unsafe extern "C" fn stop(question: *mut c_void) -> bool {
    // SAFETY: see above; llama.cpp calls this only within `llama_decode`, on its thread.
    let question = unsafe { &*question.cast::<&dyn Fn() -> bool>() };
    question()
}

impl Backend for Llama {
    type State = Vec<u8>;
    type Grammar = LlamaGrammar;

    fn batch_tokens(&self) -> usize {
        self.batch_tokens
    }

    fn evaluate(
        &mut self,
        tokens: &[Token],
        at: usize,
        scores: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), EvalError> {
        if tokens.is_empty() {
            return Ok(());
        }
        // Each of these is an assertion in llama.cpp, or writes past the batch.
        let known = |t: &Token| usize::try_from(*t).is_ok_and(|t| t < self.file.token_count());
        if tokens.len() > self.batch_tokens
            || at + tokens.len() > self.context_tokens
            || !tokens.iter().all(known)
        {
            return Err(EvalError::Failed("an evaluation out of bounds".to_owned()));
        }
        for (i, token) in tokens.iter().enumerate() {
            let position = i32::try_from(at + i).unwrap_or(i32::MAX);
            let last = i + 1 == tokens.len();
            // SAFETY: the arrays were made for `batch_tokens` tokens with one sequence id
            // each, and `i` is below that.
            unsafe {
                *self.batch.0.token.add(i) = *token;
                *self.batch.0.pos.add(i) = position;
                *self.batch.0.n_seq_id.add(i) = 1;
                **self.batch.0.seq_id.add(i) = 0;
                *self.batch.0.logits.add(i) = i8::from(scores && last);
            }
        }
        self.batch.0.n_tokens = i32::try_from(tokens.len()).unwrap_or(0);

        let mut message = Message::new();
        let (error, size) = message.parts();
        let question: &dyn Fn() -> bool = cancelled;
        // SAFETY: `question` lives until after the call, and the callback is taken away again
        // before it goes. The batch holds `n_tokens` filled entries; `error` has room for
        // `size` bytes.
        let code = unsafe {
            let data = ptr::from_ref(&question).cast_mut().cast::<c_void>();
            sys::llama_set_abort_callback(self.context.0, Some(stop), data);
            let code = shim::jarvis_llm_decode(self.context.0, self.batch.0, error, size);
            sys::llama_set_abort_callback(self.context.0, None, ptr::null_mut());
            code
        };
        match code {
            0 => Ok(()),
            2 => Err(EvalError::Cancelled),
            code => Err(EvalError::Failed(message.thrown().unwrap_or_else(|| {
                format!("llama.cpp could not evaluate the prompt (code {code})")
            }))),
        }
    }

    fn scores(&self) -> Result<&[f32], LlmError> {
        // SAFETY: the context is live; -1 asks for the last output there is, null when there
        // is none.
        let row = unsafe { sys::llama_get_logits_ith(self.context.0, -1) };
        if row.is_null() {
            return Err(LlmError::Failed {
                reason: "llama.cpp has no scores for the last token".to_owned(),
            });
        }
        // SAFETY: a row has one score per token of the vocabulary, and stays until the next
        // evaluation, which takes `&mut self`.
        Ok(unsafe { std::slice::from_raw_parts(row, self.file.token_count()) })
    }

    fn truncate(&mut self, keep: usize) -> bool {
        let Ok(keep) = i32::try_from(keep) else {
            return false;
        };
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: the context is live; `error` has room for `size` bytes.
        unsafe { shim::jarvis_llm_truncate(self.context.0, keep, error, size) }
    }

    fn clear(&mut self) {
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: the context is live; `error` has room for `size` bytes.
        unsafe { shim::jarvis_llm_clear(self.context.0, error, size) }
    }

    fn save(&mut self) -> Result<Vec<u8>, LlmError> {
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: the context is live; `error` has room for `size` bytes.
        let needed = unsafe { shim::jarvis_llm_state_size(self.context.0, error, size) };
        let mut state = vec![0; needed];
        // SAFETY: as above, and `state` has room for `needed` bytes.
        let written = unsafe {
            shim::jarvis_llm_state_save(self.context.0, state.as_mut_ptr(), needed, error, size)
        };
        if needed == 0 || written != needed {
            return Err(LlmError::Failed {
                reason: message.thrown().unwrap_or_else(log::last),
            });
        }
        Ok(state)
    }

    fn restore(&mut self, state: &Vec<u8>, tokens: usize) -> bool {
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: the context is live, `state` has the length given and `error` room for
        // `size` bytes.
        let read = unsafe {
            shim::jarvis_llm_state_restore(self.context.0, state.as_ptr(), state.len(), error, size)
        };
        // The saved part is back; the other part is cut to the same length. Both must then
        // end at the same token: the position asked for is the lower of the two ends.
        read == state.len() && self.truncate(tokens) && self.held() == tokens
    }

    fn grammar(&self, text: &str) -> Result<LlamaGrammar, LlmError> {
        LlamaGrammar::new(&self.file, text)
    }
}
