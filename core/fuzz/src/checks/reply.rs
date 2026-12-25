//! A model's reply: any text never breaks the parser, and every reply the JSON schema or
//! the GBNF grammar allows is accepted and means what it says.

use std::sync::OnceLock;

use jarvis_agent::{action_gbnf, action_json_schema, parse_model_output, ParseError};
use jarvis_proto::{Action, Direction};
use serde_json::{Map, Value};

use crate::bytes::Src;
use crate::gbnf::Grammar;
use crate::text::{any_char, text};

/// The parser reads this many characters of a reply (`jarvis_agent`'s bound; a reply is at
/// most `ACTION_MAX_TOKENS` = 256 tokens long).
const MAX_INPUT_CHARS: usize = 16_384;
/// The parser's nesting bound: deeper arguments are refused as malformed.
const MAX_NESTING: usize = 24;

/// What a canonical reply says, read by an ordinary JSON parser.
fn meaning(v: &Value) -> Action {
    let o = v.as_object().expect("a canonical reply is an object");
    let string = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_owned);
    // JSON Schema: a number with no fraction is an integer, however it is written.
    let int = |k: &str| {
        o.get(k).map(|v| {
            v.as_u64()
                .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as u64))
                .unwrap_or_else(|| panic!("{k} is an integer: {v}"))
        })
    };
    let element = |k: &str| int(k).map(|n| u32::try_from(n).expect("an element number"));
    let direction = || match string("direction").as_deref() {
        Some("up") => Direction::Up,
        Some("down") => Direction::Down,
        Some("left") => Direction::Left,
        Some("right") => Direction::Right,
        other => panic!("direction {other:?}"),
    };
    match string("action").expect("an action name").as_str() {
        "tap" => Action::Tap {
            element: element("element").unwrap(),
        },
        "long_press" => Action::LongPress {
            element: element("element").unwrap(),
            duration_ms: int("duration_ms").unwrap_or(800),
        },
        "type" => Action::Type {
            element: element("element"),
            text: string("text").unwrap(),
            submit: o.get("submit").and_then(Value::as_bool).unwrap_or(false),
        },
        "clear" => Action::Clear {
            element: element("element").unwrap(),
        },
        "scroll" => Action::Scroll {
            direction: direction(),
            element: element("element"),
        },
        "swipe" => Action::Swipe {
            direction: direction(),
            element: element("element"),
        },
        "tap_point" => Action::TapPoint {
            x: o["x"].as_f64().unwrap(),
            y: o["y"].as_f64().unwrap(),
        },
        "press_home" => Action::PressHome,
        "open_app" => Action::OpenApp {
            app: string("app").unwrap(),
        },
        "open_url" => Action::OpenUrl {
            url: string("url").unwrap(),
        },
        "wait" => Action::Wait {
            ms: int("ms").unwrap_or(1_000),
        },
        "call_tool" => Action::CallTool {
            name: string("name").unwrap(),
            args: o
                .get("args")
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new())),
        },
        "ask_user" => Action::AskUser {
            question: string("question").unwrap(),
        },
        "look" => Action::Look,
        "done" => Action::Done {
            summary: string("summary").unwrap_or_default(),
        },
        "fail" => Action::Fail {
            reason: string("reason").unwrap_or_default(),
        },
        other => panic!("action {other}"),
    }
}

/// The canonical reply that says `a`.
pub fn canonical(a: &Action) -> String {
    let mut o = match serde_json::to_value(a).expect("an action is JSON") {
        Value::Object(o) => o,
        other => panic!("{other}"),
    };
    // The core's own JSON tags the action `type`; the model's form calls it `action`.
    o.remove("type");
    o.retain(|_, v| !v.is_null());
    let mut out = Map::new();
    out.insert("action".to_owned(), Value::from(a.name()));
    out.extend(o);
    Value::Object(out).to_string()
}

