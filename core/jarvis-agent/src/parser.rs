//! Tolerant parsing of small-model output into one [`Action`].
//!
//! A reply is read as the action the model wrote, or refused with what was wrong. Accepted,
//! besides the canonical form of `schema`:
//! * sentences before and after the answer, code fences, thinking in its own marks, several
//!   copies of the same action. An action only counts when it stands by itself: one inside a
//!   sentence, a quote or a thought is talked about, not given (see `reply`);
//! * single quotes, unquoted keys/words, trailing commas, `True`/`None`, `=` for `:`;
//! * numbers as strings (`"17"`, `"[17]"`, `"#17"`, `17.0`);
//! * alternate keys: `index`/`id`/`target`/`field` for `element`, `action_type`/`type`/
//!   `command`/`function` (and `name` when it is an action name) for `action`,
//!   `input`/`value` for `text`, and the other aliases in `schema::ACTIONS`;
//! * alternate action spellings (`click`, `longPress`, `TYPE_TEXT`, `finish` ...);
//! * nested forms `{"action":{"type":"tap","element":3}}`, `{"function":"tap","arguments":{...}}`,
//!   and `{"actions":[...]}` holding one action;
//! * call syntax: `tap(17)`, `type(4, "hi", submit=true)`, `scroll("down")`, `done("sent")`.
//!
//! Never guessed: two *different* actions anywhere in the output are ambiguous; a reply that
//! was cut off is refused, whatever it holds; a key that may say where the action goes is not
//! dropped; a placeholder copied from the prompt is no value. A reply over
//! [`MAX_INPUT_CHARS`] that does not only repeat itself counts as cut off; nothing here can
//! panic.

use jarvis_proto::{Action, Direction};
use thiserror::Error;

use crate::history::clean;
use crate::lenient::{open_key, parse_value, LVal};
use crate::reply::{take_apart, Arg, Part};
use crate::schema::{
    ActionSpec, FieldKind, FieldSpec, Need, ACTIONS, ELEMENT_ALIASES, THOUGHT_KEYS,
};

/// Longest reply read. A reply has a few hundred tokens; a longer one is refused, but for one
/// that is the same short text over and over.
pub const MAX_INPUT_CHARS: usize = 16_384;
/// Longest thought kept, in characters.
const MAX_THOUGHT_KEEP: usize = 500;
/// Longest unknown action name repeated to the model.
const MAX_NAME_SHOWN: usize = 40;
/// Default `long_press` duration when the model gives none.
pub(crate) const DEFAULT_LONG_PRESS_MS: u64 = 800;
/// Default `wait` duration when the model gives none.
pub(crate) const DEFAULT_WAIT_MS: u64 = 1_000;
/// A duration without a unit (`"duration":2`) below this is in seconds: nobody asks for a
/// press or a wait of less than a tenth of a second.
const SECONDS_BELOW: f64 = 100.0;

/// A successfully parsed model reply.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    /// The model's stated reasoning, if any (trimmed, capped).
    pub thought: Option<String>,
    /// The action.
    pub action: Action,
}

/// Why model output could not be turned into an action.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    /// Nothing but whitespace.
    #[error("the reply was empty")]
    Empty,
    /// No JSON object or call was found.
    #[error("no action found")]
    NoAction,
    /// An object was opened but not closed.
    #[error("the reply was cut off before the JSON object closed")]
    Truncated,
    /// A `{...}` was found but is not readable JSON.
    #[error("the JSON object is malformed")]
    Malformed,
    /// An action was named, but inside a sentence, a quote or a copied text: it is not known
    /// to be the answer.
    #[error("the action stood inside other text")]
    InSentence,
    /// The object has no action name.
    #[error("the object has no \"action\" key")]
    MissingAction,
    /// The action name is not one of ours.
    #[error("unknown action \"{0}\"")]
    UnknownAction(String),
    /// A required field is missing.
    #[error("{action} needs \"{field}\"")]
    MissingField {
        /// Canonical action name.
        action: &'static str,
        /// Canonical field name.
        field: &'static str,
    },
    /// A field has a value of the wrong shape.
    #[error("{action}: \"{field}\" {problem}")]
    InvalidField {
        /// Canonical action name.
        action: &'static str,
        /// Canonical field name.
        field: &'static str,
        /// What is wrong, e.g. `must be an element number`.
        problem: &'static str,
    },
    /// A field still holds the placeholder of the prompt's example.
    #[error("{action}: \"{field}\" still says {placeholder}")]
    Placeholder {
        /// Canonical action name.
        action: &'static str,
        /// Canonical field name.
        field: &'static str,
        /// The placeholder, e.g. `<text>`.
        placeholder: &'static str,
    },
    /// An action that works on no element was given one.
    #[error("{action} takes no element")]
    NoTarget {
        /// Canonical action name.
        action: &'static str,
    },
    /// The same field was given twice with different values.
    #[error("{action}: \"{field}\" is given twice with different values")]
    ConflictingField {
        /// Canonical action name.
        action: &'static str,
        /// Canonical field name.
        field: &'static str,
    },
    /// Two different actions were present.
    #[error("two different actions ({first} and {second}); give exactly one")]
    Ambiguous {
        /// Name of the first action found.
        first: &'static str,
        /// Name of a different action found.
        second: &'static str,
    },
}

