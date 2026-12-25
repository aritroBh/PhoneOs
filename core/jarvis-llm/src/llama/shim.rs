//! The functions of `shim.cpp`, and the buffer they write their messages to.

use std::ffi::{c_char, CStr};

use llama_cpp_sys_2 as sys;

extern "C" {
    pub fn jarvis_llm_load(
        path: *const c_char,
        params: sys::llama_model_params,
        error: *mut c_char,
        size: usize,
    ) -> *mut sys::llama_model;
    pub fn jarvis_llm_context(
        model: *mut sys::llama_model,
        params: sys::llama_context_params,
        error: *mut c_char,
        size: usize,
    ) -> *mut sys::llama_context;
    pub fn jarvis_llm_memory_of(
        context: *const sys::llama_context,
        memory: *mut Memory,
        error: *mut c_char,
        size: usize,
    ) -> bool;
    pub fn jarvis_llm_tokenize(
        vocab: *const sys::llama_vocab,
        text: *const c_char,
        length: i32,
        tokens: *mut sys::llama_token,
        room: i32,
        control: bool,
        error: *mut c_char,
        size: usize,
    ) -> i32;
    pub fn jarvis_llm_decode(
        context: *mut sys::llama_context,
        batch: sys::llama_batch,
        error: *mut c_char,
        size: usize,
    ) -> i32;
    pub fn jarvis_llm_truncate(
        context: *mut sys::llama_context,
        keep: i32,
        error: *mut c_char,
        size: usize,
    ) -> bool;
    pub fn jarvis_llm_clear(context: *mut sys::llama_context, error: *mut c_char, size: usize);
    pub fn jarvis_llm_state_size(
        context: *mut sys::llama_context,
        error: *mut c_char,
        size: usize,
    ) -> usize;
    pub fn jarvis_llm_state_save(
        context: *mut sys::llama_context,
        to: *mut u8,
        room: usize,
        error: *mut c_char,
        size: usize,
    ) -> usize;
    pub fn jarvis_llm_state_restore(
        context: *mut sys::llama_context,
        from: *const u8,
        length: usize,
        error: *mut c_char,
        size: usize,
    ) -> usize;
    pub fn jarvis_llm_grammar(
        vocab: *const sys::llama_vocab,
        grammar: *const c_char,
        root: *const c_char,
        error: *mut c_char,
        size: usize,
    ) -> *mut sys::llama_sampler;
    pub fn jarvis_llm_grammar_filter(
        grammar: *mut sys::llama_sampler,
        candidates: *mut sys::llama_token_data,
        count: usize,
        error: *mut c_char,
        size: usize,
    ) -> bool;
    pub fn jarvis_llm_grammar_accept(
        grammar: *mut sys::llama_sampler,
        token: sys::llama_token,
        error: *mut c_char,
        size: usize,
    ) -> bool;
    /// In `accelerate.cpp`; throws nothing.
    pub fn jarvis_llm_accelerate_spreads(spreads: bool) -> bool;
}

/// `jarvis_llm_memory` of `shim.cpp`, in bytes.
#[repr(C)]
#[derive(Default)]
pub(super) struct Memory {
    pub plain: u64,
    pub repacked: u64,
    pub context: u64,
    pub compute: u64,
    pub converted: u64,
}

/// Room for the message of a caught exception.
const SIZE: usize = 512;

/// Where a shim function writes what was thrown.
pub(super) struct Message([c_char; SIZE]);

impl Message {
    pub fn new() -> Self {
        Self([0; SIZE])
    }

    /// The buffer and its size, the last two arguments of every shim function.
    pub fn parts(&mut self) -> (*mut c_char, usize) {
        (self.0.as_mut_ptr(), SIZE)
    }

    /// What was thrown, if anything was.
    pub fn thrown(&self) -> Option<String> {
        // SAFETY: the buffer is zeroed at first and the shim always ends what it writes with
        // a zero inside the size it is given, so there is one within the array.
        let text = unsafe { CStr::from_ptr(self.0.as_ptr()) };
        (!text.is_empty()).then(|| text.to_string_lossy().into_owned())
    }
}
