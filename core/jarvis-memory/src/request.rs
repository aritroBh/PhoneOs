//! Reading a request for one purpose: whether what was done for it once may be done again
//! for the same words, and how far.
//!
//! The word lists below only ever hold a routine back. A word that is missing from one costs
//! a model call or is caught by what the screen shows (`crate::look`); no list lets
//! something through that the screen does not confirm. They are English with the common
//! words of a few other languages; a request in a language they do not know is answered by
//! the model at the end (its first word is no known command).

use std::collections::BTreeSet;

use jarvis_proto::SkillContext;

use crate::flow::{fnv1a64, Bindings};
use crate::intent::is_slotted;
use crate::words::{has_number, holds, mentions, tokens, words};

/// Verbs that ask for something to be done. A request that starts with one and holds no word
/// of [`QUESTIONS`] is finished when its steps are; every other request may want to be told
/// something, so the model reads the last screen.
const COMMANDS: &[&str] = &[
    "accept",
    "activate",
    "add",
    "adjust",
    "allow",
    "answer",
    "approve",
    "archive",
    "arrange",
    "ask",
    "attach",
    "block",
    "book",
    "boost",
    "brighten",
    "bring",
    "buy",
    "call",
    "cancel",
    "capture",
    "change",
    "clean",
    "clear",
    "click",
    "clock",
    "close",
    "collapse",
    "compose",
    "confirm",
    "connect",
    "continue",
    "copy",
    "create",
    "crop",
    "cut",
    "deactivate",
    "decline",
    "decrease",
    "delete",
    "deny",
    "dial",
    "dim",
    "disable",
    "disconnect",
    "discard",
    "dismiss",
    "download",
    "draft",
    "draw",
    "drop",
    "duplicate",
    "edit",
    "email",
    "empty",
    "enable",
    "end",
    "enter",
    "erase",
    "exit",
    "expand",
    "facetime",
    "favorite",
    "fill",
    "finish",
    "flag",
    "flip",
    "follow",
    "forward",
    "go",
    "greet",
    "hang",
    "hide",
    "highlight",
    "import",
    "increase",
    "insert",
    "install",
    "invite",
    "join",
    "keep",
    "launch",
    "leave",
    "let",
    "like",
    "load",
    "lock",
    "log",
    "login",
    "logout",
    "lower",
    "mail",
    "make",
    "mark",
    "message",
    "minimize",
    "mirror",
    "move",
    "mute",
    "navigate",
    "open",
    "order",
    "pair",
    "paste",
    "pause",
    "pay",
    "pick",
    "pin",
    "place",
    "play",
    "post",
    "press",
    "print",
    "publish",
    "pull",
    "purchase",
    "push",
    "put",
    "quit",
    "raise",
    "react",
    "reboot",
    "record",
    "redo",
    "refresh",
    "reject",
    "remind",
    "remove",
    "rename",
    "renew",
    "reorder",
    "reopen",
    "repeat",
    "replace",
    "reply",
    "report",
    "request",
    "reschedule",
    "reserve",
    "reset",
    "resize",
    "respond",
    "restart",
    "restore",
    "resume",
    "retry",
    "return",
    "reverse",
    "rotate",
    "run",
    "save",
    "say",
    "scan",
    "schedule",
    "scroll",
    "search",
    "select",
    "send",
    "set",
    "share",
    "shuffle",
    "shut",
    "signin",
    "signout",
    "signup",
    "silence",
    "skip",
    "sleep",
    "snooze",
    "sort",
    "start",
    "stop",
    "store",
    "submit",
    "subscribe",
    "swipe",
    "switch",
    "sync",
    "take",
    "tap",
    "tell",
    "text",
    "throw",
    "tick",
    "tip",
    "toggle",
    "transfer",
    "trash",
    "turn",
    "tweet",
    "type",
    "unblock",
    "undo",
    "unfollow",
    "uninstall",
    "unlock",
    "unmute",
    "unpin",
    "unsubscribe",
    "untick",
    "update",
    "upgrade",
    "upload",
    "use",
    "visit",
    "wake",
    "wish",
    "write",
    "zoom",
];