/// Parses model output into one action, tolerating the usual small-model deviations.
pub fn parse_model_output(text: &str) -> Result<Parsed, ParseError> {
    let chars: Vec<char> = text
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .chars()
        .take(MAX_INPUT_CHARS + 1)
        .collect();
    if chars.is_empty() {
        return Err(ParseError::Empty);
    }
    if chars.len() > MAX_INPUT_CHARS {
        return match one_copy(text.trim_start()) {
            Some(copy) => parse_model_output(copy),
            None => Err(ParseError::Truncated),
        };
    }
    // One object and nothing else: all that a server which enforces the format can send.
    // Nothing in it has to be weighed, whatever its texts hold.
    if let Some(v @ LVal::Obj(_)) = parse_value(&chars) {
        return only_one(interpret_top(&v)?);
    }
    let reply = take_apart(&chars).ok_or(ParseError::Truncated)?;
    if reply.empty {
        return Err(ParseError::Empty);
    }
    let mut found: Vec<Parsed> = Vec::new();
    let mut answered = false;
    let mut nothing = ParseError::NoAction;
    for piece in &reply.pieces {
        let read = match &piece.part {
            Part::Object(v) => interpret_top(v),
            Part::Call(spec, args) => call_to_action(spec, args).map(|p| vec![p]),
            Part::Unreadable => Err(ParseError::Malformed),
            Part::Unfinished => Err(ParseError::Truncated),
        };
        match (read, &piece.part) {
            (Ok(mut v), _) => {
                found.append(&mut v);
                answered |= piece.alone;
            }
            // A thought in an object of its own; the action may follow in the next one.
            (Err(ParseError::MissingAction), Part::Object(v)) if is_only_thought(v) => {
                nothing = ParseError::MissingAction;
            }
            // A word with brackets in a sentence, and no action after all.
            (Err(_), Part::Call(..)) if !piece.alone => {}
            (Err(e), _) => return Err(e),
        }
    }
    if found.is_empty() {
        return Err(nothing);
    }
    let answer = only_one(found)?;
    if reply.breaks_off {
        return Err(ParseError::Truncated);
    }
    if !answered {
        return Err(ParseError::InSentence);
    }
    Ok(answer)
}

/// The first copy in a reply that says the same thing again and again to its end: a model that
/// does not find its end, on a server that does not stop it. The last copy may be cut off.
fn one_copy(text: &str) -> Option<&str> {
    let start: usize = text.chars().take(16).map(char::len_utf8).sum();
    let again = text.get(start..)?.find(text.get(..start)?)? + start;
    let (rest, bytes) = (text.get(again..)?.as_bytes(), text.as_bytes());
    let copies = again <= MAX_INPUT_CHARS && bytes.starts_with(rest);
    copies.then(|| text.get(..again)).flatten()
}

/// The one action in `found`; several copies of it are one.
fn only_one(found: Vec<Parsed>) -> Result<Parsed, ParseError> {
    let mut iter = found.into_iter();
    let first = iter.next().ok_or(ParseError::MissingAction)?;
    for other in iter {
        if other.action != first.action {
            return Err(ParseError::Ambiguous {
                first: canonical_name(&first.action),
                second: canonical_name(&other.action),
            });
        }
    }
    Ok(first)
}

/// An object that holds nothing but what the model thought.
fn is_only_thought(v: &LVal) -> bool {
    matches!(v, LVal::Obj(pairs) if pairs.iter().all(|(k, _)| is_thought_key(&normalize_name(k))))
}

fn is_thought_key(normal: &str) -> bool {
    THOUGHT_KEYS.contains(&normal)
}

/// What a cut-off reply was in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenText {
    /// The text to type.
    Typed,
    /// A text for the owner: this field.
    Said(&'static str),
    /// The thought, or anything else.
    Other,
}

