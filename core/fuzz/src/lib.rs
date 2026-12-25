//! What the fuzz targets, the random sessions and the size search share: generators that
//! build the core's inputs from bytes, and one check function per surface. A check panics
//! when something that must hold for every input does not.
//!
//! Every check is a plain `fn(&[u8])`, so the same input runs under libFuzzer, in the
//! `soak` binary (no nightly toolchain needed) and in a debugger.

pub mod bytes;
pub mod checks;
pub mod gbnf;
pub mod grow;
pub mod tally;
pub mod text;
pub mod tree;

/// The reader of the captured trees, shared with the core's tests.
#[path = "../../jarvis-observe/tests/common/mod.rs"]
#[allow(clippy::all, dead_code, unused_imports)]
mod observe_common;
pub use observe_common::ios;

/// A check and its name.
pub type Check = (&'static str, fn(&[u8]));

/// Every check: what `soak` runs, and one fuzz target each.
pub const CHECKS: &[Check] = &[
    ("screen", checks::screen::check),
    ("screen_json", checks::screen::check_json),
    ("reply", checks::reply::check),
    ("stored", checks::stored::check),
    ("backup", checks::backup::check),
    ("remote", checks::remote::check),
    ("runner", checks::runner::check),
    ("viewer", checks::viewer::check),
    ("voice", checks::voice::check),
    ("wake", checks::wake::check),
    ("words", checks::words::check),
    ("gate", checks::gate::check),
    ("session", checks::session::check),
    ("phone", checks::phone::check),
    ("ffi", checks::ffi::check),
    ("bridge", checks::bridge::check),
];
