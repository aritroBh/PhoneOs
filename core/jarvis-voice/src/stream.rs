//! What one recognition has heard, read so that it does not matter which recogniser listens.
//!
//! A recogniser reports its whole text again and again while the text grows. After a pause one
//! goes on with everything it has; another starts its text over from empty (Apple's on-device
//! recogniser after about two seconds, and it sends the utterance once more before it does).
//! [`Stream`] cuts the text into utterances at the pauses, whatever the recogniser makes of
//! them, and knows the words that are over by what they are, not by their number.

use crate::parse::{collapse_whitespace, parse_utterance, words, Utterance, MAX_PARSE_CHARS};
use crate::session::ENDPOINT_SILENCE_MS;

/// While somebody speaks, a recogniser's text changes several times a second. So a change
/// this long after the last one that brings no new word is a correction, and words that do
/// not go on with those before them are a new utterance.
const PAUSED_MS: u64 = 1_000;

/// Recognisers correct themselves while they listen: a text goes on with earlier words when at
/// most one in so many of their letters differs.
const CORRECTED: usize = 3;
/// The same after a pause, where short texts that only look alike are said one after the other
/// ("Call …", then "Carl"; "Add milk", then "Add mint").
const CORRECTED_LATE: usize = 5;

/// One recognition, or one arming of the wake word until its next final transcript.
#[derive(Debug, Clone, Default)]
pub(crate) struct Stream {
    /// The words of the latest text.
    words: Vec<String>,
    /// So many of them are over: a pause came after them, or they are read.
    over: usize,
    /// So many of them are read: a stop in them has acted, or they were said before there was
    /// anything to stop.
    read: usize,
    /// The utterance being said (what is not over), as written.
    utterance: String,
    /// When its words last changed.
    changed_ms: u64,
    /// The text is longer than what is read of a transcript.
    too_long: bool,
    /// Its end is missing: it was longer than what is taken in at all.
    cut: bool,
    /// Some of it was heard while it could start nothing, or belongs to an exchange that has
    /// ended. None of it may start anything later, so the session replaces the recognition
    /// before the wake phrase counts again.
    pub(crate) stale: bool,
}

impl Stream {
    /// Takes the recogniser's latest text. `open`: a request is listened for, and all of it
    /// belongs together, whatever the pauses in it.
    pub(crate) fn hear(&mut self, now: u64, text: &str, open: bool) {
        let (text, cut) = collapse_whitespace(text);
        self.cut = cut;
        self.too_long = cut || text.chars().nth(MAX_PARSE_CHARS).is_some();
        let found = words(&text);
        if found.is_empty() {
            return;
        }
        let new: Vec<String> = found.iter().map(|w| w.text.clone()).collect();
        let paused = now.saturating_sub(self.changed_ms);
        // What is over stands at the start of a text that keeps everything. If it does not,
        // the text has started over and all of it is new; but not when it only lost its last
        // words while somebody speaks.
        let done = self.words.get(..self.over).unwrap_or(&[]);
        let (mut over, read) = match (
            holds(&new, done, CORRECTED),
            holds(&new, self.words.get(..self.read).unwrap_or(&[]), CORRECTED),
        ) {
            (Some(over), Some(read)) => (over, read.min(over)),
            _ if paused < PAUSED_MS && done.starts_with(&new) => {
                (new.len(), self.read.min(new.len()))
            }
            _ => (0, 0),
        };
        let said = self.utterance();
        let rest = new.get(over..).unwrap_or(&[]);
        if rest != said {
            let share = if paused < PAUSED_MS {
                CORRECTED
            } else {
                CORRECTED_LATE
            };
            match holds(rest, said, share) {
                // Nobody spoke: the recogniser corrected its words, or took the last back.
                Some(n) if n == rest.len() && paused >= PAUSED_MS => {}
                None if rest.is_empty() => {}
                // More words after a pause, in a text that keeps everything.
                Some(n) if paused >= ENDPOINT_SILENCE_MS && !open => {
                    over += n;
                    self.changed_ms = now;
                }
                _ => self.changed_ms = now,
            }
        }
        self.utterance = found
            .get(over)
            .and_then(|w| text.get(w.start..))
            .unwrap_or("")
            .to_owned();
        self.words = new;
        self.over = over;
        self.read = read;
    }