/// What `text`, a reply that was cut off, was in the middle of.
pub(crate) fn open_text(text: &str) -> OpenText {
    let chars: Vec<char> = text.chars().take(MAX_INPUT_CHARS).collect();
    let Some(key) = open_key(&chars).map(|k| normalize_name(&k)) else {
        return OpenText::Other;
    };
    let is = |f: &FieldSpec| f.name == key || f.aliases.contains(&key.as_str());
    let field = |action: &str| {
        let spec = ACTIONS.iter().find(|a| a.name == action)?;
        spec.fields.iter().find(|f| is(f)).map(|f| f.name)
    };
    // `text` is what `type` types; in the others it is an alias.
    if field("type") == Some("text") {
        return OpenText::Typed;
    }
    ["done", "ask_user", "fail"]
        .iter()
        .find_map(|a| field(a))
        .map_or(OpenText::Other, OpenText::Said)
}

/// The answer in `text`, a `done` that was cut off in the middle of its summary: up to the last
/// whole word, with a sign that it went on. `None` for any other reply.
pub(crate) fn cut_off_answer(text: &str) -> Option<String> {
    if open_text(text) != OpenText::Said("summary") {
        return None;
    }
    // An escape that was cut in the middle ("\\u00e") goes, then the string and the object end.
    let text = text.trim_end();
    let tail = text.char_indices().rev().take(5).map(|(i, _)| i).last()?;
    let from = text
        .get(tail..)?
        .rfind('\\')
        .map_or(text.len(), |i| tail + i);
    let whole = |end: usize| {
        let closed = format!("{}\"}}", text.get(..end)?);
        match parse_model_output(&closed).ok()?.action {
            Action::Done { summary } => Some(summary),
            _ => None,
        }
    };
    let said = whole(text.len()).or_else(|| whole(from))?;
    let words = said.rsplit_once(char::is_whitespace)?.0.trim_end();
    (!words.is_empty()).then(|| format!("{words} \u{2026}"))
}

fn canonical_name(a: &Action) -> &'static str {
    a.name()
}

/// Lowercases, turns camelCase and `- . space` into snake_case.
fn normalize_name(s: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in s.trim().chars() {
        if c.is_uppercase() {
            if prev_lower {
                out.push('_');
            }
            out.extend(c.to_lowercase());
            prev_lower = false;
        } else if c.is_alphanumeric() {
            out.push(c);
            prev_lower = c.is_lowercase() || c.is_ascii_digit();
        } else if matches!(c, '_' | '-' | ' ' | '.') {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
            prev_lower = false;
        } else {
            return String::new();
        }
    }
    out.trim_end_matches('_').to_owned()
}

/// The action spec for a name in any accepted spelling.
pub(crate) fn resolve_action(name: &str) -> Option<&'static ActionSpec> {
    let n = normalize_name(name);
    if n.is_empty() {
        return None;
    }
    let squashed = n.replace('_', "");
    ACTIONS.iter().find(|a| {
        a.name == n
            || a.name.replace('_', "") == squashed
            || a.aliases
                .iter()
                .any(|al| *al == n || al.replace('_', "") == squashed)
    })
}

/// Keys that name the action, in priority order.
const ACTION_KEYS: &[&str] = &[
    "action",
    "action_type",
    "type",
    "command",
    "cmd",
    "function",
];
/// Keys whose object value holds the fields of a non-tool action.
const NESTED_FIELD_KEYS: &[&str] = &["arguments", "args", "params", "parameters", "action_input"];

fn key_is(key: &str, name: &str) -> bool {
    normalize_name(key) == name
}

/// A top-level object, possibly an `{"actions":[...]}` wrapper.
fn interpret_top(v: &LVal) -> Result<Vec<Parsed>, ParseError> {
    let LVal::Obj(pairs) = v else {
        return Err(ParseError::Malformed);
    };
    let list = pairs
        .iter()
        .find(|(k, _)| key_is(k, "actions") || key_is(k, "steps"));
    if let Some((_, LVal::Arr(items))) = list {
        let mut out = Vec::new();
        for item in items {
            out.push(interpret_object(item)?);
        }
        // An action beside the list is one more.
        out.extend(interpret_object(v));
        if out.is_empty() {
            return Err(ParseError::MissingAction);
        }
        return Ok(out);
    }
    interpret_object(v).map(|p| vec![p])
}

