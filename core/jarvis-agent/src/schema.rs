//! The canonical action form, described once and exported as a JSON schema, a GBNF grammar
//! and the one-line examples shown to the model.
//!
//! Canonical form: one flat JSON object, the `"thought"` string first, then `"action"` with
//! the action name, then the action's fields in the order of [`ACTIONS`]. For example
//! `{"thought":"open Wi-Fi","action":"tap","element":3}`. The schema and the grammar allow
//! exactly this, in this order. The parser accepts far more (see `parser`), but everything
//! the schema and grammar allow parses to the action it spells.
//!
//! A request carries the grammar of the screen it is about ([`action_gbnf_on`]): a reply can
//! then only name an action the session can carry out and a number the screen lists.

use jarvis_proto::CompactScreen;

/// JSON shape of one action field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldKind {
    /// A 1-based element index (integer).
    Element,
    /// A string.
    Text,
    /// A boolean.
    Bool,
    /// `"up"`, `"down"`, `"left"` or `"right"`.
    Direction,
    /// A number in 0..1.
    Fraction,
    /// A non-negative integer of milliseconds.
    Millis,
    /// A JSON object (tool arguments).
    Object,
}

/// Whether a reply must hold a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Need {
    /// The action means nothing without it.
    Always,
    /// The canonical form holds it. The parser reads a reply without it too: `type` without
    /// an element goes into the focused field.
    Written,
    /// May be left out.
    Optional,
}

/// One field of an action. In every action the optional fields come last: llama.cpp makes a
/// model write a schema's required properties before its optional ones.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FieldSpec {
    /// Canonical key.
    pub name: &'static str,
    /// Value shape.
    pub kind: FieldKind,
    /// Whether a reply must hold it.
    pub need: Need,
    /// Other keys small models use for it (the parser accepts these too).
    pub aliases: &'static [&'static str],
}

/// One action of the canonical form. Examples use `<placeholder>` text for every free-text
/// field, never a name, contact, app or result: small models copy example strings into their
/// answers ("No contact named ..."), and a placeholder cannot pass for a real answer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ActionSpec {
    /// Canonical name (the `"action"` value), identical to `Action::name()`.
    pub name: &'static str,
    /// Other spellings the parser maps to this action (already normalised to snake_case).
    pub aliases: &'static [&'static str],
    /// Fields in canonical order.
    pub fields: &'static [FieldSpec],
    /// Canonical one-line example shown in the system prompt.
    pub example: &'static str,
}

const fn field(
    name: &'static str,
    kind: FieldKind,
    need: Need,
    aliases: &'static [&'static str],
) -> FieldSpec {
    FieldSpec {
        name,
        kind,
        need,
        aliases,
    }
}

const ELEMENT_ALIASES: &[&str] = &[
    "index",
    "id",
    "target",
    "element_id",
    "element_index",
    "elem",
    "idx",
];
const TEXT_ALIASES: &[&str] = &["input", "value", "content", "string"];
const SUBMIT_ALIASES: &[&str] = &["enter", "press_enter", "press_return", "return"];
const DIRECTION_ALIASES: &[&str] = &["dir", "to", "way"];
const ELEMENT: FieldSpec = field("element", FieldKind::Element, Need::Always, ELEMENT_ALIASES);
const ELEMENT_TO_TYPE_IN: FieldSpec = field(
    "element",
    FieldKind::Element,
    Need::Written,
    ELEMENT_ALIASES,
);
const ELEMENT_OPT: FieldSpec = field(
    "element",
    FieldKind::Element,
    Need::Optional,
    ELEMENT_ALIASES,
);
const DIRECTION: FieldSpec = field(
    "direction",
    FieldKind::Direction,
    Need::Always,
    DIRECTION_ALIASES,
);

impl ActionSpec {
    /// The action is only for a model that is shown screenshots.
    pub(crate) fn needs_picture(&self) -> bool {
        matches!(self.name, "look" | "tap_point")
    }

    /// Whether every reply with this action names an element.
    fn names_element(&self) -> bool {
        self.fields
            .iter()
            .any(|f| f.kind == FieldKind::Element && f.need != Need::Optional)
    }

    /// Whether the element it names must be a text input.
    fn into_input(&self) -> bool {
        matches!(self.name, "type" | "clear")
    }
}

