//! Any text through the tokenisers of the models the app offers, as the parts of a
//! conversation: the prompt holds the template's own control tokens and no other, and spells
//! exactly the texts.
#![no_main]

use jarvis_fuzz_llm::{model, VOCABULARIES};
use jarvis_llm::fuzz::Words;
use jarvis_llm::{Template, Turn};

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
    let (system, rest) = text.split_at(at);
    // The questions and replies before it, and the question.
    let parts = pieces(rest, 1 + 2 * (usize::from(times >> 3) % 3));
    let (turns, user) = conversation(&parts);
    let (no_turns, nothing) = conversation(&vec![""; parts.len()]);
    let honest = words
        .prompt(template, "", &no_turns, &nothing)
        .expect("the bare template");
    let built = words
        .prompt(template, system, &turns, &user)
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
    let parts: Vec<String> = parts.into_iter().chain([system]).map(spelled).collect();
    for part in &parts {
        assert!(
            part.is_empty() || built.text.windows(part.len()).any(|w| w == part.as_bytes()),
            "the text is not what the model reads: {part:?} in {:?}",
            String::from_utf8_lossy(&built.text)
        );
    }
    assert_eq!(
        built.text.len(),
        honest.text.len() + parts.iter().map(String::len).sum::<usize>(),
        "something is added or lost: {:?}",
        String::from_utf8_lossy(&built.text)
    );
}

/// `text` in `n` pieces of about the same length.
fn pieces(text: &str, n: usize) -> Vec<&str> {
    let each = text.chars().count() / n;
    let mut rest = text;
    let mut out = Vec::new();
    for _ in 1..n {
        let at = rest.char_indices().nth(each).map_or(rest.len(), |(i, _)| i);
        let (piece, behind) = rest.split_at(at);
        out.push(piece);
        rest = behind;
    }
    out.push(rest);
    out
}

/// Question, reply, question, …: the exchanges so far, and the last question.
fn conversation(parts: &[&str]) -> (Vec<Turn>, String) {
    let turns = parts
        .chunks_exact(2)
        .map(|two| Turn {
            user: two[0].to_owned(),
            reply: two[1].to_owned(),
        })
        .collect();
    (turns, parts.last().copied().unwrap_or_default().to_owned())
}