/// How deeply `v` nests.
fn depth(v: &Value) -> usize {
    match v {
        Value::Array(a) => 1 + a.iter().map(depth).max().unwrap_or(0),
        Value::Object(o) => 1 + o.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

/// Whether two doubles are the same number as read from JSON text: `serde_json` (without
/// its `float_roundtrip` feature) may read one a unit in the last place off.
fn near(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= (4.0 * f64::EPSILON * a.abs().max(b.abs())).max(1e-300)
}

/// A text to type, on one line: a line break would press Return, which is asked separately,
/// and a control character cannot be typed.
pub(super) fn on_one_line(text: &str) -> String {
    let breaks = |c: char| c.is_control() || c == '\u{2028}' || c == '\u{2029}';
    if !text.contains(breaks) {
        return text.to_owned();
    }
    let parts = text.split(breaks).map(str::trim).filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join(" ")
}

/// Whether `a`, as read, is what `b` says (numbers compared by value: `1` is `1.0`).
fn same(a: &Action, b: &Action) -> bool {
    match (a, b) {
        (
            Action::Type {
                element: e,
                text: t,
                submit: s,
            },
            Action::Type {
                element,
                text,
                submit,
            },
        ) => e == element && s == submit && *t == on_one_line(text),
        (Action::TapPoint { x, y }, Action::TapPoint { x: u, y: v }) => {
            near(*x, *u) && near(*y, *v)
        }
        (Action::CallTool { name: n, args: x }, Action::CallTool { name: m, args: y }) => {
            n == m && same_json(x, y)
        }
        _ => a == b,
    }
}

/// Whether two JSON values are the same, doubles compared with a unit or two of the last
/// place to spare: `serde_json` reads some of them that far off.
pub fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            // Exact as integers when both are, else as the nearest double.
            match (x.as_i64(), y.as_i64(), x.as_u64(), y.as_u64()) {
                (Some(i), Some(j), _, _) => i == j,
                (_, _, Some(i), Some(j)) => i == j,
                _ => match (x.as_f64(), y.as_f64()) {
                    (Some(x), Some(y)) => near(x, y),
                    (x, y) => x == y,
                },
            }
        }
        // A number that no JSON number keeps as it is written (`-0`, `1e3`, more digits than
        // fit) stays as written; a parameter that wants a number reads it from there.
        (Value::String(d), Value::Number(n)) | (Value::Number(n), Value::String(d)) => {
            d.bytes()
                .all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b))
                && match (d.parse::<f64>(), n.as_f64()) {
                    (Ok(x), Some(y)) => near(x, y),
                    _ => false,
                }
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_json(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_json(v, w)))
        }
        _ => a == b,
    }
}

/// A reply constrained decoding may produce: accepted, and it means what it says.
fn accepted(what: &str, reply: &str) {
    if reply.chars().count() > MAX_INPUT_CHARS {
        return;
    }
    // A lone surrogate escape is allowed by both grammars and is no character: an ordinary
    // parser refuses the text; the core's reads U+FFFD. Only acceptance is checked then.
    let strict: Option<Value> = serde_json::from_str(reply).ok();
    let nested = strict.as_ref().map_or(0, depth);
    match parse_model_output(reply) {
        Ok(p) => {
            if let Some(v) = &strict {
                if has_twins(reply) {
                    return;
                }
                let want = meaning(v);
                assert!(
                    same(&p.action, &want),
                    "{what}: {reply}\n read as {:?}\n but says {want:?}",
                    p.action
                );
                round_trip(&p.action);
            }
        }
        Err(ParseError::Malformed | ParseError::NoAction) if nested > MAX_NESTING => {}
        // Which of two values counts is not guessed.
        Err(_) if has_twins(reply) => {}
        Err(e) => {
            // The nesting of a text no strict parser reads cannot be told: leave it.
            assert!(
                strict.is_none() && reply.matches(['{', '[']).count() > MAX_NESTING,
                "{what}: {reply}\n refused: {e}"
            );
        }
    }
}

/// Whether some object of `reply` gives a key twice (JSON does not say which one counts).
fn has_twins(reply: &str) -> bool {
    struct Twins(bool);
    impl<'de> serde::de::DeserializeSeed<'de> for &mut Twins {
        type Value = ();
        fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
            d.deserialize_any(self)
        }
    }
    impl<'de> serde::de::Visitor<'de> for &mut Twins {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("JSON")
        }
        fn visit_bool<E>(self, _: bool) -> Result<(), E> {
            Ok(())
        }
        fn visit_i64<E>(self, _: i64) -> Result<(), E> {
            Ok(())
        }
        fn visit_u64<E>(self, _: u64) -> Result<(), E> {
            Ok(())
        }
        fn visit_f64<E>(self, _: f64) -> Result<(), E> {
            Ok(())
        }
        fn visit_str<E>(self, _: &str) -> Result<(), E> {
            Ok(())
        }
        fn visit_unit<E>(self) -> Result<(), E> {
            Ok(())
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
            while a.next_element_seed(&mut *self)?.is_some() {}
            Ok(())
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
            let mut seen = std::collections::HashSet::new();
            while let Some(k) = a.next_key::<String>()? {
                self.0 |= !seen.insert(k);
                a.next_value_seed(&mut *self)?;
            }
            Ok(())
        }
    }
    let mut t = Twins(false);
    let mut d = serde_json::Deserializer::from_str(reply);
    let _ = serde::de::DeserializeSeed::deserialize(&mut t, &mut d);
    t.0
}

