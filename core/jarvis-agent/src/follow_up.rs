//! Whether a request points back at the one before it: "No, the other Anna", "and tell Ben
//! too", "do it again for Friday".
//!
//! Every task starts from nothing. Under such a request the prompt says in one line what the
//! owner asked just before and how that ended ([`before`]). The line holds the owner's own
//! earlier words, as the task log keeps them, and nothing else: no answer of the model, no
//! step, nothing from a screen, which would carry what one app shows into another past the
//! flow rule. Only the model reads it. For every gate and every question the owner's words are
//! those of the new request alone.
//!
//! [`points_back`] is a small list of English words. It rather misses such a request than takes
//! one that stands by itself for one: the line would tell the model of a task that nobody means
//! any more, and nothing is learned from a run that has it.

use jarvis_memory::words::{words, Word};
use jarvis_memory::TaskLog;
use jarvis_proto::{SessionConfig, TaskOrigin, TaskSpec};

use crate::prompt;

/// The prompt's line about the request before `task`, when `task` points back at one. `None`
/// for a request that stands by itself, that the owner did not give on this phone or that a
/// skill was found for (the skill says what its words mean), and when it is not certain which
/// request came just before ([`TaskLog::just_before`]).
pub(crate) fn before(task: &TaskSpec, config: &SessionConfig, log: &TaskLog) -> Option<String> {
    let owners = task.origin == TaskOrigin::Phone && config.skill.is_none();
    if !owners || !points_back(&task.text) {
        return None;
    }
    let last = log.just_before(task.asked_ms)?;
    prompt::asked_before(&last.task, last.outcome, &task.text, &config.model)
}

/// What is said before the request itself begins.
const OPENERS: &[&str] = &[
    "actually", "hello", "hey", "hi", "hmm", "oh", "ok", "okay", "sorry", "wait", "well", "yes",
];

/// Words that name nothing and nobody a later "it" or "her" could mean.
const SMALL: &[&str] = &[
    "a", "an", "as", "at", "back", "by", "down", "for", "from", "her", "him", "i", "in", "into",
    "it", "just", "me", "my", "now", "of", "off", "on", "one", "ones", "our", "out", "over",
    "that", "the", "them", "then", "there", "this", "to", "up", "us", "with", "your",
];

/// Words that begin a question or a clause. Beside one of them "it" and "there" mostly stand
/// for nothing: "is it raining", "is there a pharmacy".
const ASKS: &[&str] = &[
    "are", "can", "could", "did", "does", "had", "has", "have", "how", "hows", "is", "may", "must",
    "should", "was", "were", "what", "whats", "when", "whens", "where", "wheres", "which", "who",
    "whos", "why", "will", "would",
];

/// Verbs that a title or words to look for follow: "play Never Again" repeats nothing.
const TITLES: &[&str] = &["google", "play", "search", "watch"];

/// Most words that name something in front of an "again", "instead" or "too" that is about the
/// request: the verb and one thing ("tell Ben too"). With more it is likely part of a message
/// ("text mom thanks again") or of a request that says everything itself.
const FEW: usize = 2;