/// Words of a question. Anywhere in the fixed part of a request they mean that something is
/// to be told.
const QUESTIONS: &[&str] = &[
    "what",
    "whats",
    "when",
    "whens",
    "where",
    "wheres",
    "whether",
    "which",
    "who",
    "whom",
    "whos",
    "whose",
    "why",
    "how",
    "hows",
    "check",
    "find",
    "wie",
    "was",
    "wann",
    "wo",
    "wer",
    "warum",
    "welche",
    "welcher",
    "welches",
    "que",
    "qu\u{e9}",
    "cu\u{e1}ndo",
    "d\u{f3}nde",
    "qui",
    "quand",
    "o\u{f9}",
    "combien",
    "comment",
    "pourquoi",
    "cosa",
    "quando",
    "dove",
    "quanto",
];

/// Verbs that turn into a question with "me" or "us" behind them ("tell me", "show us").
const TELLING: &[&str] = &[
    "tell", "show", "give", "read", "let", "ask", "inform", "send",
];

/// Commands that ask for nothing but to be somewhere.
const GOING: &[&str] = &[
    "go", "launch", "navigate", "open", "reopen", "return", "scroll", "show", "view", "visit",
];

/// Verbs that stand on the rows and links of apps, next to [`COMMANDS`]: nobody says them to
/// Jarvis as the first word of a request.
const ON_CONTROLS: &[&str] = &[
    "agree",
    "apply",
    "begin",
    "bookmark",
    "check",
    "claim",
    "donate",
    "enrol",
    "enroll",
    "generate",
    "get",
    "heart",
    "love",
    "rate",
    "redeem",
    "register",
    "rsvp",
    "sign",
    "star",
    "translate",
    "try",
    "verify",
    "vote",
    "withdraw",
];

/// Whether the name of a control asks for something to be done ("Add to Favourites", "Mark as
/// read") and not only to be somewhere ("Show all"). English, as its lists are; a name in a
/// language the safety gate does not know is asked about before this is.
pub fn asks_for_a_deed(name: &str) -> bool {
    let is_verb = |w: &String| {
        let w = w.as_str();
        ON_CONTROLS.contains(&w) || (COMMANDS.contains(&w) && !GOING.contains(&w))
    };
    tokens(name).iter().any(is_verb)
}

/// Days counted from now, and words for "later".
const DAYS: &[&str] = &[
    "today",
    "todays",
    "tonight",
    "tonights",
    "tomorrow",
    "tomorrows",
    "yesterday",
    "yesterdays",
    "ago",
    "later",
    "soon",
    "weekend",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    // German, French, Spanish, Italian, Portuguese, Dutch.
    "heute",
    "morgen",
    "\u{fc}bermorgen",
    "gestern",
    "sp\u{e4}ter",
    "montag",
    "dienstag",
    "mittwoch",
    "donnerstag",
    "freitag",
    "samstag",
    "sonntag",
    "aujourdhui",
    "demain",
    "hier",
    "hoy",
    "ma\u{f1}ana",
    "ayer",
    "oggi",
    "domani",
    "ieri",
    "hoje",
    "amanh\u{e3}",
    "ontem",
    "vandaag",
    "gisteren",
];

/// As many as there are.
const MANY: &[&str] = &[
    "all",
    "every",
    "each",
    "everything",
    "everyone",
    "everybody",
    "both",
    "alle",
    "allen",
    "alles",
    "jede",
    "jeden",
    "jeder",
    "jedes",
    "tous",
    "toutes",
    "chaque",
    "todos",
    "todas",
    "cada",
    "tutti",
    "tutte",
    "ogni",
    "elke",
];

/// Conditions.
const CONDITIONS: &[&str] = &[
    "if",
    "unless",
    "while",
    "until",
    "once",
    "whenever",
    "otherwise",
    "instead",
    "depending",
    "wenn",
    "falls",
    "sobald",
    "si",
    "quand",
    "cuando",
    "se",
    "quando",
    "als",
];

