//! llama.cpp's log.
//!
//! By default it writes to the standard error stream, prompts and replies included when it is
//! told to. Nothing about a task may appear in a log, so none of it is written anywhere. Only
//! the last errors are kept, for the reason an error of ours gives: a file that does not load
//! and a grammar that does not parse are explained in the log and nowhere else.

use std::cell::RefCell;
use std::ffi::{c_char, c_void, CStr};
use std::sync::Once;

use llama_cpp_sys_2 as sys;

/// The longest reason kept.
const LONGEST: usize = 400;

thread_local! {
    /// The last errors logged on this thread. llama.cpp logs on the thread that called it, so
    /// this belongs to the call that just failed.
    static ERRORS: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Makes llama.cpp ready (once per process) and forgets earlier errors of this thread.
pub(super) fn take_over() {
    static ONCE: Once = Once::new();
    // SAFETY: the callback has the type asked for, needs no data and never unwinds. The
    // backend is prepared once, before anything else is called.
    ONCE.call_once(|| unsafe {
        sys::llama_log_set(Some(keep), std::ptr::null_mut());
        sys::llama_backend_init();
    });
    forget();
}

/// Forgets this thread's errors.
pub(super) fn forget() {
    ERRORS.with(|e| e.borrow_mut().clear());
}

/// This thread's errors since the last [`forget`], on one line.
pub(super) fn last() -> String {
    ERRORS.with(|e| {
        let errors = e.borrow();
        let line = errors.split_whitespace().collect::<Vec<_>>().join(" ");
        line.chars().take(LONGEST).collect()
    })
}

/// # Safety
///
/// `text` is a zero-ended string.
unsafe extern "C" fn keep(level: sys::ggml_log_level, text: *const c_char, _: *mut c_void) {
    if level != sys::GGML_LOG_LEVEL_ERROR || text.is_null() {
        return;
    }
    // SAFETY: see above.
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    // `try_with` and `try_borrow_mut`: a panic must not cross into C++. While a thread ends
    // there is nothing to keep it in, and nobody to read it.
    let _ = ERRORS.try_with(|e| {
        if let Ok(mut errors) = e.try_borrow_mut() {
            if errors.len() < 4 * LONGEST {
                errors.push_str(&text);
                errors.push(' ');
            }
        }
    });
}