/// An action written canonically reads back as itself, alone, in prose and in a fence.
fn round_trip(a: &Action) {
    let line = canonical(a);
    if line.chars().count() > MAX_INPUT_CHARS - 64 {
        return;
    }
    for reply in [
        line.clone(),
        format!("Here is my answer:\n```json\n{line}\n```\nDone"),
    ] {
        match parse_model_output(&reply) {
            Ok(p) => assert!(same(&p.action, a), "{reply}\n reads as {:?}", p.action),
            Err(e) => panic!("{reply}\n does not read back: {e}"),
        }
    }
}

/// A value of a schema `{"type": ...}`, written as JSON text.
fn of_schema(s: &mut Src<'_>, schema: &Value, out: &mut String) {
    if let Some(c) = schema.get("const") {
        out.push_str(&c.to_string());
        return;
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        out.push_str(&s.pick(choices).to_string());
        return;
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("integer") => {
            let lo = schema.get("minimum").and_then(Value::as_u64).unwrap_or(0);
            let hi = schema
                .get("maximum")
                .and_then(Value::as_u64)
                .unwrap_or(u64::from(u32::MAX) * 4);
            let v = match s.below(4) {
                0 => lo,
                1 => hi,
                2 => lo + u64::from(s.u16()) % (hi - lo + 1),
                _ => lo + s.u64() % (hi - lo + 1),
            };
            out.push_str(&v.to_string());
            if s.chance(10) {
                out.push_str(".0");
            }
        }
        Some("number") => {
            let v = f64::from(s.u16()) / 65_535.0;
            out.push_str(&serde_json::to_string(&v).expect("a finite number"));
        }
        Some("boolean") => out.push_str(if s.chance(50) { "true" } else { "false" }),
        Some("string") => {
            let most = schema
                .get("maxLength")
                .and_then(Value::as_u64)
                .unwrap_or(4_000);
            let t: String = text(s).chars().take(most as usize).collect();
            string(s, &t, out);
        }
        Some("object") => any_object(s, 0, out),
        other => panic!("schema type {other:?}"),
    }
}

/// `t` as a JSON string, with some characters escaped that need not be.
fn string(s: &mut Src<'_>, t: &str, out: &mut String) {
    let how = s.below(4);
    if how != 0 {
        out.push_str(&Value::from(t).to_string());
        return;
    }
    out.push('"');
    for c in t.chars() {
        let mut units = [0u16; 2];
        for u in c.encode_utf16(&mut units) {
            out.push_str(&format!("\\u{u:04x}"));
        }
    }
    out.push('"');
}

fn any_value(s: &mut Src<'_>, level: usize, out: &mut String) {
    match s.below(if level > 5 { 6 } else { 9 }) {
        0 => out.push_str("null"),
        1 => out.push_str(if s.chance(50) { "true" } else { "false" }),
        2 => out.push_str(&(s.u64() as i64 >> s.below(60)).to_string()),
        3 => {
            let v = f64::from_bits(s.u64());
            let v = if v.is_finite() { v } else { 0.5 };
            out.push_str(&serde_json::to_string(&v).expect("a finite number"));
        }
        4 | 5 => {
            let t = text(s);
            string(s, &t, out);
        }
        6 => {
            out.push('[');
            for i in 0..s.below(4) {
                if i > 0 {
                    out.push(',');
                }
                any_value(s, level + 1, out);
            }
            out.push(']');
        }
        _ => any_object(s, level + 1, out),
    }
}