/// Places in a list that changes, something else than before, here and now.
const PLACES: &[&str] = &[
    "latest",
    "newest",
    "oldest",
    "recent",
    "last",
    "next",
    "previous",
    "first",
    "second",
    "third",
    "upcoming",
    "unread",
    "missed",
    "pending",
    "remaining",
    "overdue",
    "due",
    "cheapest",
    "nearest",
    "closest",
    "biggest",
    "smallest",
    "largest",
    "highest",
    "lowest",
    "fastest",
    "shortest",
    "longest",
    "best",
    "worst",
    "top",
    "most",
    "least",
    "popular",
    "trending",
    "another",
    "different",
    "else",
    "random",
    "any",
    "anything",
    "something",
    "whatever",
    "here",
    "nearby",
    "near",
    "closeby",
    // German, French, Spanish, Italian, Portuguese, Dutch.
    "neueste",
    "neuesten",
    "neuester",
    "neuestes",
    "letzte",
    "letzten",
    "letzter",
    "letztes",
    "n\u{e4}chste",
    "n\u{e4}chsten",
    "n\u{e4}chster",
    "n\u{e4}chstes",
    "erste",
    "ersten",
    "erster",
    "erstes",
    "dernier",
    "derni\u{e8}re",
    "derniers",
    "prochain",
    "prochaine",
    "premier",
    "premi\u{e8}re",
    "\u{fa}ltimo",
    "\u{fa}ltima",
    "\u{fa}ltimos",
    "\u{fa}ltimas",
    "pr\u{f3}ximo",
    "pr\u{f3}xima",
    "siguiente",
    "primero",
    "primera",
    "ultimo",
    "ultima",
    "ultimi",
    "prossimo",
    "prossima",
    "primo",
    "prima",
    "primeiro",
    "primeira",
    "nieuwste",
    "laatste",
    "volgende",
    "eerste",
];

/// Whether what `word` stands for has to be looked up each time: it moves from one day,
/// place or list to the next, or makes a condition.
fn moves(word: &str) -> bool {
    [DAYS, MANY, CONDITIONS, PLACES]
        .iter()
        .any(|list| list.contains(&word))
}

/// Units behind a number that make a time counted from now ("in 10 minutes").
const UNITS: &[&str] = &[
    "second", "seconds", "sec", "minute", "minutes", "min", "mins", "hour", "hours", "day", "days",
    "week", "weeks", "month", "months", "year", "years",
];

