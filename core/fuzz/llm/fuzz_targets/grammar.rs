//! Any text as a grammar, then replies that follow it.
#![no_main]

use jarvis_fuzz_llm::model;
use jarvis_llm::fuzz::Words;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let (choices, grammar) = data.split_at(data.len().min(24));
    let mut choices = choices.iter();
    WORDS.with(|words| {
        let _ = words.follow(&String::from_utf8_lossy(grammar), |n| {
            choices.next().map(|c| usize::from(*c) % n.max(1))
        });
    });
});

thread_local! {
    static WORDS: Words = Words::open(&model("stories260K.gguf")).expect("a real file opens");
}