fn any_object(s: &mut Src<'_>, level: usize, out: &mut String) {
    out.push('{');
    for i in 0..s.below(5) {
        if i > 0 {
            out.push_str(if s.chance(50) { ", " } else { "," });
        }
        let k = if s.chance(60) {
            (*s.pick(&[
                "action", "element", "text", "query", "type", "args", "name", "n",
            ]))
            .to_owned()
        } else {
            text(s)
        };
        // Keys may repeat across the object; a repeated one is skipped by the caller.
        string(s, &k, out);
        out.push(':');
        any_value(s, level + 1, out);
    }
    out.push('}');
}

/// A reply of the JSON schema: one variant, its required fields, some of the others.
fn schema_reply(s: &mut Src<'_>, schema: &Value) -> String {
    let variants = schema["oneOf"].as_array().expect("variants");
    let v = s.pick(variants);
    let props = v["properties"].as_object().expect("properties");
    let required: Vec<&str> = v["required"]
        .as_array()
        .expect("required")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let mut keys: Vec<&String> = props
        .keys()
        .filter(|k| required.contains(&k.as_str()) || s.chance(50))
        .collect();
    // JSON objects have no order.
    let turn = s.below(keys.len().max(1));
    keys.rotate_left(turn);
    let gap = *s.pick(&["", " ", "\n  "]);
    let mut out = String::from("{");
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(gap);
        out.push_str(&format!("{}:{gap}", Value::from(k.as_str())));
        of_schema(s, &props[k.as_str()], &mut out);
    }
    out.push_str(gap);
    out.push('}');
    out
}

/// Small damage to a reply, as a small model does it.
fn damage(s: &mut Src<'_>, reply: &str) -> String {
    let mut chars: Vec<char> = reply.chars().collect();
    for _ in 0..1 + s.below(6) {
        if chars.is_empty() {
            break;
        }
        let i = usize::from(s.u16()) % chars.len();
        match s.below(6) {
            0 => {
                chars.remove(i);
            }
            1 => chars.insert(i, any_char(s)),
            2 => {
                chars[i] = *s.pick(&[
                    '"', '\'', '{', '}', '[', ']', ',', ':', '=', '\\', '(', ')', ' ', '0', 'e',
                ])
            }
            3 => chars.truncate(i),
            4 => {
                let j = (i + 1 + s.below(20)).min(chars.len());
                let part: Vec<char> = chars[i..j].to_vec();
                chars.splice(i..i, part);
            }
            _ => {
                let other = *s.pick(&[
                    "tap(3)",
                    "{\"action\":\"tap\",\"element\":3}",
                    "```",
                    "scroll(\"down\")",
                    "{{",
                ]);
                chars.splice(i..i, other.chars());
            }
        }
    }
    chars.into_iter().collect()
}

/// Whatever the parser made of `reply`, it makes again, and it reads back as itself.
fn any_reply(reply: &str) {
    let r = parse_model_output(reply);
    assert_eq!(format!("{r:?}"), format!("{:?}", parse_model_output(reply)));
    match r {
        Ok(p) => {
            assert!(p.thought.as_ref().is_none_or(|t| t.chars().count() <= 500));
            if let Action::TapPoint { x, y } = p.action {
                // Refused by validation unless in 0..1; never NaN.
                assert!(x.is_finite() && y.is_finite());
            } else {
                round_trip(&p.action);
            }
        }
        Err(e) => {
            let said = e.to_string();
            assert!(said.len() < 400, "an error of {} bytes", said.len());
        }
    }
}

/// Text as a reply; replies of the schema and of the grammar, whole and damaged.
pub fn check(data: &[u8]) {
    static SCHEMA: OnceLock<Value> = OnceLock::new();
    static GRAMMAR: OnceLock<Grammar> = OnceLock::new();
    let schema = SCHEMA.get_or_init(|| serde_json::from_str(&action_json_schema()).expect("JSON"));
    let grammar = GRAMMAR.get_or_init(|| Grammar::parse(&action_gbnf()));
    let mut s = Src::new(data);
    match s.below(8) {
        0..=2 => {
            let reply = schema_reply(&mut s, schema);
            accepted("schema", &reply);
        }
        3 | 4 => {
            let reply = grammar.sentence(&mut s, "root", 2_000);
            accepted("grammar", &reply);
        }
        5 | 6 => {
            let whole = if s.chance(50) {
                schema_reply(&mut s, schema)
            } else {
                grammar.sentence(&mut s, "root", 400)
            };
            any_reply(&damage(&mut s, &whole));
        }
        _ => any_reply(&String::from_utf8_lossy(s.rest())),
    }
}