/// Words of a time or an occasion inside a value ("take my pills at noon", "call mom when I
/// get home"), next to [`DAYS`].
const TIMES: &[&str] = &[
    "oclock",
    "noon",
    "midnight",
    "morning",
    "afternoon",
    "evening",
    "night",
    "when",
    "daily",
    "weekly",
    "monthly",
    "yearly",
    "hourly",
    "week",
    "month",
    "year",
    "january",
    "february",
    "march",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Words that go on with something else after a value ("... and order the first one").
const JOINERS: &[&str] = &[
    "and",
    "then",
    "also",
    "plus",
    "after",
    "afterwards",
    "before",
    "but",
    "or",
    "und",
    "dann",
    "danach",
    "y",
    "luego",
    "et",
    "puis",
    "e",
    "poi",
    "en",
];

/// Small words in front of the name of an app or a place ("in Safari", "via WhatsApp").
const LINKS: &[&str] = &[
    "in", "on", "with", "via", "using", "from", "through", "to", "at",
];

/// Words that say nothing about what a request is about ("the note called ..."); never looked
/// for on a screen.
const FUNCTION: &[&str] = &[
    "a", "about", "am", "an", "and", "are", "as", "at", "be", "been", "but", "by", "called", "can",
    "did", "do", "does", "down", "for", "from", "had", "has", "have", "he", "her", "him", "his",
    "i", "id", "ill", "im", "in", "into", "is", "it", "its", "ive", "me", "my", "named", "no",
    "not", "now", "of", "off", "on", "onto", "or", "our", "out", "over", "please", "she", "so",
    "some", "than", "that", "thats", "the", "their", "them", "then", "there", "these", "they",
    "this", "those", "titled", "to", "up", "us", "was", "we", "were", "will", "with", "you",
    "your", "yours",
];

/// Longest request shown to the owner in the list of routines, in characters.
const MAX_SHOWN_CHARS: usize = 120;

/// What a value typed into a slot holds beyond a plain name or phrase. A routine takes a new
/// value only when everything in it was in a value it was taught with: "remind me to {1}"
/// learned from "call mom" does not swallow "take my pills tomorrow at 9", and "text mom {1}"
/// takes a time from the day the model typed one as part of the message.
pub(crate) mod holds_in_value {
    /// A day, a time or an occasion, "all of them", a condition.
    pub(crate) const TIME: u8 = 1;
    /// A number.
    pub(crate) const NUMBER: u8 = 2;
    /// More after the value: a joining word, or a sentence that goes on.
    pub(crate) const MORE: u8 = 4;
    /// The name of an app, or a name behind a small word ("in Safari").
    pub(crate) const PLACE: u8 = 8;
    /// A second request behind a joining word or a stop ("running late and turn on the
    /// light"). Whether it is one, or part of the message, is the model's to say every time:
    /// a routine never learns to take it.
    pub(crate) const SECOND: u8 = 16;
}

/// A request as the routines see it: the task's words and what else decides about the run.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    text: String,
    /// The skill it runs under, when that decides more than the words do (see
    /// [`Request::under_skill`]): a hash of the skill, its instructions and its values.
    context: Option<u64>,
    /// The id of that skill, also where it decides nothing more.
    skill: Option<String>,
    /// The owner's other words for this run: the skill's instructions and values.
    guidance: Vec<String>,
    /// The words of the names of the known apps.
    apps: Vec<Vec<String>>,
    wants_answer: bool,
}

/// Never shows the owner's words.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request")
            .field("text_chars", &self.text.chars().count())
            .field("context", &self.context)
            .field("wants_answer", &self.wants_answer)
            .finish_non_exhaustive()
    }
}

impl From<&str> for Request {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl From<String> for Request {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl Request {
    /// The request with these words and nothing else to it.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            context: None,
            skill: None,
            guidance: Vec::new(),
            apps: Vec::new(),
            wants_answer: false,
        }
    }

