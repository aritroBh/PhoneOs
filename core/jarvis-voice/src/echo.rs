//! Jarvis's own voice in what was heard.
//!
//! Without headphones the microphone hears Jarvis's lines too. The recogniser writes them into
//! the same text as what people say, sometimes wrongly, and people speak over them. No line
//! holds the wake word ([`crate::contains_wake_word`]), so a wake phrase is never Jarvis's own.

use crate::parse::{STOP_PHRASES, WAKE_PHRASES};
use crate::stream::sounds_like;

/// The words of the lines that Jarvis is saying or has just said.
pub(crate) type Lines<'a> = [&'a [String]];

/// `heard` without Jarvis's own words (see [`not_own`]).
pub(crate) fn without_own(heard: &[String], lines: &Lines) -> Vec<String> {
    not_own(heard, lines)
        .into_iter()
        .map(|(_, word)| word.clone())
        .collect()
}

/// The words of `heard` that are not Jarvis's own, and where they stand: each word of `lines`
/// is left out once, where it was heard last (a line has just been said), first as it is, then
/// where another was heard that sounds like it. A word of the wake and stop phrases is only
/// left out as it is.
pub(crate) fn not_own<'a>(heard: &'a [String], lines: &Lines) -> Vec<(usize, &'a String)> {
    let mut said: Vec<&String> = lines.iter().copied().flatten().collect();
    let mut rest: Vec<(usize, &String)> = heard.iter().enumerate().rev().collect();
    let similar = |heard: &str, said: &str| {
        let mut phrases = WAKE_PHRASES.iter().chain(STOP_PHRASES).copied().flatten();
        sounds_like(heard, said) && phrases.all(|word| *word != heard)
    };
    for same in
        [&|heard: &str, said: &str| heard == said, &similar] as [&dyn Fn(&str, &str) -> bool; 2]
    {
        rest.retain(|(_, heard)| {
            let own = said.iter().position(|said| same(heard, said));
            if let Some(at) = own {
                said.swap_remove(at);
            }
            own.is_none()
        });
    }
    rest.reverse();
    rest
}

/// `heard` holds a stop phrase that Jarvis did not say: more of one kind than there are words
/// in `lines` that the recogniser might make it of ("shop", "stopped").
pub(crate) fn stops_besides_own(heard: &[String], lines: &Lines) -> bool {
    STOP_PHRASES.iter().any(|phrase| {
        let own: usize = lines
            .iter()
            .map(|line| times(line, phrase, |said, stop| sounds_like(stop, said)))
            .sum();
        times(heard, phrase, |heard, stop| heard == stop) > own
    })
}

/// How often `words` hold `phrase`.
fn times(words: &[String], phrase: &[&str], same: impl Fn(&str, &str) -> bool) -> usize {
    words
        .windows(phrase.len())
        .filter(|w| w.iter().zip(phrase).all(|(w, p)| same(w, p)))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn own_words_are_left_out_once() {
        for (heard, lines, rest) in [
            ("on it stop", &["on it"][..], "stop"),
            // Two lines, spoken over.
            ("i am stop busy on it", &["i am busy", "on it"], "stop"),
            // Heard twice, said once.
            ("on it stop on it", &["on it"], "on it stop"),
            // Misheard, and not yet heard to the end.
            (
                "with doctor mayer at free",
                &["with doctor meyer at 3"],
                "free",
            ),
            ("an appoint", &["an appointment"], ""),
            // The word itself before one that sounds like it.
            ("ship shop", &["shop"], "ship"),
            ("ship", &["shop"], ""),
            // The stop words are never taken for others.
            ("stop", &["shop", "stopped"], "stop"),
            ("stop", &["the bus stop"], ""),
        ] {
            let lines: Vec<Vec<String>> = lines.iter().map(|l| list(l)).collect();
            let lines: Vec<&[String]> = lines.iter().map(Vec::as_slice).collect();
            assert_eq!(without_own(&list(heard), &lines), list(rest), "{heard}");
        }
    }

    #[test]
    fn a_stop_that_jarvis_did_not_say() {
        for (heard, line, stops) in [
            ("you meet stop tom", "you meet tom", true),
            ("you meet never mind tom", "you never meet tom", true),
            ("you never meet tom", "you never meet tom", false),
            ("about stop your", "about your test", true),
            // The line holds one, or a word like one.
            ("the bus stop is", "the bus stop is closed", false),
            ("the bus stop is stop", "the bus stop is closed", true),
            ("the stop is", "the shop is closed", false),
            ("stop", "stopped", false),
            ("stop stop", "stopped", true),
        ] {
            assert_eq!(
                stops_besides_own(&list(heard), &[&list(line)]),
                stops,
                "{heard}"
            );
        }
    }
}
