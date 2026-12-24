//! Tool routing: which tools the model sees, and checking a call against its `ToolSpec`.

use std::collections::BTreeSet;

use jarvis_proto::{ParamKind, Tier, ToolSpec};
use serde_json::{Map, Value};

use crate::dates;

/// Most tools shown in one prompt: two groups of the shell's native tools (at most four
/// each) with the clock among them. A line is about 45 tokens.
pub(crate) const MAX_TOOLS: usize = 8;

/// Longest line a prompt spends on one tool: the longest native signature with its one-line
/// description, uncut (`calendar_add`, about 190 characters).
pub(crate) const MAX_TOOL_LINE_CHARS: usize = 240;

/// The word a tool that says what day it is carries among its `keywords`
/// ([`tells_today`]).
const TODAY: &str = "today";

/// Words that carry no meaning for ranking.
const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "from", "that", "this", "into", "onto", "about", "please", "can",
    "you", "your", "my", "me", "a", "an", "to", "of", "in", "on", "at", "it", "is", "be", "set",
    "get", "make",
];

/// Lowercase alphanumeric words of 3+ characters (split on `_` too), minus stopwords, without
/// a plural's `s` ("alarms" is "alarm").
fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() >= 3 && !STOPWORDS.contains(&w.as_str()))
        .map(|w| match w.strip_suffix('s') {
            Some(stem) if stem.chars().count() >= 3 => stem.to_owned(),
            _ => w,
        })
        .collect()
}

/// Whether `t` takes a day or a time.
pub(crate) fn takes_date(t: &ToolSpec) -> bool {
    t.params
        .iter()
        .any(|p| matches!(p.kind, ParamKind::Date | ParamKind::DateTime))
}

/// Whether `t` says what day it is: a public fact that lists "today" among its keywords (the
/// shell's `clock_now`).
pub(crate) fn tells_today(t: &ToolSpec) -> bool {
    t.is_public_fact() && t.keywords.iter().any(|k| k.eq_ignore_ascii_case(TODAY))
}

/// Tools for the current step, at most `cap`: ranked by how many task words appear in their
/// name, description or keywords (ties: those of the app in front, the clock, the cheaper
/// tier, then the name).
///
/// A native tool or a Shortcut works from any screen, so it is offered whatever app is in
/// front (it was offered only inside the app it declares, where it saves nothing). A tool of
/// the `Ui` tier acts through its app's screen and is offered only there.
///
/// A listed tool that takes a date brings the one that says what day it is along: without it
/// "Friday" can only be guessed.
pub(crate) fn relevant<'a>(
    tools: &'a [ToolSpec],
    foreground: &str,
    task: &str,
    cap: usize,
) -> Vec<&'a ToolSpec> {
    let task_words = words(task);
    let in_front = |t: &ToolSpec| t.app.as_deref() == Some(foreground);
    let mut scored: Vec<(usize, &ToolSpec)> = tools
        .iter()
        .filter(|t| t.tier != Tier::Ui || t.app.is_none() || in_front(t))
        .map(|t| {
            let tool_words = words(&format!(
                "{} {} {}",
                t.name,
                t.description,
                t.keywords.join(" ")
            ));
            (task_words.intersection(&tool_words).count(), t)
        })
        .collect();
    scored.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then(in_front(b).cmp(&in_front(a)))
            .then(tells_today(b).cmp(&tells_today(a)))
            .then(a.tier.cmp(&b.tier))
            .then(a.name.cmp(&b.name))
    });
    let ranked: Vec<&ToolSpec> = scored.into_iter().map(|(_, t)| t).collect();
    let mut shown: Vec<&ToolSpec> = ranked.iter().copied().take(cap).collect();
    if shown.iter().any(|t| takes_date(t)) && !shown.iter().any(|t| tells_today(t)) {
        if let Some(clock) = ranked.iter().copied().find(|t| tells_today(t)) {
            shown.pop();
            shown.push(clock);
        }
    }
    shown
}

fn kind_name(k: &ParamKind) -> String {
    match k {
        ParamKind::String => "string".to_owned(),
        ParamKind::Integer => "integer".to_owned(),
        ParamKind::Number => "number".to_owned(),
        ParamKind::Boolean => "boolean".to_owned(),
        ParamKind::Date => "date".to_owned(),
        ParamKind::DateTime => "datetime".to_owned(),
        ParamKind::Duration => "duration".to_owned(),
        ParamKind::Choice(words) => words.join("|"),
    }
}