    /// With the names of the apps the phone knows (a value that names one says where to do
    /// something, see `holds_in_value::PLACE`).
    #[must_use]
    pub fn with_apps<'a>(mut self, names: impl IntoIterator<Item = &'a str>) -> Self {
        self.apps = names
            .into_iter()
            .map(tokens)
            .filter(|t| !t.is_empty())
            .collect();
        self
    }

    /// Run under `skill`. Its instructions and values decide what is done, so a routine
    /// belongs to exactly these: another value or changed instructions find none. A skill
    /// without instructions whose values all stand in the text adds nothing to the words
    /// (a skill made from a learned routine), so it shares the routine of the plain request.
    #[must_use]
    pub fn under_skill(mut self, skill: &SkillContext) -> Self {
        self.skill = Some(skill.id.clone());
        let own = tokens(&self.text);
        let in_text = skill.args.values().all(|v| {
            let v = tokens(v);
            v.is_empty() || holds(&own, &v)
        });
        if skill.instructions.trim().is_empty() && in_text {
            return self;
        }
        let mut bytes = Vec::new();
        for part in [skill.id.as_str(), skill.instructions.trim()]
            .into_iter()
            .chain(
                skill
                    .args
                    .iter()
                    .flat_map(|(k, v)| [k.as_str(), v.as_str()]),
            )
        {
            bytes.extend_from_slice(part.as_bytes());
            bytes.push(0xFF);
        }
        self.context = Some(fnv1a64(&bytes));
        self.guidance = std::iter::once(skill.instructions.clone())
            .chain(skill.args.values().cloned())
            .collect();
        self
    }

    /// The caller needs what this run finds (a workflow's next step checks it): a routine
    /// never ends such a run by itself.
    #[must_use]
    pub fn wanting_answer(mut self, wanted: bool) -> Self {
        self.wants_answer = wanted;
        self
    }

    /// The task's words.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// See [`Request::wanting_answer`].
    pub fn wants_answer(&self) -> bool {
        self.wants_answer
    }

    pub(crate) fn context(&self) -> Option<u64> {
        self.context
    }

    /// The id of the skill it runs under.
    pub(crate) fn skill(&self) -> Option<&str> {
        self.skill.as_deref()
    }

    /// Every text of the owner that belongs to this run.
    pub(crate) fn owner_texts(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.text.as_str()).chain(self.guidance.iter().map(String::as_str))
    }

    /// Whether the owner wrote these words, in this order, somewhere for this run.
    pub fn wrote(&self, text: &str) -> bool {
        let part = tokens(text);
        self.owner_texts().any(|t| holds(&tokens(t), &part))
    }

    /// Whether every one of `words` that says something is a word the owner wrote for this
    /// run.
    pub(crate) fn knows_all(&self, words: &[String]) -> bool {
        let own: BTreeSet<String> = self.owner_texts().flat_map(tokens).collect();
        words
            .iter()
            .all(|w| FUNCTION.contains(&w.as_str()) || mentions(&own, w))
    }

    /// The words of the skill's instructions and values.
    pub(crate) fn guidance_words(&self) -> Vec<String> {
        self.guidance.iter().flat_map(|t| tokens(t)).collect()
    }

    /// Whether a routine whose values were made of `taken` may take `value` in its slot
    /// `slot` (the first is 1; none recorded means a plain phrase).
    pub(crate) fn value_fits(&self, value: &str, taken: u8) -> bool {
        let taken = taken & !holds_in_value::SECOND;
        self.value_holds(value) & !taken == 0
    }

    /// What `value` holds beyond a plain phrase ([`holds_in_value`]).
    pub(crate) fn value_holds(&self, value: &str) -> u8 {
        use holds_in_value::{MORE, NUMBER, PLACE, SECOND, TIME};
        let ws = words(value);
        let norms: Vec<String> = ws.iter().map(|w| w.norm.clone()).collect();
        let mut out = 0;
        for (i, w) in ws.iter().enumerate() {
            let n = w.norm.as_str();
            let number = has_number(n);
            let after_number = i
                .checked_sub(1)
                .and_then(|k| norms.get(k))
                .is_some_and(|p| has_number(p));
            let half_day = matches!(n, "am" | "pm") && after_number;
            if [DAYS, MANY, CONDITIONS, TIMES]
                .iter()
                .any(|l| l.contains(&n))
                || half_day
                || (number && (n.contains(':') || n.ends_with("am") || n.ends_with("pm")))
            {
                out |= TIME;
            }
            if number {
                out |= NUMBER;
            }
            let asks = |w: Option<&String>| {
                w.is_some_and(|w| COMMANDS.contains(&w.as_str()) || QUESTIONS.contains(&w.as_str()))
            };
            if JOINERS.contains(&n) {
                out |= MORE;
                if asks(norms.get(i + 1)) {
                    out |= SECOND;
                }
            }
            // A comma, full stop or line end inside the value, with more behind it.
            let gap = ws
                .get(i + 1)
                .and_then(|next| value.get(w.end..next.start))
                .unwrap_or_default();
            if gap.contains([',', '.', ';', '!', '?', ':', '\n', '\u{2014}', '\u{2013}']) {
                out |= MORE;
                if asks(norms.get(i + 1)) {
                    out |= SECOND;
                }
            }
            let link = i.checked_sub(1).and_then(|k| norms.get(k));
            let capital = value
                .get(w.start..)
                .and_then(|t| t.chars().next())
                .is_some_and(char::is_uppercase);
            if capital
                && link.is_some_and(|l| LINKS.contains(&l.as_str()))
                && !["i", "im", "ill", "ive", "id"].contains(&n)
            {
                out |= PLACE;
            }
        }
        // Counted from now: "in 10 minutes".
        if counted_from_now(&norms) {
            out |= TIME;
        }
        if self.apps.iter().any(|name| holds(&norms, name)) {
            out |= PLACE;
        }
        out
    }

    /// The request as the owner's list of routines shows it: the values that change from run
    /// to run (their byte spans) as an ellipsis.
    pub(crate) fn shown(&self, slots: &[(usize, usize)]) -> String {
        let mut sorted = slots.to_vec();
        sorted.sort_unstable();
        let mut out = String::new();
        let mut at = 0usize;
        for (start, end) in sorted {
            out.push_str(self.text.get(at..start).unwrap_or_default());
            out.push('\u{2026}');
            at = end.max(at);
        }
        out.push_str(self.text.get(at..).unwrap_or_default());
        let one_line = out.split_whitespace().collect::<Vec<_>>().join(" ");
        if one_line.chars().count() <= MAX_SHOWN_CHARS {
            return one_line;
        }
        let mut cut: String = one_line.chars().take(MAX_SHOWN_CHARS - 1).collect();
        cut.push('\u{2026}');
        cut
    }
}

