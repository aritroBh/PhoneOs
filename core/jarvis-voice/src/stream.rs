//! What one recognition has heard, read so that it does not matter which recogniser listens.
//!
//! A recogniser reports its whole text again and again while the text grows. After a pause one
//! goes on with everything it has; another starts its text over from empty (Apple's on-device
//! recogniser after about two seconds, and it sends the utterance once more before it does).
//! [`Stream`] cuts the text into utterances at the pauses, whatever the recogniser makes of
//! them, and knows the words that are over by what they are, not by their number. While a
//! request is listened for, all of its utterances are kept.

use crate::parse::{
    collapse_whitespace, ends_with_wake_phrase, starts_with_stop, word_list, words, MAX_PARSE_CHARS,
};
use crate::session::{ENDPOINT_SILENCE_MS, LISTEN_NO_SPEECH_MS};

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

/// Words that a recogniser writes shorter, sometimes only at the end of an utterance ("an
/// alarm for seven thirty", then "an alarm for 7:30"; "Doctor", then "Dr."). Compared as it
/// writes them.
const WRITTEN: &[(&str, &str)] = &[
    ("zero", "0"),
    ("one", "1"),
    ("two", "2"),
    ("three", "3"),
    ("four", "4"),
    ("five", "5"),
    ("six", "6"),
    ("seven", "7"),
    ("eight", "8"),
    ("nine", "9"),
    ("ten", "10"),
    ("eleven", "11"),
    ("twelve", "12"),
    ("thirteen", "13"),
    ("fourteen", "14"),
    ("fifteen", "15"),
    ("sixteen", "16"),
    ("seventeen", "17"),
    ("eighteen", "18"),
    ("nineteen", "19"),
    ("twenty", "20"),
    ("thirty", "30"),
    ("forty", "40"),
    ("fifty", "50"),
    ("sixty", "60"),
    ("seventy", "70"),
    ("eighty", "80"),
    ("ninety", "90"),
    ("hundred", "100"),
    // Written as a sign ("%", "$", "€", "°"), which is no word.
    ("percent", ""),
    ("dollar", ""),
    ("dollars", ""),
    ("euro", ""),
    ("euros", ""),
    ("degrees", ""),
    ("first", "1st"),
    ("second", "2nd"),
    ("third", "3rd"),
    ("oclock", ""),
    ("doctor", "dr"),
    ("mister", "mr"),
    ("street", "st"),
    ("saint", "st"),
];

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
    /// The request begins after so many of them.
    asked: usize,
    /// So many of them were heard before Jarvis began the line it says.
    line: usize,
    /// What was said of the request before the recogniser started its text over.
    earlier: String,
    /// The text follows a wake phrase, which the recogniser has dropped from it.
    called: bool,
    /// The utterance being said (what is not over), as written.
    utterance: String,
    /// The request: the utterance being said, and those of the same request before it.
    request: String,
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

/// Where in the latest text something begins.
#[derive(Debug, Clone, Copy, Default)]
struct Places {
    over: usize,
    read: usize,
    asked: usize,
    line: usize,
}

impl Stream {
    /// Takes the recogniser's latest text. `open`: a request is listened for. All that is said
    /// of it is kept, also what the recogniser drops from its text. True when the recogniser
    /// has started its text over.
    pub(crate) fn hear(&mut self, now: u64, text: &str, open: bool) -> bool {
        let (text, cut) = collapse_whitespace(text);
        let found = words(&text);
        if found.is_empty() {
            return false;
        }
        self.cut = cut;
        self.too_long = cut || text.chars().nth(MAX_PARSE_CHARS).is_some();
        let new: Vec<String> = found.iter().map(|w| w.text.clone()).collect();
        let paused = now.saturating_sub(self.changed_ms);
        let goes_on = if open && self.holds_all_of_the_request(&new) {
            self.earlier.clear();
            self.changed_ms = now;
            Some(Places::default())
        } else {
            self.go_on(&new, paused).and_then(|at| {
                let rest = new.get(at.over..).unwrap_or(&[]);
                self.compare(rest, paused, open, at.over == 0)
                    .map(|(more, changed)| {
                        if changed {
                            self.changed_ms = now;
                        }
                        Places {
                            over: at.over + more,
                            ..at
                        }
                    })
            })
        };
        let started_over = goes_on.is_none();
        let at = goes_on.unwrap_or_else(|| {
            self.called = paused < LISTEN_NO_SPEECH_MS && ends_with_wake_phrase(self.unread());
            self.changed_ms = now;
            self.earlier = std::mem::take(&mut self.request);
            Places::default()
        });
        let from = |word: usize| {
            found
                .get(word)
                .and_then(|w| text.get(w.start..))
                .unwrap_or("")
        };
        if !open {
            // Nothing is asked for: a request would begin with the utterance being said.
            self.earlier.clear();
        }
        let asked = if open { at.asked } else { at.over };
        self.utterance = from(at.over).to_owned();
        self.request = if self.earlier.is_empty() {
            from(asked).to_owned()
        } else {
            format!("{} {}", self.earlier, from(asked))
        };
        self.words = new;
        (self.over, self.read, self.asked, self.line) = (at.over, at.read, asked, at.line);
        started_over
    }