/// `name(param: type, optional?: type): description` — raw, the caller sanitises.
pub(crate) fn signature(t: &ToolSpec) -> String {
    let params: Vec<String> = t
        .params
        .iter()
        .map(|p| {
            format!(
                "{}{}: {}",
                p.name,
                if p.required { "" } else { "?" },
                kind_name(&p.kind)
            )
        })
        .collect();
    format!("{}({}): {}", t.name, params.join(", "), t.description)
}

/// What the prompt says about times under the tools `shown`: the shapes of the kinds they
/// take, and which tool says what day it is. `None` when none of them takes one.
pub(crate) fn date_note(shown: &[&ToolSpec]) -> Option<String> {
    let mut notes = Vec::new();
    if shown.iter().any(|t| takes_date(t)) {
        notes.push(format!(
            "date is {}, datetime is {}, in the phone's local time.",
            dates::DATE_SHAPE,
            dates::DATE_TIME_SHAPE
        ));
        if let Some(t) = shown.iter().find(|t| tells_today(t)) {
            notes.push(format!("Call {} first to know what day it is.", t.name));
        }
    }
    if shown
        .iter()
        .any(|t| t.params.iter().any(|p| p.kind == ParamKind::Duration))
    {
        notes.push(format!("duration is {}.", dates::DURATION_SHAPE));
    }
    (!notes.is_empty()).then(|| notes.join(" "))
}

/// Why a tool call cannot be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ToolError {
    /// No tool with this name is offered.
    Unknown(String),
    /// `args` is not an object.
    ArgsNotObject,
    /// A required parameter is missing.
    Missing(String),
    /// A parameter has the wrong JSON type.
    WrongType(String, String),
    /// A parameter the tool does not declare.
    Unexpected(String),
    /// A day, a time or a length that is not one, with why.
    BadDate(String, String),
    /// A value outside a parameter's closed set.
    NotAChoice(String, Vec<String>),
}

fn short(s: &str) -> String {
    s.chars().take(40).collect()
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ToolError::Unknown(n) => write!(f, "there is no tool \"{}\"", short(n)),
            ToolError::ArgsNotObject => write!(f, "args must be a JSON object"),
            ToolError::Missing(p) => write!(f, "missing required parameter \"{}\"", short(p)),
            ToolError::WrongType(p, k) => write!(f, "parameter \"{}\" must be a {k}", short(p)),
            ToolError::Unexpected(p) => write!(f, "the tool has no parameter \"{}\"", short(p)),
            ToolError::BadDate(p, why) => write!(f, "parameter \"{}\": {why}", short(p)),
            ToolError::NotAChoice(p, words) => write!(
                f,
                "parameter \"{}\" must be one of: {}",
                short(p),
                words.join(", ")
            ),
        }
    }
}

/// Checks `v`, given for the parameter `name`, against its declared kind and normalises it
/// (numbers written as strings and the like).
fn coerce(name: &str, v: &Value, kind: &ParamKind) -> Result<Value, ToolError> {
    let wrong = || ToolError::WrongType(name.to_owned(), kind_name(kind));
    let dated = |r: Result<String, String>| {
        r.map(Value::String)
            .map_err(|why| ToolError::BadDate(name.to_owned(), why))
    };
    match (kind, v) {
        (ParamKind::Date, Value::String(s)) => return dated(dates::date(s)),
        (ParamKind::DateTime, Value::String(s)) => return dated(dates::date_time(s)),
        (ParamKind::Duration, Value::String(s)) => return dated(dates::duration(s)),
        (ParamKind::Choice(words), Value::String(s)) => {
            return words
                .iter()
                .find(|w| w.to_lowercase() == s.trim().to_lowercase())
                .map(|w| Value::String(w.clone()))
                .ok_or_else(|| ToolError::NotAChoice(name.to_owned(), words.clone()));
        }
        (ParamKind::Choice(words), _) => {
            return Err(ToolError::NotAChoice(name.to_owned(), words.clone()))
        }
        _ => {}
    }
    // A whole number, also one written as `5.0`.
    let whole = |f: f64| (f.fract() == 0.0 && f.abs() < 9.0e15).then(|| Value::from(f as i64));
    match (kind, v) {
        (ParamKind::String, Value::String(_)) => Some(v.clone()),
        (ParamKind::String, Value::Number(n)) => Some(Value::String(n.to_string())),
        (ParamKind::Integer, Value::Number(n)) if n.is_i64() || n.is_u64() => Some(v.clone()),
        (ParamKind::Integer, Value::Number(n)) => n.as_f64().and_then(whole),
        (ParamKind::Integer, Value::String(s)) => {
            let s = s.trim();
            let exact = s.parse::<i64>().ok().map(Value::from);
            exact.or_else(|| s.parse().ok().and_then(whole))
        }
        (ParamKind::Number, Value::Number(_)) => Some(v.clone()),
        (ParamKind::Number, Value::String(s)) => s
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        (ParamKind::Boolean, Value::Bool(_)) => Some(v.clone()),
        (ParamKind::Boolean, Value::String(s)) => match s.trim().to_lowercase().as_str() {
            "true" | "yes" => Some(Value::Bool(true)),
            "false" | "no" => Some(Value::Bool(false)),
            _ => None,
        },
        _ => None,
    }
    .ok_or_else(wrong)
}