/// Whether the words hold a time counted from now: "in 10 minutes", "after an hour".
fn counted_from_now(words: &[String]) -> bool {
    words.windows(3).any(|w| match w {
        [a, b, c] => {
            matches!(a.as_str(), "in" | "after" | "within")
                && (has_number(b) || matches!(b.as_str(), "a" | "an" | "one" | "half" | "two"))
                && UNITS.contains(&c.as_str())
        }
        _ => false,
    })
}

/// The fixed words of a key: everything but its slots.
pub(crate) fn fixed(key: &str) -> Vec<&str> {
    key.split(' ')
        .filter(|t| !t.is_empty() && !is_slotted(t))
        .collect()
}

/// The moving words in the fixed part of a request and in the skill's own text.
pub(crate) fn moving(key: &str, request: &Request) -> Vec<String> {
    let mut out: Vec<String> = fixed(key)
        .into_iter()
        .map(str::to_owned)
        .chain(request.guidance_words())
        .filter(|w| moves(w))
        .collect();
    // The unit alone tells: `in 10 minutes` is one time, wherever its words stand.
    let key_words: Vec<String> = key.split(' ').map(str::to_owned).collect();
    if counted_from_now(&key_words) || counted_from_now(&request.guidance_words()) {
        out.push("in".to_owned());
    }
    out.sort();
    out.dedup();
    out
}

/// Whether the request with this key wants to be told something, so that only the screen of
/// the moment holds the answer (see [`COMMANDS`] and [`QUESTIONS`]). A skill's instructions
/// are not read for this: a run under them always ends with the model.
pub(crate) fn asks(key: &str, request: &Request) -> bool {
    if request.context.is_some() {
        return true;
    }
    let parts: Vec<&str> = key.split(' ').filter(|t| !t.is_empty()).collect();
    let command = parts.first().is_some_and(|w| COMMANDS.contains(w));
    if !command {
        return true;
    }
    // A question word in a fixed place; the command itself may be one ("check").
    if parts.iter().skip(1).any(|w| QUESTIONS.contains(w)) {
        return true;
    }
    let told = parts.windows(2).any(
        |w| matches!(w, [verb, whom] if TELLING.contains(verb) && matches!(*whom, "me" | "us")),
    );
    if told {
        return true;
    }
    // A question mark behind the fixed part; one behind a value belongs to the value, and
    // "can you turn on the light?" only asks nicely.
    let text = request.text.trim_end();
    let ends_in_slot = parts.last().is_some_and(|t| is_slotted(t));
    let polite = words(text).first().is_some_and(|w| w.filler);
    text.ends_with('?') && !ends_in_slot && !polite
}

/// Whether the request with this key asks for nothing but to be somewhere: "open the note
/// called ...", "switch to the library". Every other command wants something to be done.
pub(crate) fn only_goes(key: &str) -> bool {
    let mut parts = key.split(' ');
    match (parts.next(), parts.next()) {
        (Some("switch"), Some("to")) => true,
        (Some(first), _) => GOING.contains(&first),
        _ => false,
    }
}