/// Flattens `{"action": {...}}` and `{"function": "tap", "arguments": {...}}` into one list of
/// pairs, outer keys first.
fn flatten(pairs: &[(String, LVal)]) -> Vec<(String, LVal)> {
    let mut out: Vec<(String, LVal)> = Vec::new();
    let mut nested: Vec<(String, LVal)> = Vec::new();
    for (k, v) in pairs {
        let nk = normalize_name(k);
        match v {
            LVal::Obj(inner) if ACTION_KEYS.contains(&nk.as_str()) => {
                for (ik, iv) in inner {
                    let ink = normalize_name(ik);
                    // `{"action":{"type":"tap"}}`: the inner name key becomes the action key.
                    let names_action =
                        ink == "name" && matches!(iv, LVal::Str(n) if resolve_action(n).is_some());
                    if ACTION_KEYS.contains(&ink.as_str()) || names_action {
                        nested.push((k.clone(), iv.clone()));
                    } else {
                        nested.push((ik.clone(), iv.clone()));
                    }
                }
            }
            _ => out.push((k.clone(), v.clone())),
        }
    }
    out.extend(nested);
    out
}

fn interpret_object(v: &LVal) -> Result<Parsed, ParseError> {
    let LVal::Obj(raw) = v else {
        return Err(ParseError::Malformed);
    };
    let mut pairs = flatten(raw);
    let named = find_action(&pairs)?;
    let spec = named.spec;
    if let Some(i) = named.by_name_key {
        if i < pairs.len() {
            pairs.remove(i);
        }
    }
    if spec.name != "call_tool" {
        // Merge `"arguments": {...}` style nesting for non-tool actions.
        let mut extra = Vec::new();
        for (k, v) in &pairs {
            if let LVal::Obj(inner) = v {
                if NESTED_FIELD_KEYS.contains(&normalize_name(k).as_str()) {
                    extra.extend(inner.iter().cloned());
                }
            }
        }
        pairs.extend(extra);
    }
    let thought = thought_of(&pairs);
    let action = build_action(spec, &pairs)?;
    nothing_lost(&named, &action, &pairs)?;
    Ok(Parsed { thought, action })
}

/// How a reply named its action.
struct Named {
    spec: &'static ActionSpec,
    /// Index of the pair, when it was a `name` key (so it is not read as a field).
    by_name_key: Option<usize>,
    /// By another word than the action's own (`complete` for `done`).
    by_alias: bool,
}

/// Refuses a reply whose action leaves out something that says where it goes or what it does.
///
/// Keys nobody knows are common and mostly harmless ("confidence", "reason", the element's
/// label beside its number), so they are only looked at where dropping them changes what
/// happens:
/// * `type`, `scroll` and `swipe` work without an element (the focused field, the whole
///   screen). For `type`, any unread key with a value may be the field: the text would go into
///   another one. Where a scroll goes shows, and its extra keys are amounts.
/// * An action that works on no element was given one: "complete element 5" does not mean that
///   the task is complete. Under its own name, with a summary, `done` is clear enough.
/// * A tool's parameters beside its name, instead of in `args`.
fn nothing_lost(
    named: &Named,
    action: &Action,
    pairs: &[(String, LVal)],
) -> Result<(), ParseError> {
    let spec = named.spec;
    let unread = || {
        pairs.iter().any(|(k, v)| {
            let k = normalize_name(k);
            let known = ACTION_KEYS.contains(&k.as_str())
                || NESTED_FIELD_KEYS.contains(&k.as_str())
                || is_thought_key(&k)
                || k == "reason"
                || spec
                    .fields
                    .iter()
                    .any(|f| f.name == k || f.aliases.contains(&k.as_str()));
            !known && !matches!(v, LVal::Null | LVal::Bool(_))
        })
    };
    let given_an_element = || {
        pairs.iter().any(|(k, v)| {
            let k = normalize_name(k);
            (k == "element" || ELEMENT_ALIASES.contains(&k.as_str()))
                && to_element(v).is_some_and(|n| n > 0)
        })
    };
    match action {
        Action::Type { element: None, .. } if unread() => Err(ParseError::InvalidField {
            action: spec.name,
            field: "element",
            problem: ELEMENT_PROBLEM,
        }),
        Action::CallTool { args, .. }
            if args.as_object().is_some_and(serde_json::Map::is_empty) && unread() =>
        {
            Err(ParseError::InvalidField {
                action: spec.name,
                field: "args",
                problem: "must hold the tool's parameters",
            })
        }
        Action::Done { summary: said } | Action::Fail { reason: said }
            if (named.by_alias || said.is_empty()) && given_an_element() =>
        {
            Err(ParseError::NoTarget { action: spec.name })
        }
        Action::PressHome | Action::Look | Action::Wait { .. }
            if named.by_alias && given_an_element() =>
        {
            Err(ParseError::NoTarget { action: spec.name })
        }
        _ => Ok(()),
    }
}