/// What a session has for its model besides the list of elements. It follows from the
/// session's configuration, so it is the same at every step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Offer {
    /// The model can be shown a screenshot (`look`, `tap_point`).
    pub pictures: bool,
    /// The session has tools (`call_tool`).
    pub tools: bool,
}

impl Offer {
    /// Everything there is.
    pub const ALL: Offer = Offer {
        pictures: true,
        tools: true,
    };

    fn has(self, a: &ActionSpec) -> bool {
        (self.pictures || !a.needs_picture()) && (self.tools || a.name != "call_tool")
    }
}

/// Every action, in the order the prompt lists them.
pub(crate) const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        name: "tap",
        aliases: &["click", "press", "tap_element", "select", "touch"],
        fields: &[ELEMENT],
        example: r#"{"action":"tap","element":17}"#,
    },
    ActionSpec {
        name: "long_press",
        aliases: &["longpress", "hold", "press_and_hold", "long_tap"],
        fields: &[
            ELEMENT,
            field(
                "duration_ms",
                FieldKind::Millis,
                Need::Optional,
                &["duration", "ms", "milliseconds"],
            ),
        ],
        example: r#"{"action":"long_press","element":17,"duration_ms":800}"#,
    },
    ActionSpec {
        name: "type",
        aliases: &[
            "type_text",
            "input",
            "input_text",
            "enter_text",
            "write",
            "fill",
            "typing",
        ],
        fields: &[
            ELEMENT_TO_TYPE_IN,
            field("text", FieldKind::Text, Need::Always, TEXT_ALIASES),
            field("submit", FieldKind::Bool, Need::Optional, SUBMIT_ALIASES),
        ],
        example: r#"{"action":"type","element":4,"text":"<text>","submit":false}"#,
    },
    ActionSpec {
        name: "clear",
        aliases: &["clear_text", "erase", "clear_field"],
        fields: &[ELEMENT],
        example: r#"{"action":"clear","element":4}"#,
    },
    ActionSpec {
        name: "scroll",
        aliases: &["scroll_screen"],
        fields: &[DIRECTION, ELEMENT_OPT],
        example: r#"{"action":"scroll","direction":"down"}"#,
    },
    ActionSpec {
        name: "swipe",
        aliases: &["fling", "drag"],
        fields: &[DIRECTION, ELEMENT_OPT],
        example: r#"{"action":"swipe","direction":"left","element":6}"#,
    },
    ActionSpec {
        name: "tap_point",
        aliases: &[
            "tappoint",
            "tap_xy",
            "click_point",
            "tap_at",
            "tap_coordinates",
        ],
        fields: &[
            field("x", FieldKind::Fraction, Need::Always, &[]),
            field("y", FieldKind::Fraction, Need::Always, &[]),
        ],
        example: r#"{"action":"tap_point","x":0.5,"y":0.3}"#,
    },
    ActionSpec {
        name: "press_home",
        aliases: &["home", "go_home", "home_button", "press_home_button"],
        fields: &[],
        example: r#"{"action":"press_home"}"#,
    },
    ActionSpec {
        name: "open_app",
        aliases: &["launch", "launch_app", "open", "start_app", "openapp"],
        fields: &[field(
            "app",
            FieldKind::Text,
            Need::Always,
            &["app_name", "bundle_id", "name", "application"],
        )],
        example: r#"{"action":"open_app","app":"<app name>"}"#,
    },
    ActionSpec {
        name: "open_url",
        aliases: &["url", "open_link", "go_to_url", "navigate", "browse"],
        fields: &[field(
            "url",
            FieldKind::Text,
            Need::Always,
            &["link", "href", "uri"],
        )],
        example: r#"{"action":"open_url","url":"https://example.com"}"#,
    },
    ActionSpec {
        name: "wait",
        aliases: &["sleep", "pause"],
        fields: &[field(
            "ms",
            FieldKind::Millis,
            Need::Optional,
            &["duration_ms", "duration", "milliseconds", "time"],
        )],
        example: r#"{"action":"wait","ms":1000}"#,
    },
    ActionSpec {
        name: "call_tool",
        aliases: &["tool", "use_tool", "run_tool", "tool_call", "calltool"],
        fields: &[
            field(
                "name",
                FieldKind::Text,
                Need::Always,
                &["tool", "tool_name"],
            ),
            field(
                "args",
                FieldKind::Object,
                Need::Optional,
                &["arguments", "params", "parameters"],
            ),
        ],
        example: r#"{"action":"call_tool","name":"<tool>","args":{"<param>":"<value>"}}"#,
    },
    ActionSpec {
        name: "ask_user",
        aliases: &["ask", "question", "ask_human", "askuser"],
        fields: &[field(
            "question",
            FieldKind::Text,
            Need::Always,
            &["text", "message", "prompt", "q"],
        )],
        example: r#"{"action":"ask_user","question":"<question>"}"#,
    },
    ActionSpec {
        name: "look",
        aliases: &["screenshot", "look_at_screen", "see", "observe", "vision"],
        fields: &[],
        example: r#"{"action":"look"}"#,
    },
    ActionSpec {
        name: "done",
        aliases: &[
            "finish",
            "finished",
            "complete",
            "completed",
            "success",
            "end",
        ],
        fields: &[field(
            "summary",
            FieldKind::Text,
            Need::Optional,
            &["result", "message", "text", "answer", "reason"],
        )],
        example: r#"{"action":"done","summary":"<what was done, or the answer>"}"#,
    },
    ActionSpec {
        name: "fail",
        aliases: &["failed", "give_up", "abort", "error", "cannot"],
        fields: &[field(
            "reason",
            FieldKind::Text,
            Need::Optional,
            &["message", "text", "error", "summary"],
        )],
        example: r#"{"action":"fail","reason":"<why it cannot be done>"}"#,
    },
];