/// Whether typing into a search field is what the request with this key wants, and not a way
/// to find something.
pub(crate) fn only_searches(key: &str) -> bool {
    let first = key.split(' ').next().unwrap_or_default();
    ["search", "type", "enter", "write"].contains(&first)
}

/// [`only_goes`] for a request about nothing but an app: "start Maps", "close this app".
pub(crate) fn only_starts_or_closes(key: &str) -> bool {
    let first = key.split(' ').next().unwrap_or_default();
    only_goes(key) || ["start", "run", "use", "close", "quit", "exit", "minimize"].contains(&first)
}

/// Whether `summary`, the model's last words in the run that taught a routine, holds a
/// number that the last screen showed and the request did not: then it was an answer.
pub(crate) fn tells_a_number(summary: &str, request: &Request, screen: &[Vec<String>]) -> bool {
    tokens(summary).iter().any(|w| {
        has_number(w)
            && !request.owner_texts().any(|t| tokens(t).contains(w))
            && screen.iter().any(|t| t.contains(w))
    })
}

/// Whether the value of a slot goes on with the name in front of it: "text Anna {1}" and
/// "Text Anna Smith I quit". A capital right behind a capital reads as one name; "I" does
/// not, and nor does a word of capitals only ("OK"). Said in small letters it cannot be told
/// here.
pub(crate) fn runs_on_from_a_name(text: &str, bindings: &Bindings) -> bool {
    let ws = words(text);
    let capital = |w: &crate::words::Word| {
        text.get(w.start..)
            .and_then(|t| t.chars().next())
            .is_some_and(char::is_uppercase)
    };
    bindings.values().any(|value| {
        let Some(at) = ws.iter().position(|w| {
            text.get(w.start..)
                .is_some_and(|t| t.starts_with(value.as_str()))
        }) else {
            return false;
        };
        let (Some(first), Some(before)) = (ws.get(at), at.checked_sub(1).and_then(|k| ws.get(k)))
        else {
            return false;
        };
        let letters = |w: &crate::words::Word| text.get(w.start..w.end).unwrap_or_default();
        // The sentence's own first word is written with a capital too.
        at >= 2
            && capital(before)
            && capital(first)
            && letters(first).chars().any(char::is_lowercase)
            && !["i", "im", "ill", "ive", "id"].contains(&first.norm.as_str())
            && text
                .get(before.end..first.start)
                .is_some_and(|gap| gap.trim().is_empty())
    })
}

/// Whether a word says what a request is about, so that finding it on a screen means
/// something: no small word, no command in front, no moving word.
pub(crate) fn is_content(word: &str, first: bool) -> bool {
    !FUNCTION.contains(&word)
        && !moves(word)
        && !QUESTIONS.contains(&word)
        && !(first && COMMANDS.contains(&word))
        && (word.chars().count() > 1 || has_number(word) || !word.is_ascii())
}

/// Whether a word is one of the small ones that say nothing ("the", "on").
pub(crate) fn is_small_word(word: &str) -> bool {
    FUNCTION.contains(&word)
}

/// Whether a word may name a control: everything but the small and the moving words (the
/// command counts: "Send" is what "send it" names).
pub(crate) fn names_controls(word: &str) -> bool {
    !FUNCTION.contains(&word) && !moves(word)
}

#[cfg(test)]
mod tests {
    use super::holds_in_value::{MORE, NUMBER, PLACE, SECOND, TIME};
    use super::*;
    use crate::intent::intent_key;

    fn asks_text(text: &str) -> bool {
        asks(&intent_key(text), &Request::new(text))
    }

    #[test]
    fn the_name_of_a_control_asks_for_a_deed_or_leads_somewhere() {
        for name in [
            "Add to Favourites",
            "Mark as read",
            "Clock in",
            "Follow",
            "Check in",
            "Block Caller",
            "Vote",
        ] {
            assert!(asks_for_a_deed(name), "{name}");
        }
        for name in [
            "Tove Lindqvist",
            "General",
            "Orders",
            "Show all",
            "Open recent",
            "Language & Region",
            "",
        ] {
            assert!(!asks_for_a_deed(name), "{name}");
        }
    }