/// Finds the action name; conflicting names are ambiguous.
fn find_action(pairs: &[(String, LVal)]) -> Result<Named, ParseError> {
    let mut chosen: Option<Named> = None;
    let mut unknown: Option<String> = None;
    let named = |spec: &'static ActionSpec, written: &str, by_name_key| Named {
        spec,
        by_name_key,
        by_alias: normalize_name(written).replace('_', "") != spec.name.replace('_', ""),
    };
    for key in ACTION_KEYS {
        for (_, v) in pairs.iter().filter(|(k, _)| key_is(k, key)) {
            // Only the primary keys report unknown names; `type`/`function` often hold
            // unrelated words (`"type":"button"`).
            let primary = matches!(*key, "action" | "action_type" | "command" | "cmd");
            let LVal::Str(name) = v else {
                if primary && unknown.is_none() {
                    unknown = Some("(not a string)".to_owned());
                }
                continue;
            };
            match resolve_action(name) {
                Some(s) => match &chosen {
                    Some(c) if c.spec.name != s.name => {
                        return Err(ParseError::Ambiguous {
                            first: c.spec.name,
                            second: s.name,
                        })
                    }
                    _ => chosen = Some(named(s, name, None)),
                },
                // The model may have the word from the screen, and it goes into the next
                // prompt: cleaned like screen text.
                None if primary && unknown.is_none() => {
                    unknown = Some(clean(name, MAX_NAME_SHOWN));
                }
                None => {}
            }
        }
    }
    if let Some(found) = chosen {
        return Ok(found);
    }
    // `{"name":"tap","element":3}`: `name` names the action only when it is one.
    let by_name = pairs.iter().enumerate().find_map(|(i, (k, v))| match v {
        LVal::Str(s) if key_is(k, "name") => resolve_action(s).map(|a| named(a, s, Some(i))),
        _ => None,
    });
    if let Some(found) = by_name {
        return Ok(found);
    }
    Err(match unknown {
        Some(n) => ParseError::UnknownAction(n),
        None => ParseError::MissingAction,
    })
}

fn thought_of(pairs: &[(String, LVal)]) -> Option<String> {
    THOUGHT_KEYS.iter().find_map(|key| {
        pairs.iter().find_map(|(k, v)| match v {
            LVal::Str(s) if key_is(k, key) && !s.trim().is_empty() => {
                Some(s.trim().chars().take(MAX_THOUGHT_KEEP).collect())
            }
            _ => None,
        })
    })
}

/// A field's value, `None` when absent (or null).
///
/// The canonical key wins over aliases (`{"summary":"a","message":"b"}` reads `a`), except
/// for element numbers, where any two different values are a conflict: guessing which
/// element was meant could tap the wrong thing. Repeating one key with different values is
/// always a conflict. Values that do not convert are an error only when nothing converts.
fn take<T: PartialEq>(
    action: &'static str,
    f: &FieldSpec,
    pairs: &[(String, LVal)],
    convert: impl Fn(&LVal) -> Option<T>,
    problem: &'static str,
) -> Result<Option<T>, ParseError> {
    let conflict = ParseError::ConflictingField {
        action,
        field: f.name,
    };
    let mut canonical: Option<T> = None;
    let mut alias: Option<T> = None;
    let mut bad = false;
    for (k, v) in pairs {
        let nk = normalize_name(k);
        let is_canonical = nk == f.name;
        if !(is_canonical || f.aliases.contains(&nk.as_str())) || matches!(v, LVal::Null) {
            continue;
        }
        let Some(t) = convert(v) else {
            bad = true;
            continue;
        };
        let slot = if is_canonical {
            &mut canonical
        } else {
            &mut alias
        };
        match slot {
            Some(prev) if *prev != t => return Err(conflict),
            Some(_) => {}
            None => *slot = Some(t),
        }
    }
    let got = match (canonical, alias) {
        (Some(c), Some(a)) if f.kind == FieldKind::Element && c != a => return Err(conflict),
        (Some(c), _) => Some(c),
        (None, a) => a,
    };
    if got.is_none() && bad {
        return Err(ParseError::InvalidField {
            action,
            field: f.name,
            problem,
        });
    }
    Ok(got)
}