/// Keys the parser reads the model's thought from (canonical first).
pub(crate) const THOUGHT_KEYS: &[&str] = &[
    "thought",
    "thoughts",
    "thinking",
    "think",
    "reasoning",
    "rationale",
    "explanation",
    "plan",
];

/// Longest thought the grammar allows, in characters.
pub(crate) const MAX_THOUGHT_CHARS: usize = 200;

/// Every canonical action name, in prompt order.
pub fn action_names() -> Vec<&'static str> {
    ACTIONS.iter().map(|a| a.name).collect()
}

/// The canonical one-line example of every action, in prompt order.
pub fn action_examples() -> Vec<&'static str> {
    ACTIONS.iter().map(|a| a.example).collect()
}

fn field_schema(kind: FieldKind) -> String {
    match kind {
        // The same five digits as the grammar's `element` rule: without a maximum a runtime
        // may emit a number no screen has and the parser refuses.
        FieldKind::Element => r#"{"type":"integer","minimum":1,"maximum":99999}"#.to_owned(),
        FieldKind::Text => r#"{"type":"string"}"#.to_owned(),
        FieldKind::Bool => r#"{"type":"boolean"}"#.to_owned(),
        FieldKind::Direction => {
            r#"{"type":"string","enum":["up","down","left","right"]}"#.to_owned()
        }
        FieldKind::Fraction => r#"{"type":"number","minimum":0,"maximum":1}"#.to_owned(),
        FieldKind::Millis => r#"{"type":"integer","minimum":0,"maximum":99999}"#.to_owned(),
        FieldKind::Object => r#"{"type":"object"}"#.to_owned(),
    }
}

/// JSON schema (draft 2020-12 subset) of the canonical action object: a `oneOf` with one
/// closed object schema per action.
///
/// The text is put together by hand because its order is part of what it says. llama.cpp
/// makes a model write the required properties in the order in which they stand here, then
/// the optional ones, so the thought and the action come first and every field that a
/// canonical reply holds is required. A JSON map would sort the keys; whoever sends the
/// schema on sends this text as it is.
pub fn action_json_schema() -> String {
    action_json_schema_for(Offer::ALL)
}