    /// Some recognisers that start their text over give the whole of it in the end: what was
    /// dropped, and then what came after it (each by itself, so that a short first part is
    /// not taken for a correction of a long second one).
    fn holds_all_of_the_request(&self, new: &[String]) -> bool {
        let dropped = word_list(&self.earlier);
        let since = self.words.get(self.asked..).unwrap_or(&[]);
        !dropped.is_empty()
            && holds(new, &dropped, CORRECTED_LATE)
                .and_then(|n| holds(new.get(n..)?, since, CORRECTED_LATE))
                .is_some()
    }

    /// Where in `new` begins what began at `over`, `read`, `asked` and `line` in the words
    /// before. `None`: what is over does not stand at its start any more.
    fn go_on(&self, new: &[String], paused: u64) -> Option<Places> {
        let share = if paused < PAUSED_MS {
            CORRECTED
        } else {
            CORRECTED_LATE
        };
        // The whole text is held: then so is its start, if more of it was corrected than of the
        // rest.
        let all = holds(new, &self.words, share).map_or(0, |_| letters(&self.words) / share);
        let place = |before: usize| {
            let before = self.words.get(..before).unwrap_or(&[]);
            find(new, before, all.max(letters(before) / share))
        };
        match (place(self.over), place(self.asked)) {
            (Some(over), Some(asked)) => {
                // Read words that do not stand there any more have become others.
                let behind = |before: usize| {
                    let at = place(before).unwrap_or(over);
                    if before > self.over {
                        at
                    } else {
                        at.min(over)
                    }
                };
                Some(Places {
                    over,
                    read: behind(self.read),
                    asked: asked.min(over),
                    line: behind(self.line),
                })
            }
            // It only lost its last words, while somebody speaks.
            _ if paused < PAUSED_MS && self.words.starts_with(new) => Some(Places {
                over: new.len(),
                read: self.read.min(new.len()),
                asked: self.asked.min(new.len()),
                line: self.line.min(new.len()),
            }),
            _ => None,
        }
    }

    /// Compares what follows the words that are over with the utterance before: how many more
    /// words are over now, and whether somebody spoke. `None`: the text has started over
    /// (`first`: no words are over in it, which would show that it has not).
    fn compare(
        &self,
        rest: &[String],
        paused: u64,
        open: bool,
        first: bool,
    ) -> Option<(usize, bool)> {
        let said = self.utterance();
        if rest == said {
            return Some((0, false));
        }
        if rest.is_empty() {
            // It took its last words back; or it has started over with the same words as
            // those that are over, when that is most of the text.
            let kept = self.words.get(..self.over).unwrap_or(&[]);
            let taken_back = paused < PAUSED_MS || letters(said) * 2 <= letters(kept);
            return taken_back.then_some((0, false));
        }
        let (share, pause) = match (paused < PAUSED_MS, open) {
            (true, _) => (CORRECTED, ENDPOINT_SILENCE_MS),
            (false, true) => (CORRECTED_LATE, PAUSED_MS),
            (false, false) => (CORRECTED_LATE, ENDPOINT_SILENCE_MS),
        };
        match holds(rest, said, share) {
            // Nobody spoke: the recogniser corrected its words, or took the last back.
            Some(n) if n == rest.len() && paused >= PAUSED_MS => Some((0, false)),
            // More words after a pause, in a text that keeps everything.
            Some(n) if paused >= pause => Some((n, true)),
            Some(_) => Some((0, true)),
            // Other words: said after a pause, or too few to be the ones before, corrected.
            None if first && (paused >= PAUSED_MS || letters(rest) * 3 < letters(said) * 2) => None,
            None => Some((0, true)),
        }
    }

