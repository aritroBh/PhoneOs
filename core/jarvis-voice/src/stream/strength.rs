//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md): when a text is still
//! the one heard before. Taken for it wrongly, words of the owner are swallowed as heard
//! already; not taken for it, a correction of the recogniser is a second thing said.

use super::*;

/// How many words of `text` are those heard before; what follows them is new. At most one
/// letter in five may be another, one too many or missing.
#[test]
fn a_text_goes_on_only_when_it_begins_with_the_words_before() {
    let texts = |text: &str| -> Vec<String> { text.split(' ').map(str::to_owned).collect() };
    for (text, before, words) in [
        ("turn on the light now", "turn on the light", Some(4)),
        ("turn on the lights now", "turn on the light", Some(4)),
        // Two letters of these fourteen, not three.
        ("turn on the lighted", "turn on the light", Some(4)),
        ("turn on the lightest", "turn on the light", None),
        // Two letters too many and two missing are four.
        ("remind some at no", "remind me at noon", None),
        ("wifi off", "wi fi", Some(1)),
        ("no do not open the mail", "open the mail", None),
        // "Anna" is as near as "Anna x": the last word is a new one.
        ("call anna x", "call anna b", Some(2)),
    ] {
        assert_eq!(holds(&texts(text), &texts(before), 5), words, "{text}");
    }
}

/// When somebody spoke last. Other words after a pause are said, words that only look a
/// little different are a correction, and a word taken back is no word said.
#[test]
fn a_correction_is_not_somebody_speaking() {
    let begin = 10_000;
    let spoke = |then: &[(u64, &str)]| {
        let mut stream = Stream::default();
        stream.hear(begin, "add milk", false);
        for (after, text) in then {
            stream.hear(begin + after, text, false);
        }
        stream.changed_ms - begin
    };
    assert_eq!(spoke(&[(1_200, "add mint")]), 1_200);
    assert_eq!(spoke(&[(1_200, "add milc")]), 0);

    let mut stream = Stream::default();
    stream.hear(begin, "hey jarvis", false);
    stream.mark_read();
    stream.hear(begin + 100, "hey jarvis what", false);
    stream.hear(begin + 300, "hey jarvis", false);
    assert_eq!(stream.changed_ms, begin + 100);
}
