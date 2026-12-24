//! The small model's header with a few values changed, the rest intact: what llama.cpp makes
//! of numbers that contradict each other. The input is the list of changes.
#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use jarvis_fuzz_llm::header::{Choices, Header};
use jarvis_fuzz_llm::{scratch, small_model, use_it, write, Parts};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    static SMALL: OnceLock<(Header, Parts, PathBuf)> = OnceLock::new();
    let (whole, small, path) = SMALL.get_or_init(|| {
        let small = small_model();
        (Header::read(&small.header), small, scratch("header"))
    });
    let mut header = whole.clone();
    let mut choices = Choices(data);
    while !choices.0.is_empty() {
        header.edit(&mut choices);
    }
    write(path, &header.write(), &small.weights);
    use_it(path);
});