    /// All its words so far are read: none is read again.
    pub(crate) fn mark_read(&mut self) {
        self.close();
        self.read = self.over;
        self.line = self.over;
        self.called = false;
    }

    /// All its words so far are over: none belongs to a request that comes. A stop in them
    /// may still be read.
    pub(crate) fn close(&mut self) {
        self.over = self.words.len();
        self.asked = self.over;
        self.earlier.clear();
        self.utterance.clear();
        self.request.clear();
    }

    /// No stop in its words so far is meant for the task that has just started. They stay
    /// what they are of the request that is listened for.
    pub(crate) fn mark_stops_read(&mut self) {
        self.read = self.words.len();
    }

    /// The request begins in the utterance being said, after `skipped` of its words, whatever
    /// was said before.
    pub(crate) fn ask(&mut self, skipped: usize) {
        let from = words(&self.utterance)
            .get(skipped)
            .map_or(self.utterance.len(), |w| w.start);
        self.utterance = self.utterance.get(from..).unwrap_or("").to_owned();
        self.earlier.clear();
        self.request.clone_from(&self.utterance);
        self.over += skipped;
        self.asked = self.over;
    }

    /// Jarvis begins to speak: from here on its own voice may be heard.
    pub(crate) fn line_begins(&mut self) {
        self.line = self.words.len();
    }

    /// The words heard since Jarvis began to speak.
    pub(crate) fn since_line(&self) -> &[String] {
        self.words.get(self.line..).unwrap_or(&[])
    }

    /// Nothing was heard yet.
    pub(crate) fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The text is longer than what is read of a transcript ([`MAX_PARSE_CHARS`]).
    pub(crate) fn is_too_long(&self) -> bool {
        self.too_long
    }

    /// When its words last changed (not when the same ones came again).
    pub(crate) fn changed_ms(&self) -> u64 {
        self.changed_ms
    }

    /// The words that are not read yet, over or not.
    pub(crate) fn unread(&self) -> &[String] {
        self.words.get(self.read..).unwrap_or(&[])
    }

    /// The words not read yet begin with a stop phrase, and the wake phrase came before them,
    /// in the text that the recogniser has dropped.
    pub(crate) fn stops_after_a_pause(&self) -> bool {
        self.called && self.read == 0 && starts_with_stop(&self.words)
    }

    /// The words of the utterance being said.
    pub(crate) fn utterance(&self) -> &[String] {
        self.words.get(self.over..).unwrap_or(&[])
    }

    /// The utterance being said, as written.
    pub(crate) fn utterance_text(&self) -> &str {
        &self.utterance
    }

    /// All that was said of the request, as written.
    pub(crate) fn request_text(&self) -> &str {
        &self.request
    }

    /// Its end is missing.
    pub(crate) fn is_cut(&self) -> bool {
        self.cut
    }
}

/// `heard` may be what a recogniser made of `said`, or its beginning.
pub(crate) fn sounds_like(heard: &str, said: &str) -> bool {
    let begins = said.starts_with(heard) && heard.chars().nth(2).is_some();
    let (heard, said) = ([heard.to_owned()], [said.to_owned()]);
    begins || holds(&heard, &said, CORRECTED).is_some()
}

fn letters(words: &[String]) -> usize {
    words.iter().map(|w| plain(w).chars().count()).sum()
}

/// `word` as it is compared.
fn plain(word: &str) -> &str {
    WRITTEN
        .iter()
        .find_map(|(said, written)| (*said == word).then_some(*written))
        .unwrap_or(word)
}

/// How many words of `text` hold the words of `said` at its start, with at most one in `share`
/// of their letters different; `None`: it does not begin with them.
fn holds(text: &[String], said: &[String], share: usize) -> Option<usize> {
    find(text, said, letters(said) / share)
}

