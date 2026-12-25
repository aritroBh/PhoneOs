//! Any text through the tokenisers of the models the app offers: the prompt holds the
//! template's own control tokens and no other, and spells exactly the two texts.
#![no_main]

use jarvis_fuzz_llm::{model, VOCABULARIES};
use jarvis_llm::fuzz::Words;
use jarvis_llm::Template;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    OPEN.with(|open| one(open, data));
});

thread_local! {
    static OPEN: Vec<(Words, &'static [Template])> = VOCABULARIES
        .iter()
        .map(|(name, t)| (Words::open(&model(name)).expect("a real file opens"), *t))
        .collect();
}

fn one(open: &[(Words, &'static [Template])], data: &[u8]) {
    let [which, times, cut, text @ ..] = data else {
        return;
    };
    let (words, templates) = &open[usize::from(*which) % open.len()];
    let template = templates[usize::from(*which) / open.len() % templates.len()];
    let text = String::from_utf8_lossy(text);
    // A screen can repeat itself: up to the longest prompt that fits the model.
    let text = text.repeat(if times % 8 == 0 {
        1 + usize::from(*times)
    } else {
        1
    });
    let text: String = text.chars().take(24_000).collect();
    let at = text
        .char_indices()
        .nth(usize::from(*cut))
        .map_or(text.len(), |(i, _)| i);
    let (system, user) = text.split_at(at);
    let honest = words.prompt(template, "", "").expect("the bare template");
    let built = words
        .prompt(template, system, user)
        .expect("any text is split into tokens");
    assert_eq!(
        built.markers, honest.markers,
        "a text wrote a control token: {text:?}"
    );
    // Gemma's vocabularies write a space as U+2581, so to them that character is a space.
    let spaced = matches!(template, Template::Gemma | Template::Gemma4);
    let spelled = |t: &str| {
        let t = t.trim();
        if spaced {
            t.replace('\u{2581}', " ")
        } else {
            t.to_owned()
        }
    };
    let (system, user) = (spelled(system), spelled(user));
    assert!(
        user.is_empty() || built.text.windows(user.len()).any(|w| w == user.as_bytes()),
        "the text is not what the model reads: {user:?} in {:?}",
        String::from_utf8_lossy(&built.text)
    );
    assert_eq!(
        built.text.len(),
        honest.text.len() + system.len() + user.len(),
        "something is added or lost: {:?}",
        String::from_utf8_lossy(&built.text)
    );
}