/// [`action_json_schema`] with only the actions a session with this offer can carry out.
pub fn action_json_schema_for(offer: Offer) -> String {
    let variants: Vec<String> = ACTIONS
        .iter()
        .filter(|a| offer.has(a))
        .map(|a| {
            let mut properties = vec![
                format!(r#""thought":{{"type":"string","maxLength":{MAX_THOUGHT_CHARS}}}"#),
                format!(r#""action":{{"const":"{}"}}"#, a.name),
            ];
            let mut required = vec![r#""thought""#.to_owned(), r#""action""#.to_owned()];
            for f in a.fields {
                properties.push(format!(r#""{}":{}"#, f.name, field_schema(f.kind)));
                if f.need != Need::Optional {
                    required.push(format!(r#""{}""#, f.name));
                }
            }
            format!(
                r#"{{"type":"object","properties":{{{}}},"required":[{}],"additionalProperties":false}}"#,
                properties.join(","),
                required.join(",")
            )
        })
        .collect();
    format!(
        r#"{{"$schema":"https://json-schema.org/draft/2020-12/schema","title":"JarvisAction","oneOf":[{}]}}"#,
        variants.join(",")
    )
}

fn gbnf_rule_name(action: &str) -> String {
    format!("act-{}", action.replace('_', "-"))
}

fn gbnf_value_rule(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Element => "element",
        FieldKind::Text => "string",
        FieldKind::Bool => "boolean",
        FieldKind::Direction => "direction",
        FieldKind::Fraction => "fraction",
        FieldKind::Millis => "millis",
        FieldKind::Object => "object",
    }
}

/// GBNF grammar (llama.cpp dialect) of the canonical action object, one line, no extra
/// whitespace beyond single optional spaces.
pub fn action_gbnf() -> String {
    gbnf(Offer::ALL, None)
}

/// The grammar of a reply to `screen` in a session with this offer: only actions that can do
/// something there (no `look` for a model that sees no pictures, no `type` where nothing takes
/// text), only numbers the screen lists, and for `type` and `clear` only text inputs. A covered
/// or disabled control keeps its number: its refusal says why, where a missing number would
/// push the model onto another control.
pub fn action_gbnf_on(offer: Offer, screen: &CompactScreen) -> String {
    gbnf(offer, Some(screen))
}

/// `"7" | "8" | "9"`, the numbers of these elements.
fn gbnf_numbers<'a>(elements: impl Iterator<Item = &'a jarvis_proto::Element>) -> String {
    let numbers: Vec<String> = elements.map(|e| format!("\"{}\"", e.index)).collect();
    numbers.join(" | ")
}

fn gbnf(offer: Offer, screen: Option<&CompactScreen>) -> String {
    let (elements, inputs) = match screen {
        None => ("[1-9] [0-9]{0,4}".to_owned(), "element".to_owned()),
        Some(s) => (
            gbnf_numbers(s.elements.iter()),
            gbnf_numbers(s.elements.iter().filter(|e| e.role.is_text_input())),
        ),
    };
    let possible = |a: &&ActionSpec| {
        let there = if a.into_input() { &inputs } else { &elements };
        offer.has(a) && !(a.names_element() && there.is_empty())
    };
    let actions = || ACTIONS.iter().filter(possible);
    let mut out = String::new();
    out.push_str("root ::= \"{\" ws thought action-body ws \"}\"\n");
    out.push_str(&format!(
        "thought ::= \"\\\"thought\\\"\" ws \":\" ws \"\\\"\" char{{0,{MAX_THOUGHT_CHARS}}} \"\\\"\" ws \",\" ws\n"
    ));
    let alts: Vec<String> = actions().map(|a| gbnf_rule_name(a.name)).collect();
    out.push_str(&format!("action-body ::= {}\n", alts.join(" | ")));
    for a in actions() {
        let mut rule = format!(
            "{} ::= \"\\\"action\\\"\" ws \":\" ws \"\\\"{}\\\"\"",
            gbnf_rule_name(a.name),
            a.name
        );
        for f in a.fields {
            if f.kind == FieldKind::Element && elements.is_empty() {
                continue; // nothing is listed, so there is no number to give
            }
            let value = if f.kind == FieldKind::Element && a.into_input() {
                "input"
            } else {
                gbnf_value_rule(f.kind)
            };
            let part = format!("ws \",\" ws \"\\\"{}\\\"\" ws \":\" ws {value}", f.name,);
            if f.need == Need::Optional {
                rule.push_str(&format!(" ( {part} )?"));
            } else {
                rule.push(' ');
                rule.push_str(&part);
            }
        }
        out.push_str(&rule);
        out.push('\n');
    }
    for (rule, numbers) in [("element", &elements), ("input", &inputs)] {
        if !numbers.is_empty() {
            out.push_str(&format!("{rule} ::= {numbers}\n"));
        }
    }
    out.push_str(concat!(
        "millis ::= [0-9]{1,5}\n",
        "fraction ::= \"0\" (\".\" [0-9]{1,4})? | \"1\" (\".\" \"0\"{1,4})?\n",
        "boolean ::= \"true\" | \"false\"\n",
        "direction ::= \"\\\"up\\\"\" | \"\\\"down\\\"\" | \"\\\"left\\\"\" | \"\\\"right\\\"\"\n",
        "string ::= \"\\\"\" char* \"\\\"\"\n",
        "char ::= [^\"\\\\\\x7F\\x00-\\x1F] | \"\\\\\" ([\"\\\\/bfnrt] | \"u\" [0-9a-fA-F]{4})\n",
        "object ::= \"{\" ws ( string ws \":\" ws value ( ws \",\" ws string ws \":\" ws value )* )? ws \"}\"\n",
        "array ::= \"[\" ws ( value ( ws \",\" ws value )* )? ws \"]\"\n",
        "value ::= object | array | string | number | boolean | \"null\"\n",
        "number ::= \"-\"? (\"0\" | [1-9] [0-9]{0,15}) (\".\" [0-9]{1,15})?\n",
        "ws ::= \" \"?\n",
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lenient::{parse_value, LVal};
    use serde_json::Value;

    #[test]
    fn names_match_proto_action_names() {
        use jarvis_proto::{Action, Direction};
        let all = [
            Action::Tap { element: 1 },
            Action::LongPress {
                element: 1,
                duration_ms: 1,
            },
            Action::Type {
                element: None,
                text: String::new(),
                submit: false,
            },
            Action::Clear { element: 1 },
            Action::Scroll {
                direction: Direction::Up,
                element: None,
            },
            Action::Swipe {
                direction: Direction::Up,
                element: None,
            },
            Action::TapPoint { x: 0.0, y: 0.0 },
            Action::PressHome,
            Action::OpenApp { app: String::new() },
            Action::OpenUrl { url: String::new() },
            Action::Wait { ms: 1 },
            Action::CallTool {
                name: String::new(),
                args: Value::Null,
            },
            Action::AskUser {
                question: String::new(),
            },
            Action::Look,
            Action::Done {
                summary: String::new(),
            },
            Action::Fail {
                reason: String::new(),
            },
        ];
        let names: Vec<&str> = all.iter().map(Action::name).collect();
        assert_eq!(names, action_names());
    }

    /// The keys of an object as they stand in the text.
    fn keys(v: &LVal) -> Vec<&str> {
        let LVal::Obj(pairs) = v else {
            panic!("not an object: {v:?}")
        };
        pairs.iter().map(|(k, _)| k.as_str()).collect()
    }

    fn at<'a>(v: &'a LVal, key: &str) -> &'a LVal {
        let LVal::Obj(pairs) = v else {
            panic!("not an object: {v:?}")
        };
        &pairs.iter().find(|(k, _)| k == key).unwrap().1
    }

    /// The order in which llama.cpp makes a model write each reply: the required properties
    /// as they stand in the schema's text, then the optional ones as they stand
    /// (`json-schema-to-grammar.cpp`, `_build_object_rule`). It has to be the thought, the
    /// action, then the fields in canonical order: a model that must write the action first
    /// chooses it before it thinks, and one that must write the text first can leave out the
    /// field it belongs in.
    #[test]
    fn the_schema_text_makes_a_server_write_thought_action_fields() {
        let text: Vec<char> = action_json_schema().chars().collect();
        let schema = parse_value(&text).unwrap();
        let LVal::Arr(variants) = at(&schema, "oneOf") else {
            panic!("oneOf is not a list")
        };
        assert_eq!(variants.len(), ACTIONS.len());
        for (variant, spec) in variants.iter().zip(ACTIONS) {
            let properties = keys(at(variant, "properties"));
            let LVal::Arr(required) = at(variant, "required") else {
                panic!("{}: required is not a list", spec.name)
            };
            let is_required = |k: &str| required.contains(&LVal::Str(k.to_owned()));
            let (first, last): (Vec<&str>, Vec<&str>) =
                properties.into_iter().partition(|k| is_required(k));
            let written: Vec<&str> = first.into_iter().chain(last).collect();
            let canonical: Vec<&str> = ["thought", "action"]
                .into_iter()
                .chain(spec.fields.iter().map(|f| f.name))
                .collect();
            assert_eq!(written, canonical, "{}", spec.name);
        }
    }

    #[test]
    fn schema_is_valid_json_and_deterministic() {
        let a = action_json_schema();
        let v: Value = serde_json::from_str(&a).unwrap();
        assert_eq!(v["oneOf"].as_array().unwrap().len(), ACTIONS.len());
        assert_eq!(a, action_json_schema());
    }
}