/// The same with at most `allowed` letters different. Longer texts than are ever read are
/// compared word for word.
fn find(text: &[String], said: &[String], allowed: usize) -> Option<usize> {
    if text.starts_with(said) {
        return Some(said.len());
    }
    let letters: Vec<char> = said.iter().flat_map(|w| plain(w).chars()).collect();
    if letters.len() > MAX_PARSE_CHARS {
        return None;
    }
    // The edits that make the first n letters of `said` the letters of `text` read so far.
    let mut edits: Vec<usize> = (0..=letters.len()).collect();
    let mut best: Option<(usize, usize)> = None;
    let mut read = 0usize;
    for (at, word) in text.iter().enumerate() {
        let word = plain(word);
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
        // A word without letters ("percent") goes with the one before it.
        let better = |least: usize| now < least || (now == least && word.is_empty());
        if now <= allowed && best.is_none_or(|(least, _)| better(least)) {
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

    /// The same while a request is listened for.
    fn asked(texts: &[(u64, &str)]) -> Stream {
        let mut stream = Stream::default();
        let mut now = 0;
        for (later, text) in texts {
            now += later;
            stream.hear(now, text, true);
        }
        stream
    }

    /// A request goes on over its pauses, whatever the recogniser does with its text.
    #[test]
    fn a_request_is_all_of_its_utterances() {
        let whole = "Send a message to Bob Smith That I will be late";
        for texts in [
            // It keeps everything.
            &[
                (0, "Send a message to Bob Smith"),
                (3_000, "Send a message to Bob Smith That"),
                (300, "Send a message to Bob Smith That I will be late"),
            ][..],
            // It starts over after the pause.
            &[
                (0, "Send a message to Bob Smith"),
                (3_000, "That"),
                (300, "That I will be late"),
            ],
            // After a closing repeat that corrects a word.
            &[
                (0, "Send a massage to Bob Smith"),
                (1_900, "Send a massage to Bob Smith"),
                (100, "That"),
                (300, "That I will be late"),
            ],
            // After a closing repeat that brings the last word.
            &[
                (0, "Send a message to Bob"),
                (1_900, "Send a message to Bob Smith"),
                (200, "That"),
                (300, "That I will be late"),
            ],
            // It starts over, and gives the whole of it in the end.
            &[
                (0, "Send a message to Bob Smith"),
                (3_000, "That"),
                (300, "That I will be late"),
                (400, "Send a message to Bob Smith That I will be late"),
            ],
        ] {
            let request = asked(texts).request_text().replace("massage", "message");
            assert_eq!(request, whole, "{texts:?}");
        }
        // It starts over twice.
        let s = asked(&[(0, "Milk"), (3_000, "eggs"), (3_000, "and bread")]);
        assert_eq!(s.request_text(), "Milk eggs and bread");
        // What follows begins like the first part.
        let s = asked(&[
            (0, "OK Jarvis"),
            (1_650, "OK Jarvis notes"),
            (2_300, "Jarvis,"),
            (300, "Jarvis, call Bob"),
        ]);
        assert_eq!(s.request_text(), "OK Jarvis notes Jarvis, call Bob");
        // The first part is short, what follows is long.
        let s = asked(&[
            (0, "Milk"),
            (3_000, "And then a loaf of bread from the baker"),
            (300, "And then a loaf of bread from the baker on the corner"),
        ]);
        assert_eq!(
            s.request_text(),
            "Milk And then a loaf of bread from the baker on the corner"
        );
    }

    /// The request begins with the utterance in which it was asked for.
    #[test]
    fn talk_before_a_request_is_no_part_of_it() {
        let mut s = heard(&[
            (0, "What shall we eat"),
            (2_000, "What shall we eat hey"),
            (300, "What shall we eat hey Jarvis"),
        ]);
        s.hear(3_500, "What shall we eat hey Jarvis, open", true);
        s.hear(3_800, "What shall we eat hey Jarvis, open Mail", true);
        assert_eq!(s.request_text(), "hey Jarvis, open Mail");
        assert_eq!(s.utterance, "open Mail");
        let mut s = heard(&[(0, "What shall we eat"), (2_000, "Hey Jarvis")]);
        s.hear(4_100, "open Mail", true);
        assert_eq!(s.request_text(), "Hey Jarvis open Mail");
    }

    /// While somebody speaks, other words are a correction, not another part.
    #[test]
    fn a_correction_replaces_what_it_corrects() {
        for (texts, request) in [
            (
                &[(0, "recognise speech"), (300, "wreck a nice beach")][..],
                "wreck a nice beach",
            ),
            (&[(0, "call"), (300, "carl is here")], "carl is here"),
            (
                &[(0, "Timer five minutes"), (2_000, "Timer 5 minutes.")],
                "Timer 5 minutes.",
            ),
            (
                &[
                    (0, "set an alarm for seven thirty"),
                    (1_900, "Set an alarm for 7:30."),
                ],
                "Set an alarm for 7:30.",
            ),
            // In the end the first part is written differently.
            (
                &[
                    (0, "Doctor May"),
                    (1_300, "Doctor May tell her that I will be late"),
                    (1_100, "Dr. May, tell her that I will be late."),
                ],
                "Dr. May, tell her that I will be late.",
            ),
            (
                &[
                    (0, "At noon"),
                    (1_300, "At noon tell her that I will be late for dinner"),
                    (1_100, "12 PM, tell her that I will be late for dinner."),
                ],
                "12 PM, tell her that I will be late for dinner.",
            ),
            (
                &[
                    (0, "set the volume to fifty percent"),
                    (1_900, "Set the volume to 50% and"),
                    (300, "Set the volume to 50% and go on"),
                ],
                "Set the volume to 50% and go on",
            ),
        ] {
            assert_eq!(asked(texts).request_text(), request, "{texts:?}");
        }
    }

    #[test]
    fn a_text_that_keeps_everything_is_cut_at_the_pause() {
        let s = heard(&[
            (0, "What shall we eat"),
            (2_000, "What shall we eat hey"),
            (300, "What shall we eat hey Jarvis, open Mail"),
        ]);
        assert_eq!(s.utterance, "hey Jarvis, open Mail");
        assert_eq!(s.unread().len(), 8);
        // Without a pause it is one utterance.
        let s = heard(&[
            (0, "What shall we eat"),
            (300, "What shall we eat hey Jarvis"),
        ]);
        assert_eq!(s.utterance, "What shall we eat hey Jarvis");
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
        assert_eq!(s.utterance, "Hey Jarvis");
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
        assert_eq!(s.utterance, "Hey Jarvis, open Mail");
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
        assert_eq!(s.utterance, "hey");
        let mut s = heard(&[(0, "What shall we eat"), (1_600, "What shall we eat the")]);
        assert_eq!(s.utterance, "the");
        s.hear(3_000, "What shall we eat", false);
        assert_eq!(s.utterance, "");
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

    /// "Jarvis", a pause, and the recogniser has dropped it from its text: a stop phrase that
    /// comes next follows it.
    #[test]
    fn a_stop_may_follow_the_wake_phrase_after_a_pause() {
        for (before, pause, then, stops) in [
            ("Hey Jarvis", 2_500, "stop", true),
            ("What shall we eat, Jarvis", 2_500, "never mind", true),
            ("Hey Jarvis", 2_500, "and stop", false),
            ("Hey Jarvis", 9_000, "stop", false),
            ("Jarvis knows", 2_500, "stop", false),
        ] {
            let mut s = heard(&[(0, before), (pause, then)]);
            assert_eq!(s.stops_after_a_pause(), stops, "{before} {then}");
            s.hear(pause + 300, &format!("{then} it"), false);
            assert_eq!(s.stops_after_a_pause(), stops, "{before} {then}");
            s.mark_read();
            assert!(!s.stops_after_a_pause());
        }
    }

    #[test]
    fn a_text_without_words_changes_nothing() {
        let mut s = heard(&[(0, "Hey Jarvis, open Mail")]);
        s.hear(300, "", false);
        s.hear(600, " \u{2026} ", false);
        assert_eq!(s.utterance, "Hey Jarvis, open Mail");
    }

    #[test]
    fn long_and_cut_texts_are_marked() {
        let long = "word ".repeat(MAX_PARSE_CHARS / 5 + 1);
        assert!(heard(&[(0, long.as_str())]).is_too_long());
        assert!(!heard(&[(0, "word word")]).is_too_long());
        let padded = format!("Hey Jarvis{}open Mail", " ".repeat(20_000));
        let s = heard(&[(0, padded.as_str())]);
        assert!(s.is_too_long() && s.is_cut());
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
            // Numbers and signs, written out: the words after them are new.
            ("at 7 30 hey", "at seven thirty", Some(3), Some(3)),
            ("to 50 hey", "to fifty percent", Some(2), Some(2)),
            ("to fifty percent hey", "to 50", Some(3), Some(3)),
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
#[cfg(test)]
mod strength;