    #[test]
    fn a_question_is_told_from_a_command() {
        for text in [
            "What is my battery health?",
            "How many unread emails do I have",
            "Check the weather for tomorrow",
            "Do I have new mail",
            "Open the calendar and tell me what is next",
            "Is the door locked",
            "Show me my steps",
            "Turn on the light?",
            "Wie ist das Wetter",
            "Akku",
            "",
        ] {
            assert!(asks_text(text), "{text}");
        }
        for text in [
            "Turn off Wi-Fi",
            "Hey Jarvis, please text mom running late",
            "Can you turn on the light?",
            "Set a timer for 10 minutes",
            "Remind me to call mom",
            "Tell Mom I'm running late",
            "Order the usual pizza",
        ] {
            assert!(!asks_text(text), "{text}");
        }
        // A question mark behind a value is part of the message.
        let r = Request::new("Text mom are you home?");
        assert!(!asks("text mom {1}", &r));
        assert!(asks("text mom are you home", &r));
    }

    #[test]
    fn values_with_more_in_them_are_noticed() {
        let r = Request::new("x").with_apps(["Safari", "Google Maps"]);
        for (value, want) in [
            ("call mom", 0),
            ("I'm stuck in traffic", 0),
            ("oat milk", 0),
            ("take my pills tomorrow at 9", TIME | NUMBER),
            ("be there at 7:30", TIME | NUMBER),
            ("leave in an hour", TIME),
            ("flights to Berlin in Safari", PLACE),
            ("sushi in google maps", PLACE),
            ("pizza and order the first one", MORE | SECOND),
            ("I'm late. Turn on the light", MORE | SECOND),
            ("home soon, what's for dinner", MORE | SECOND | TIME),
            ("bread and butter", MORE),
            ("I am here", 0),
            ("I'm almost there, see you", MORE),
            ("see you later", TIME),
            ("call mom when I get home", TIME),
            ("all ingredients for pancakes", TIME),
            ("call me at 9 pm", TIME | NUMBER),
            ("pizza, then stop", MORE | SECOND),
            ("2 eggs", NUMBER),
        ] {
            assert_eq!(r.value_holds(value), want, "{value}");
        }
    }

    #[test]
    fn a_name_that_goes_on_is_noticed() {
        let bind = |v: &str| Bindings::from([(1, v.to_owned())]);
        for (text, value, want) in [
            ("Text Anna Smith I quit", "Smith I quit", true),
            ("Text Anna running late", "running late", false),
            ("Text Anna I quit", "I quit", false),
            ("Text Anna OK", "OK", false),
            ("Text Anna I'm late", "I'm late", false),
            ("Search Lamps", "Lamps", false),
            ("text anna smith i quit", "smith i quit", false),
        ] {
            assert_eq!(runs_on_from_a_name(text, &bind(value)), want, "{text}");
        }
    }

    #[test]
    fn a_skill_with_words_of_its_own_has_its_own_routines() {
        let skill = |instructions: &str, arg: &str| SkillContext {
            id: "s".into(),
            name: "S".into(),
            instructions: instructions.into(),
            apps: vec![],
            confine_to_apps: false,
            tools: vec![],
            args: [("v".to_owned(), arg.to_owned())].into(),
            from_file: false,
            not_owners_words: false,
        };
        let of = |text: &str, s: &SkillContext| Request::new(text).under_skill(s).context();
        assert_eq!(
            of("text mom running late", &skill("", "running late")),
            None
        );
        let a = of("get coffee", &skill("", "Oat latte"));
        assert!(a.is_some());
        assert_ne!(a, of("get coffee", &skill("", "Flat white")));
        assert_ne!(a, of("get coffee", &skill("No sugar.", "Oat latte")));
        assert_eq!(a, of("get coffee", &skill(" ", "Oat latte")));
    }
}
