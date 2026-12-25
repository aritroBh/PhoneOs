//! A model file whose header is damaged, as the app uses a file the owner brings. The input is
//! the whole header; the seed is the small model's own.
#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use jarvis_fuzz_llm::{scratch, small_model, use_it, write, Parts};

libfuzzer_sys::fuzz_target!(|header: &[u8]| {
    static SMALL: OnceLock<(Parts, PathBuf)> = OnceLock::new();
    let (small, path) = SMALL.get_or_init(|| (small_model(), scratch("open")));
    write(path, header, &small.weights);
    use_it(path);
});