/// Checks a call against the offered tools and returns the spec and normalised arguments.
pub(crate) fn check_call<'a>(
    tools: &'a [ToolSpec],
    name: &str,
    args: &Value,
) -> Result<(&'a ToolSpec, Value), ToolError> {
    let spec = tools
        .iter()
        .find(|t| t.name == name)
        .or_else(|| {
            tools
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(name.trim()))
        })
        .ok_or_else(|| ToolError::Unknown(name.to_owned()))?;
    let empty = Map::new();
    let given = match args {
        Value::Object(m) => m,
        Value::Null => &empty,
        _ => return Err(ToolError::ArgsNotObject),
    };
    if let Some(extra) = given
        .keys()
        .find(|k| !spec.params.iter().any(|p| p.name == **k))
    {
        return Err(ToolError::Unexpected(extra.clone()));
    }
    let mut out = Map::new();
    for p in &spec.params {
        match given.get(&p.name) {
            None | Some(Value::Null) if p.required => {
                return Err(ToolError::Missing(p.name.clone()))
            }
            None | Some(Value::Null) => {}
            Some(v) => {
                out.insert(p.name.clone(), coerce(&p.name, v, &p.kind)?);
            }
        }
    }
    Ok((spec, Value::Object(out)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_proto::{RiskCategory, Tier, ToolParam};
    use serde_json::json;

    fn tool(name: &str, desc: &str, tier: Tier, app: Option<&str>) -> ToolSpec {
        ToolSpec {
            name: name.into(),
            description: desc.into(),
            params: vec![
                ToolParam {
                    name: "title".into(),
                    description: String::new(),
                    kind: ParamKind::String,
                    required: true,
                },
                ToolParam {
                    name: "minutes".into(),
                    description: String::new(),
                    kind: ParamKind::Integer,
                    required: false,
                },
            ],
            tier,
            risk: RiskCategory::None,
            app: app.map(str::to_owned),
            self_contained: false,
            public_fact: false,
            always_ask: false,
            keywords: Vec::new(),
        }
    }

    /// Rule changed: a native tool or a Shortcut is offered whatever app is in front (was:
    /// only while the app it declares was, so a calendar tool never saved opening Calendar);
    /// a tool of the `Ui` tier keeps the old rule.
    #[test]
    fn offers_app_tools_everywhere_and_ranks_by_overlap() {
        let tools = vec![
            tool("music_play", "Play a song", Tier::Native, None),
            tool("reminder_add", "Add a reminder", Tier::Native, None),
            tool(
                "notes_append",
                "Append to a note",
                Tier::Shortcut,
                Some("com.apple.mobilenotes"),
            ),
            tool("timer_start", "Start a timer", Tier::Shortcut, None),
            tool(
                "wallet_scroll",
                "Scroll the wallet",
                Tier::Ui,
                Some("com.example.wallet"),
            ),
        ];
        let names = |front: &str, task: &str, cap: usize| -> Vec<String> {
            relevant(&tools, front, task, cap)
                .iter()
                .map(|t| t.name.clone())
                .collect()
        };
        assert_eq!(
            names("com.apple.Preferences", "add a reminder to buy milk", 2),
            ["reminder_add", "music_play"]
        );
        // From Settings, a task about a note gets the tool of Notes, first.
        let from_settings = names("com.apple.Preferences", "append to my notes", 10);
        assert_eq!(from_settings.first().unwrap(), "notes_append");
        assert_eq!(from_settings.len(), 4, "the Ui tool only in its app");
        assert_eq!(names("com.example.wallet", "scroll", 10).len(), 5);
        // With nothing in common, the tools of the app in front come first.
        assert_eq!(
            names("com.apple.mobilenotes", "hello", 10).first().unwrap(),
            "notes_append"
        );
    }

    /// Keywords rank a tool the model never sees them for, and a tool that takes a date
    /// brings the clock along even when the clock ranks below the cap.
    #[test]
    fn keywords_rank_and_a_date_brings_the_clock() {
        let mut clock = tool("clock_now", "Current date and time", Tier::Native, None);
        clock.params.clear();
        clock.self_contained = true;
        clock.public_fact = true;
        clock.keywords = vec!["today".into()];
        let mut find = tool(
            "calendar_find",
            "Events between two days",
            Tier::Native,
            None,
        );
        find.params[0].kind = ParamKind::Date;
        find.keywords = vec!["appointment".into(), "dentist".into()];
        let others =
            ["alarm_add", "alarm_dentist"].map(|n| tool(n, "Dentist alarms", Tier::Native, None));
        let tools: Vec<ToolSpec> = others.into_iter().chain([clock, find]).collect();
        let shown = relevant(&tools, "", "When are my dentist appointments", 2);
        let names: Vec<&str> = shown.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["calendar_find", "clock_now"]);
        assert!(!signature(shown[0]).contains("dentist"));
        let note = date_note(&shown).unwrap();
        assert!(note.contains("YYYY-MM-DDTHH:MM") && note.contains("Call clock_now first"));
        // No date among them: no clock forced in, no note.
        let shown = relevant(&tools[..3], "", "dentist alarms", 2);
        assert_eq!(shown.len(), 2);
        assert!(date_note(&shown).is_none());
    }

    #[test]
    fn validates_and_coerces_args() {
        let tools = vec![tool("reminder_add", "Add", Tier::Native, None)];
        let (_, args) = check_call(
            &tools,
            "reminder_add",
            &json!({"title": "Milk", "minutes": "5"}),
        )
        .unwrap();
        assert_eq!(args, json!({"title": "Milk", "minutes": 5}));
        // The parser keeps what no JSON number keeps as it is as a text.
        let given = json!({"title": "12.50", "minutes": "5.0"});
        let (_, args) = check_call(&tools, "reminder_add", &given).unwrap();
        assert_eq!(args, json!({"title": "12.50", "minutes": 5}));
        assert_eq!(
            check_call(&tools, "nope", &json!({})).unwrap_err(),
            ToolError::Unknown("nope".into())
        );
        assert_eq!(
            check_call(&tools, "reminder_add", &json!({})).unwrap_err(),
            ToolError::Missing("title".into())
        );
        assert_eq!(
            check_call(&tools, "reminder_add", &json!({"title": "x", "when": 1})).unwrap_err(),
            ToolError::Unexpected("when".into())
        );
        assert_eq!(
            check_call(
                &tools,
                "reminder_add",
                &json!({"title": "x", "minutes": "soon"})
            )
            .unwrap_err(),
            ToolError::WrongType("minutes".into(), "integer".into())
        );
        assert_eq!(
            check_call(&tools, "reminder_add", &json!([1])).unwrap_err(),
            ToolError::ArgsNotObject
        );
    }

    /// Sixteenth review (F7): the gate reads a call's arguments as flat text and numbers;
    /// `check_call` is what keeps them flat. Nested values, undeclared keys and values of the
    /// wrong kind never reach it.
    #[test]
    fn only_declared_flat_parameters_pass() {
        let tools = vec![tool("reminder_add", "Add", Tier::Native, None)];
        for bad in [
            json!({"title": {"a": "x"}}),
            json!({"title": ["x"]}),
            json!({"title": "x", "minutes": [5]}),
            json!({"title": "x", "minutes": {"n": 5}}),
        ] {
            assert!(
                matches!(
                    check_call(&tools, "reminder_add", &bad),
                    Err(ToolError::WrongType(..))
                ),
                "{bad}"
            );
        }
        assert_eq!(
            check_call(
                &tools,
                "reminder_add",
                &json!({"title": "x", "minutes": 5, "extra": {"k": 1}})
            )
            .unwrap_err(),
            ToolError::Unexpected("extra".into())
        );
        // What passes holds the declared parameters only, each a string or a number.
        let (_, args) = check_call(
            &tools,
            "reminder_add",
            &json!({"title": 482913, "minutes": "5"}),
        )
        .unwrap();
        assert_eq!(args, json!({"title": "482913", "minutes": 5}));
    }
}