fn to_element(v: &LVal) -> Option<u32> {
    match v {
        LVal::Num(n, _) if n.fract() == 0.0 && *n >= 0.0 && *n <= f64::from(u32::MAX) => {
            Some(*n as u32)
        }
        LVal::Str(s) => {
            let t = s
                .trim()
                .trim_start_matches(['[', '#', '('])
                .trim_end_matches([']', ')'])
                .trim();
            let t = t.strip_suffix(".0").unwrap_or(t);
            if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            t.parse().ok()
        }
        _ => None,
    }
}

fn to_text(v: &LVal) -> Option<String> {
    match v {
        LVal::Str(s) => Some(s.clone()),
        // As written: `02134`, `+44…`, `10.00` and long numbers are not their double.
        LVal::Num(_, written) => Some(written.clone()),
        _ => None,
    }
}

fn to_bool(v: &LVal) -> Option<bool> {
    match v {
        LVal::Bool(b) => Some(*b),
        LVal::Num(n, _) if *n == 0.0 => Some(false),
        LVal::Num(n, _) if *n == 1.0 => Some(true),
        LVal::Str(s) => match s.trim().to_lowercase().as_str() {
            "true" | "yes" | "1" => Some(true),
            "false" | "no" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn to_direction(v: &LVal) -> Option<Direction> {
    let LVal::Str(s) = v else { return None };
    match s.trim().to_lowercase().as_str() {
        "up" | "upward" | "upwards" => Some(Direction::Up),
        "down" | "downward" | "downwards" => Some(Direction::Down),
        "left" | "leftward" | "leftwards" => Some(Direction::Left),
        "right" | "rightward" | "rightwards" => Some(Direction::Right),
        _ => None,
    }
}

fn to_number(v: &LVal) -> Option<f64> {
    match v {
        LVal::Num(n, _) => Some(*n),
        LVal::Str(s) => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn to_millis(v: &LVal) -> Option<u64> {
    to_number(v).and_then(in_range)
}

/// Whole milliseconds, up to a day.
fn in_range(ms: f64) -> Option<u64> {
    (0.0..=86_400_000.0)
        .contains(&ms)
        .then(|| ms.round() as u64)
}

fn to_object(v: &LVal) -> Option<serde_json::Value> {
    match v {
        LVal::Obj(_) => Some(v.to_json()),
        LVal::Str(s) => {
            let chars: Vec<char> = s.chars().collect();
            match parse_value(&chars)? {
                o @ LVal::Obj(_) => Some(o.to_json()),
                _ => None,
            }
        }
        _ => None,
    }
}

fn field_spec(spec: &'static ActionSpec, name: &str) -> Option<&'static FieldSpec> {
    spec.fields.iter().find(|f| f.name == name)
}

/// Reads one field, erroring when required and missing.
fn get<T: PartialEq>(
    spec: &'static ActionSpec,
    name: &'static str,
    pairs: &[(String, LVal)],
    convert: impl Fn(&LVal) -> Option<T>,
    problem: &'static str,
) -> Result<Option<T>, ParseError> {
    let Some(f) = field_spec(spec, name) else {
        return Ok(None);
    };
    let v = take(spec.name, f, pairs, convert, problem)?;
    if v.is_none() && f.need == Need::Always {
        return Err(ParseError::MissingField {
            action: spec.name,
            field: f.name,
        });
    }
    Ok(v)
}

const ELEMENT_PROBLEM: &str = "must be an element number";
const TEXT_PROBLEM: &str = "must be a string";

fn element(spec: &'static ActionSpec, pairs: &[(String, LVal)]) -> Result<Option<u32>, ParseError> {
    get(spec, "element", pairs, to_element, ELEMENT_PROBLEM)
}

fn required<T>(
    spec: &'static ActionSpec,
    field: &'static str,
    v: Option<T>,
) -> Result<T, ParseError> {
    v.ok_or(ParseError::MissingField {
        action: spec.name,
        field,
    })
}

fn text(
    spec: &'static ActionSpec,
    name: &'static str,
    pairs: &[(String, LVal)],
) -> Result<Option<String>, ParseError> {
    let value = get(spec, name, pairs, to_text, TEXT_PROBLEM)?;
    if let Some(placeholder) = value.as_deref().and_then(|v| placeholder_in(spec, v)) {
        return Err(ParseError::Placeholder {
            action: spec.name,
            field: name,
            placeholder,
        });
    }
    Ok(value)
}

/// The placeholder of the action's example in the prompt (`<text>`) that `value` is a copy of.
fn placeholder_in(spec: &'static ActionSpec, value: &str) -> Option<&'static str> {
    let value = value.trim();
    if !(value.starts_with('<') && value.ends_with('>')) {
        return None;
    }
    let at = spec.example.find(&format!("\"{value}\""))? + 1;
    spec.example.get(at..at + value.len())
}

/// The text to type on one line. A line break in it would press Return, which has a key of
/// its own (`submit`) and its own question; a model that writes one means the text.
fn on_one_line(text: String) -> String {
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    if !text.contains(breaks) {
        return text;
    }
    let parts: Vec<&str> = text
        .split(breaks)
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    parts.join(" ")
}

/// A duration: `ms` (or its other names), else `seconds`, else `duration`/`time`, whose name
/// says no unit (see [`SECONDS_BELOW`]).
fn millis(
    spec: &'static ActionSpec,
    name: &'static str,
    pairs: &[(String, LVal)],
) -> Result<Option<u64>, ParseError> {
    let read = |aliases: &'static [&'static str], convert: fn(&LVal) -> Option<u64>| {
        let field = FieldSpec {
            name,
            kind: FieldKind::Millis(0, u64::MAX),
            need: Need::Optional,
            aliases,
        };
        take(spec.name, &field, pairs, convert, "must be milliseconds")
    };
    let seconds = |v: &LVal| to_number(v).and_then(|n| in_range(n * 1_000.0));
    let unsaid = |v: &LVal| {
        let n = to_number(v)?;
        in_range(if n < SECONDS_BELOW { n * 1_000.0 } else { n })
    };
    if let Some(ms) = read(&["ms", "milliseconds", "millis", "duration_ms"], to_millis)? {
        return Ok(Some(ms));
    }
    if let Some(ms) = read(&["seconds", "secs", "sec", "s"], seconds)? {
        return Ok(Some(ms));
    }
    read(&["duration", "time"], unsaid)
}

fn build_action(spec: &'static ActionSpec, pairs: &[(String, LVal)]) -> Result<Action, ParseError> {
    let action = match spec.name {
        "tap" => Action::Tap {
            element: required(spec, "element", element(spec, pairs)?)?,
        },
        "long_press" => Action::LongPress {
            element: required(spec, "element", element(spec, pairs)?)?,
            duration_ms: millis(spec, "duration_ms", pairs)?.unwrap_or(DEFAULT_LONG_PRESS_MS),
        },
        "type" => Action::Type {
            element: element(spec, pairs)?,
            text: on_one_line(required(spec, "text", text(spec, "text", pairs)?)?),
            submit: get(spec, "submit", pairs, to_bool, "must be true or false")?.unwrap_or(false),
        },
        "clear" => Action::Clear {
            element: required(spec, "element", element(spec, pairs)?)?,
        },
        "scroll" | "swipe" => {
            let direction = required(
                spec,
                "direction",
                get(
                    spec,
                    "direction",
                    pairs,
                    to_direction,
                    "must be up, down, left or right",
                )?,
            )?;
            let element = element(spec, pairs)?;
            if spec.name == "scroll" {
                Action::Scroll { direction, element }
            } else {
                Action::Swipe { direction, element }
            }
        }
        "tap_point" => {
            let x = get(spec, "x", pairs, to_number, "must be a number from 0 to 1")?;
            let y = get(spec, "y", pairs, to_number, "must be a number from 0 to 1")?;
            Action::TapPoint {
                x: required(spec, "x", x)?,
                y: required(spec, "y", y)?,
            }
        }
        "press_home" => Action::PressHome,
        "open_app" => Action::OpenApp {
            app: required(spec, "app", text(spec, "app", pairs)?)?,
        },
        "open_url" => Action::OpenUrl {
            url: required(spec, "url", text(spec, "url", pairs)?)?,
        },
        "wait" => Action::Wait {
            ms: millis(spec, "ms", pairs)?.unwrap_or(DEFAULT_WAIT_MS),
        },
        "call_tool" => Action::CallTool {
            name: required(spec, "name", text(spec, "name", pairs)?)?,
            args: tool_args(spec, pairs)?,
        },
        "ask_user" => Action::AskUser {
            question: required(spec, "question", text(spec, "question", pairs)?)?,
        },
        "look" => Action::Look,
        "done" => Action::Done {
            summary: text(spec, "summary", pairs)?.unwrap_or_default(),
        },
        "fail" => Action::Fail {
            reason: text(spec, "reason", pairs)?.unwrap_or_default(),
        },
        _ => return Err(ParseError::UnknownAction(spec.name.to_owned())),
    };
    Ok(action)
}

/// The arguments of a tool call; none given is an empty object.
fn tool_args(
    spec: &'static ActionSpec,
    pairs: &[(String, LVal)],
) -> Result<serde_json::Value, ParseError> {
    // JSON has no rule for which of two values counts.
    if pairs.iter().any(|(_, v)| gives_two_values(v)) {
        return Err(ParseError::ConflictingField {
            action: spec.name,
            field: "args",
        });
    }
    let args = get(spec, "args", pairs, to_object, "must be a JSON object")?
        .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));
    let copied = args.as_object().into_iter().flatten().find_map(|(k, v)| {
        placeholder_in(spec, k).or_else(|| placeholder_in(spec, v.as_str().unwrap_or_default()))
    });
    match copied {
        Some(placeholder) => Err(ParseError::Placeholder {
            action: spec.name,
            field: "args",
            placeholder,
        }),
        None => Ok(args),
    }
}

// ---------------------------------------------------------------------------------------
// Call syntax: `tap(17)`, `type(4, "hi")`, `done("sent")`.
// ---------------------------------------------------------------------------------------

/// One key twice in one object, with different values.
fn gives_two_values(v: &LVal) -> bool {
    match v {
        LVal::Obj(pairs) => pairs.iter().enumerate().any(|(i, (k, v))| {
            gives_two_values(v)
                || pairs
                    .iter()
                    .skip(i + 1)
                    .any(|(other, with)| other == k && with != v)
        }),
        LVal::Arr(items) => items.iter().any(gives_two_values),
        _ => false,
    }
}

fn is_element_like(v: &LVal) -> bool {
    to_element(v).is_some()
}

/// Maps call arguments to the object form and interprets it like JSON.
fn call_to_action(spec: &'static ActionSpec, args: &[Arg]) -> Result<Parsed, ParseError> {
    let mut pairs: Vec<(String, LVal)> =
        vec![("action".to_owned(), LVal::Str(spec.name.to_owned()))];
    let positional: Vec<&LVal> = args
        .iter()
        .filter_map(|a| match a {
            Arg::Pos(v) => Some(v),
            Arg::Kw(..) => None,
        })
        .collect();
    let mut put = |k: &str, v: &LVal| pairs.push((k.to_owned(), v.clone()));
    match spec.name {
        // type("hi") / type(4, "hi") / type(4, "hi", true)
        "type" => match positional.as_slice() {
            [t] => put("text", t),
            [e, t, rest @ ..] if is_element_like(e) => {
                put("element", e);
                put("text", t);
                if let Some(s) = rest.first() {
                    put("submit", s);
                }
            }
            [t, s] => {
                put("text", t);
                put("submit", s);
            }
            [_, _, ..] => {
                return Err(ParseError::InvalidField {
                    action: "type",
                    field: "element",
                    problem: ELEMENT_PROBLEM,
                })
            }
            [] => {}
        },
        // scroll("down") / scroll(5, "down") / scroll("down", 5)
        "scroll" | "swipe" => {
            for v in positional.iter().take(2) {
                if to_direction(v).is_some() {
                    put("direction", v);
                } else {
                    put("element", v);
                }
            }
        }
        _ => {
            for (f, v) in spec.fields.iter().zip(positional.iter()) {
                put(f.name, v);
            }
        }
    }
    if positional.len() > spec.fields.len().max(1) {
        return Err(ParseError::InvalidField {
            action: spec.name,
            field: spec.fields.first().map_or("action", |f| f.name),
            problem: "has too many arguments",
        });
    }
    for a in args {
        if let Arg::Kw(k, v) = a {
            pairs.push((k.clone(), v.clone()));
        }
    }
    let action = build_action(spec, &pairs)?;
    Ok(Parsed {
        thought: None,
        action,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_lookup_by_alias() {
        assert_eq!(
            resolve_action("longPress").map(|s| s.name),
            Some("long_press")
        );
        assert_eq!(resolve_action("TYPE_TEXT").map(|s| s.name), Some("type"));
        assert_eq!(
            resolve_action("Tap-Point").map(|s| s.name),
            Some("tap_point")
        );
        assert_eq!(resolve_action("click").map(|s| s.name), Some("tap"));
        assert!(resolve_action("explode").is_none());
    }

    #[test]
    fn normalize_handles_odd_input() {
        assert_eq!(normalize_name("openApp"), "open_app");
        assert_eq!(normalize_name("  OPEN APP "), "open_app");
        assert_eq!(normalize_name("tap!"), "");
    }
}
