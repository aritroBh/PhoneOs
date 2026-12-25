//! Whole requests to the small model: any system and user text, any grammar, any temperature.
#![no_main]

use std::sync::OnceLock;

use jarvis_fuzz_llm::{options, scratch, small_model, write};
use jarvis_llm::{LlmError, LocalModel, Request, Turn};

const CONTEXT: u32 = 256;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    static MODEL: OnceLock<LocalModel> = OnceLock::new();
    let model = MODEL.get_or_init(|| {
        let (small, path) = (small_model(), scratch("reply"));
        write(&path, &small.header, &small.weights);
        LocalModel::open(&path, &options(CONTEXT)).expect("the small model opens")
    });
    let [how, heat @ ..] = data else {
        return;
    };
    let (heat, text) = heat.split_at(heat.len().min(4));
    let temperature = heat.try_into().map_or(0.0, f32::from_le_bytes);
    let text = String::from_utf8_lossy(text);
    // The exchanges before the last question.
    let turns = usize::from(how >> 1) % 4;
    let mut parts = text.splitn(3 + 2 * turns, '\u{1}');
    let mut part = || parts.next().unwrap_or_default().to_owned();
    let request = Request {
        system: part(),
        turns: (0..turns)
            .map(|_| Turn {
                user: part(),
                reply: part(),
            })
            .collect(),
        user: part(),
        grammar: (how & 1 != 0).then(&mut part),
        max_reply_tokens: u32::from(how >> 5),
        temperature,
        seed: u64::from(*how),
    };
    match model.generate(&request) {
        Ok(r) => {
            assert!(
                r.reply_tokens <= request.max_reply_tokens,
                "{r:?} for {request:?}"
            );
            assert!(
                r.prompt_tokens + r.reply_tokens <= CONTEXT,
                "{r:?} for {request:?}"
            );
            assert!(
                !r.text.contains("<|im_"),
                "a control token in the reply: {r:?}"
            );
        }
        Err(LlmError::TooLong { .. } | LlmError::BadGrammar { .. }) => {}
        // Refused: a temperature is a number from zero up.
        Err(LlmError::Unsupported { .. }) if !(0.0..f32::INFINITY).contains(&temperature) => {}
        Err(e) => panic!("{e} for {request:?}"),
    }
});