/// Whether `request` cannot be understood without the one before it:
///
/// - it begins like an answer ("no", "not", "and", "also", "again", "same", "now ... for"), or
/// - it says little more than "again", "instead", "too", "as well" or "also", or
/// - where its verb needs something there is only a word that stands for it ("send it to Ben",
///   "call her", "take me there"), or "the other" or "the same".
pub(crate) fn points_back(request: &str) -> bool {
    let all = words(request);
    // "Hey Jarvis", "please", "can you". The articles count as fillers too, but are looked at.
    let polite = |w: &Word| w.filler && !matches!(w.norm.as_str(), "the" | "a" | "an" | "my");
    let said: Vec<&Word> = all
        .iter()
        .filter(|w| !polite(w))
        .skip_while(|w| OPENERS.contains(&w.norm.as_str()))
        .collect();
    let word = |i: usize| said.get(i).map(|w| w.norm.as_str());
    let Some(first) = word(0) else {
        return false;
    };
    let begins = match (first, word(1)) {
        ("not" | "and" | "also" | "again", _) => true,
        // "No, Anna Smith", "no the other one", but "no alarms tomorrow", "no one ...".
        ("no", next) => {
            let end = said.first().map_or(0, |w| w.end);
            let rest = request.get(end..).unwrap_or_default().trim_start();
            !rest.starts_with(char::is_alphanumeric)
                || next.is_some_and(|n| n == "not" || (n != "one" && SMALL.contains(&n)))
        }
        ("instead", next) => next != Some("of"),
        // "Same as last time" says itself what is meant.
        ("same", next) => !matches!(next, Some("as" | "day")),
        // "Now for Friday", "now one for Ben", but "now set an alarm for 7".
        ("now", _) => {
            let mut rest = said.iter().skip(1).map(|w| w.norm.as_str());
            rest.find(|n| *n == "for" || !SMALL.contains(n)) == Some("for")
        }
        _ => false,
    };
    if begins {
        return true;
    }
    let question = ASKS.contains(&first);
    let title = TITLES.contains(&first);
    // How many words so far name something or somebody.
    let mut named = 0usize;
    for (i, n) in said.iter().map(|w| w.norm.as_str()).enumerate() {
        let (last, next) = (i.checked_sub(1).and_then(word), word(i + 1));
        let small_next = next.is_none_or(|n| SMALL.contains(&n));
        let few = named <= if title { 1 } else { FEW };
        // The place of the thing or the person the verb is about.
        let object = named <= 1 && (small_next || !title);
        let back = match n {
            // What is joined says itself what it means: "turn Wi-Fi off and on again".
            "and" | "but" | "or" | "then" if i > 0 => return false,
            // "When's my appointment again?" asks for something once known.
            "again" => few && !question,
            "instead" => few && next != Some("of"),
            // "Text Anna me too": that is the message.
            "also" | "too" => {
                few && next.is_none() && !matches!(last, Some("i" | "me" | "us" | "you"))
            }
            "well" => few && next.is_none() && last == Some("as"),
            "other" => {
                let idiom = matches!(next, Some("day" | "days" | "hand" | "night" | "way"));
                named <= 1 && last == Some("the") && !idiom
            }
            "same" => named <= 1 && last == Some("the") && !matches!(next, Some("as" | "time")),
            "her" | "him" | "them" => object,
            "it" => {
                let clause = next.is_some_and(|n| ASKS.contains(&n));
                object && named == 1 && !question && !clause
            }
            "there" => {
                let exists = last.is_some_and(|l| ASKS.contains(&l));
                named == 1 && small_next && !exists
            }
            // Mostly it begins a clause: "check that Wi-Fi is on", "remind me that on Friday ...".
            "that" => {
                let thing = matches!(
                    next,
                    None | Some("back" | "down" | "for" | "off" | "one" | "to" | "up")
                );
                named == 1 && thing
            }
            _ => false,
        };
        if back {
            return true;
        }
        let empty = SMALL.contains(&n) || (question && (n == "do" || ASKS.contains(&n)));
        named += usize::from(!empty);
        if named > FEW {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_proto::fixtures::random::{random_text, Rng};

    const POINT_BACK: &[&str] = &[
        "No, the other Anna",
        "no the other anna",
        "No, Anna Smith",
        "No, at 8",
        "No - Ben",
        "no not that one",
        "Not that one",
        "Not Anna, Ben",
        "Sorry, not that Anna",
        "and tell Ben too",
        "And tomorrow?",
        "Also tell Ben",
        "Again",
        "Again, but louder",
        "do it again for Friday",
        "Try again",
        "Call mom again",
        "Remind me again in 10 minutes",
        "The other one",
        "Text the other Anna",
        "I meant the other Anna",
        "Same for Ben",
        "The same for Friday, please",
        "Do the same for Ben",
        "Send the same to Ben",
        "Now for Friday",
        "Now the same for Ben",
        "OK, now do it for Ben",
        "Tell Ben as well",
        "Ben too",
        "Tell Ben also",
        "Turn on Bluetooth too",
        "Send it to Ben instead",
        "Use WhatsApp instead",
        "Instead tell Ben",
        "Make it 8 instead",
        "Can you send it to Ben?",
        "Tell him I'm on my way",
        "Call her",
        "Delete them",
        "Turn it off",
        "Undo that",
        "Send that to Ben",
        "Take me there",
        "How do I get there?",
        "When is her birthday?",
        "Hey Jarvis, play it again",
    ];

    const STAND_ALONE: &[&str] = &[
        "Turn on Dark Mode",
        "Text Anna I'm late",
        "Text Anna and Ben I'm late",
        "Tell Ben I'm coming too",
        "Tell mom I love her",
        "Text Anna me too",
        "Text Anna I'm late again",
        "Text mom thanks again",
        "Remind me to call mom again",
        "Remind me to call mom as well",
        "Ask Ben to send it again",
        "Tell Ben let's meet at 8 instead",
        "Turn Wi-Fi off and on again",
        "Take a screenshot and send it to Ben",
        "Open the last photo and delete it",
        "Call Anna and tell her I'm late",
        "Is it going to rain tomorrow?",
        "What time is it?",
        "What time is it in Tokyo?",
        "Tell me when it rains",
        "Let me know if it rains tomorrow",
        "Is there a pharmacy nearby?",
        "Are there any new messages?",
        "Say there is no school tomorrow",
        "Remind me that the rent is due",
        "Remind me that on Friday we meet at 8",
        "Check that Wi-Fi is on",
        "Make sure that the alarm is set",
        "Tell Ben that I'm on my way",
        "No alarms tomorrow",
        "No more notifications from Shop",
        "No one should see this, hide the album",
        "Now set an alarm for 7",
        "Set an alarm for 7 and another one for 8",
        "Get directions by bus instead of by car",
        "Same day delivery options for the headphones",
        "The screen is too bright",
        "Show me the photos from the other day",
        "Show me the other day's photos",
        "Open Mail and Calendar at the same time",
        "Order the same as last time from Thai Garden",
        "Same as last time from Thai Garden",
        "When's my dentist appointment again?",
        "Search for never again",
        "Play Never Again",
        "Play Me Too",
        "Play It Must Have Been Love",
        "What's on my calendar today?",
        "When is my next appointment?",
        "Open Messages and write to Sam: \"I am on my way\"",
        "Call me a taxi",
        "Turn the volume up",
        // Only English is read.
        "Schalte es wieder aus",
        "Yes",
        "",
        " ... ",
    ];

    #[test]
    fn a_request_that_points_back_is_told_from_one_that_stands_alone() {
        let wrong = |list: &[&'static str], back: bool| -> Vec<&'static str> {
            let list = list.iter().copied();
            list.filter(|r| points_back(r) != back).collect()
        };
        assert_eq!(wrong(POINT_BACK, true), Vec::<&str>::new(), "missed");
        assert_eq!(wrong(STAND_ALONE, false), Vec::<&str>::new(), "taken");
    }

    #[test]
    fn capitals_and_politeness_change_nothing() {
        for (list, back) in [(POINT_BACK, true), (STAND_ALONE, false)] {
            for request in list.iter().filter(|r| r.contains(char::is_alphabetic)) {
                for said in [
                    request.to_uppercase(),
                    request.to_lowercase(),
                    format!("Hey Jarvis, {request}"),
                    format!("{request} please"),
                ] {
                    assert_eq!(points_back(&said), back, "{said}");
                }
            }
        }
    }

    #[test]
    fn any_text_can_be_read() {
        let mut r = Rng::new(21);
        for _ in 0..2_000 {
            points_back(&random_text(&mut r));
        }
    }
}