    /// All its words so far are read: none is read again.
    pub(crate) fn mark_read(&mut self) {
        self.over = self.words.len();
        self.read = self.over;
        self.utterance.clear();
    }

    /// Nothing was heard yet.
    pub(crate) fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The text is longer than what is read of a transcript ([`MAX_PARSE_CHARS`]).
    pub(crate) fn is_too_long(&self) -> bool {
        self.too_long
    }

    /// The words that are not read yet, over or not.
    pub(crate) fn unread(&self) -> &[String] {
        self.words.get(self.read..).unwrap_or(&[])
    }

    /// The words of the utterance being said.
    pub(crate) fn utterance(&self) -> &[String] {
        self.words.get(self.over..).unwrap_or(&[])
    }

    /// The utterance being said, as written.
    pub(crate) fn utterance_text(&self) -> &str {
        &self.utterance
    }

    /// The utterance being said, read.
    pub(crate) fn read_utterance(&self) -> Utterance {
        let mut heard = parse_utterance(&self.utterance);
        heard.too_long |= self.cut;
        heard
    }
}

/// How many words of `text` hold the words of `said` at its start, with at most one in `share`
/// of their letters different; `None`: it does not begin with them. Longer texts than are ever
/// read are compared word for word.
fn holds(text: &[String], said: &[String], share: usize) -> Option<usize> {
    if text.starts_with(said) {
        return Some(said.len());
    }
    let letters: Vec<char> = said.iter().flat_map(|w| w.chars()).collect();
    if letters.len() > MAX_PARSE_CHARS {
        return None;
    }
    let allowed = letters.len() / share;
    // The edits that make the first n letters of `said` the letters of `text` read so far.
    let mut edits: Vec<usize> = (0..=letters.len()).collect();
    let mut best: Option<(usize, usize)> = None;
    let mut read = 0usize;
    for (at, word) in text.iter().enumerate() {
        for c in word.chars() {
            read += 1;
            if read > letters.len() + allowed {
                return best.map(|(_, n)| n);
            }
            let mut left = read;
            let mut diagonal = edits.first_mut().map_or(0, |e| std::mem::replace(e, read));
            for (edit, letter) in edits.iter_mut().skip(1).zip(&letters) {
                let next = (diagonal + usize::from(*letter != c))
                    .min(*edit + 1)
                    .min(left + 1);
                diagonal = std::mem::replace(edit, next);
                left = next;
            }
        }
        let now = edits.last().copied().unwrap_or(usize::MAX);
        if now <= allowed && best.is_none_or(|(edits, _)| now < edits) {
            best = Some((now, at + 1));
        }
    }
    best.map(|(_, n)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds `texts` as (milliseconds since the one before, text), while no request is
    /// listened for.
    fn heard(texts: &[(u64, &str)]) -> Stream {
        let mut stream = Stream::default();
        let mut now = 0;
        for (later, text) in texts {
            now += later;
            stream.hear(now, text, false);
        }
        stream
    }

    #[test]
    fn a_request_is_not_cut_at_its_pauses() {
        let mut s = heard(&[
            (0, "What shall we eat"),
            (2_000, "What shall we eat hey Jarvis"),
        ]);
        s.hear(3_000, "What shall we eat hey Jarvis, open", true);
        s.hear(9_000, "What shall we eat hey Jarvis, open Mail", true);
        assert_eq!(s.utterance_text(), "hey Jarvis, open Mail");
    }

    #[test]
    fn a_text_that_keeps_everything_is_cut_at_the_pause() {
        let s = heard(&[
            (0, "What shall we eat"),
            (2_000, "What shall we eat hey"),
            (300, "What shall we eat hey Jarvis, open Mail"),
        ]);
        assert_eq!(s.utterance_text(), "hey Jarvis, open Mail");
        assert_eq!(s.unread().len(), 8);
        // Without a pause it is one utterance.
        let s = heard(&[
            (0, "What shall we eat"),
            (300, "What shall we eat hey Jarvis"),
        ]);
        assert_eq!(s.utterance_text(), "What shall we eat hey Jarvis");
    }

    #[test]
    fn a_text_that_starts_over_is_a_new_utterance() {
        let s = heard(&[
            (0, "What shall we eat"),
            // The closing repeat, then the next words.
            (1_900, "What shall we eat?"),
            (600, "Hey"),
            (300, "Hey Jarvis"),
        ]);
        assert_eq!(s.utterance_text(), "Hey Jarvis");
        assert_eq!(s.unread(), ["hey", "jarvis"]);
    }

    /// The recogniser corrects words that are over ("massage", "Smyth"), as recognisers do
    /// when more context comes.
    #[test]
    fn words_that_are_over_may_be_corrected() {
        let s = heard(&[
            (0, "send a massage to Bob Smyth"),
            (2_000, "send a massage to Bob Smyth hey"),
            (300, "Send a message to Bob Smith. Hey Jarvis, open Mail"),
        ]);
        assert_eq!(s.utterance_text(), "Hey Jarvis, open Mail");
    }

    /// The same words again, a correction and words taken back are not new speech: a pause
    /// goes on over them.
    #[test]
    fn a_pause_goes_on_over_a_correction() {
        let s = heard(&[
            (0, "What shell we eat"),
            (1_200, "What shall we eat"),
            (600, "What shall we eat hey"),
        ]);
        assert_eq!(s.utterance_text(), "hey");
        let mut s = heard(&[(0, "What shall we eat"), (1_600, "What shall we eat the")]);
        assert_eq!(s.utterance_text(), "the");
        s.hear(3_000, "What shall we eat", false);
        assert_eq!(s.utterance_text(), "");
    }

    #[test]
    fn read_words_are_not_read_again() {
        let mut s = heard(&[(0, "music. Jarvis, stop the")]);
        s.mark_read();
        assert!(s.unread().is_empty());
        // The same text, corrected, grown, and shortened while somebody speaks.
        s.hear(100, "Music. Jarvis, stop their", false);
        assert!(s.unread().is_empty(), "{:?}", s.unread());
        s.hear(200, "Music. Jarvis, stop the band plays", false);
        assert_eq!(s.unread(), ["band", "plays"]);
        let mut s = heard(&[(0, "stop stop")]);
        s.mark_read();
        s.hear(300, "Stop", false);
        assert!(s.unread().is_empty(), "{:?}", s.unread());
        // Said again after a pause, by a recogniser that starts its text over: new words.
        let mut s = heard(&[(0, "Jarvis, stop"), (1_900, "Jarvis, stop")]);
        s.mark_read();
        s.hear(4_000, "Jarvis", false);
        s.hear(4_300, "Jarvis, stop", false);
        assert_eq!(s.unread(), ["jarvis", "stop"]);
    }

    #[test]
    fn a_text_without_words_changes_nothing() {
        let mut s = heard(&[(0, "Hey Jarvis, open Mail")]);
        s.hear(300, "", false);
        s.hear(600, " \u{2026} ", false);
        assert_eq!(s.utterance_text(), "Hey Jarvis, open Mail");
    }

    #[test]
    fn long_and_cut_texts_are_marked() {
        let long = "word ".repeat(MAX_PARSE_CHARS / 5 + 1);
        assert!(heard(&[(0, long.as_str())]).is_too_long());
        assert!(!heard(&[(0, "word word")]).is_too_long());
        let padded = format!("Hey Jarvis{}open Mail", " ".repeat(20_000));
        let s = heard(&[(0, padded.as_str())]);
        assert!(s.is_too_long() && s.read_utterance().too_long);
    }

    #[test]
    fn what_holds_what() {
        let list = |text: &str| -> Vec<String> { text.split(' ').map(str::to_owned).collect() };
        for (text, said, while_speaking, after_a_pause) in [
            ("call mom now", "call mom", Some(2), Some(2)),
            ("call tom now", "call mom", Some(2), Some(2)),
            (
                "set a timer for 5 minutes now",
                "set a timer for five minutes",
                Some(6),
                Some(6),
            ),
            ("web site opens", "website", Some(2), Some(2)),
            ("anything", "", Some(0), Some(0)),
            ("carl", "call", Some(1), None),
            ("add mint", "add milk", Some(2), None),
            ("order", "order a pizza", None, None),
            ("opening hours", "open", None, None),
            ("that i will", "send a message to bob", None, None),
        ] {
            let said = if said.is_empty() { vec![] } else { list(said) };
            let text = list(text);
            assert_eq!(holds(&text, &said, CORRECTED), while_speaking, "{text:?}");
            assert_eq!(
                holds(&text, &said, CORRECTED_LATE),
                after_a_pause,
                "{text:?}"
            );
        }
    }
}
