//! The canonical action form, described once and exported as a JSON schema, a GBNF grammar
//! and the one-line examples shown to the model.
//!
//! Canonical form: one flat JSON object, the `"thought"` string first, then `"action"` with
//! the action name, then the action's fields in the order of [`ACTIONS`]. For example
//! `{"thought":"open Wi-Fi","action":"tap","element":3}`. The schema and the grammar allow
//! exactly this, in this order, and only what the request at hand can use ([`Offer`]): the
//! numbers of the elements the prompt lists, `call_tool` when it lists a tool. The parser
//! accepts far more (see `parser`), but everything the schema and grammar allow parses to
//! the action it spells (`tests/grammar.rs`).

use jarvis_safety::{MAX_LONG_PRESS_MS, MAX_WAIT_MS};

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
    /// Whole milliseconds, from the first to the second number.
    Millis(u64, u64),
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

pub(crate) const ELEMENT_ALIASES: &[&str] = &[
    "index",
    "id",
    "target",
    "element_id",
    "element_index",
    "element_number",
    "elements",
    "elem",
    "idx",
    "number",
    "field",
    "row",
    "item",
    "cell",
    "button",
    "node",
    "on",
    "in",
    "into",
];
/// The same where the element may be left out and a number may say how far or how often.
const ELEMENT_OPT_ALIASES: &[&str] = &[
    "index",
    "id",
    "target",
    "element_id",
    "element_index",
    "element_number",
    "elem",
    "idx",
    "field",
    "row",
    "item",
    "cell",
    "on",
    "in",
];
/// The shortest press iOS takes for a long one (its default is 0.5 seconds).
pub(crate) const MIN_LONG_PRESS_MS: u64 = 500;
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
    ELEMENT_OPT_ALIASES,
);
const DIRECTION: FieldSpec = field(
    "direction",
    FieldKind::Direction,
    Need::Always,
    DIRECTION_ALIASES,
);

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
                FieldKind::Millis(MIN_LONG_PRESS_MS, MAX_LONG_PRESS_MS),
                Need::Optional,
                &["duration", "ms", "milliseconds", "seconds"],
            ),
        ],
        example: r#"{"action":"long_press","element":17}"#,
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
        example: r#"{"action":"open_url","url":"<url>"}"#,
    },
    ActionSpec {
        name: "wait",
        aliases: &["sleep", "pause"],
        fields: &[field(
            "ms",
            FieldKind::Millis(1, MAX_WAIT_MS),
            Need::Optional,
            &["duration_ms", "duration", "milliseconds", "time", "seconds"],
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

/// Most ranges of numbers a grammar tells apart: a model runtime follows every alternative
/// that still fits, at every token. Where every row of a list holds a button, the rows are every
/// second number: 13 ranges at most on the captured screens (iOS's form for a contact).
const MAX_RANGES: usize = 16;

/// The numbers of the elements a model can name: ranges, the first and the last of each,
/// ascending and apart.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Numbers(Vec<(u32, u32)>);

impl Numbers {
    /// 1 to `last`; none for 0.
    pub fn up_to(last: u32) -> Self {
        Self((last > 0).then_some((1, last)).into_iter().collect())
    }

    /// These numbers. The nearest ranges are joined while there are more than
    /// [`MAX_RANGES`]: a number between them that names nothing is refused by the session.
    pub fn of(numbers: impl IntoIterator<Item = u32>) -> Self {
        let mut sorted: Vec<u32> = numbers.into_iter().collect();
        sorted.sort_unstable();
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for n in sorted {
            match ranges.last_mut() {
                Some((_, last)) if n <= last.saturating_add(1) => *last = n,
                _ => ranges.push((n, n)),
            }
        }
        while ranges.len() > MAX_RANGES {
            let gaps = ranges.iter().zip(ranges.iter().skip(1));
            let nearest = gaps
                .enumerate()
                .min_by_key(|(_, ((_, end), (start, _)))| start - end)
                .map_or(0, |(i, _)| i);
            let (_, last) = ranges.remove(nearest + 1);
            if let Some(range) = ranges.get_mut(nearest) {
                range.1 = last;
            }
        }
        Self(ranges)
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `number` is one of them.
    pub fn has(&self, number: u32) -> bool {
        self.0.iter().any(|(a, b)| (*a..=*b).contains(&number))
    }

    /// The first and the last number, if there is one.
    pub fn ends(&self) -> Option<(u32, u32)> {
        Some((self.0.first()?.0, self.0.last()?.1))
    }
}

/// Where a scroll or a swipe in one direction can be made.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Drag {
    /// On the page as a whole (no element is named).
    pub page: bool,
    /// On one of these elements.
    pub elements: Numbers,
}

/// The four directions, in the order of [`DIRECTIONS`].
pub type Drags = [Drag; 4];

/// The directions as a reply writes them.
const DIRECTIONS: [&str; 4] = ["up", "down", "left", "right"];

/// What a reply to one request can use. The schema and the grammar of the request allow
/// nothing else: a model that is held to them cannot name an element the prompt does not
/// list, type into a button, tap what is greyed out, or choose an action that would be
/// refused whatever is on the screen (`crate::session`, `offers`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The elements that can be tapped.
    pub tap: Numbers,
    /// Those that can be held down.
    pub long_press: Numbers,
    /// Those that take a text.
    pub type_into: Numbers,
    /// Those that hold a text to clear.
    pub clear: Numbers,
    /// Where a scroll can be made, by direction.
    pub scroll: Drags,
    /// Where a swipe can be made, by direction.
    pub swipe: Drags,
    /// Home (`press_home`).
    pub home: bool,
    /// The shortest wait in milliseconds; `None`: waiting is no use.
    pub wait: Option<u64>,
    /// The owner can be asked (`ask_user`).
    pub ask: bool,
    /// The prompt lists a tool (`call_tool`).
    pub tools: bool,
    /// The model can be shown the screen (`look`).
    pub vision: bool,
    /// A screenshot is attached (`tap_point`).
    pub picture: bool,
    /// A short thought comes before the action.
    pub thought: bool,
}

impl Offer {
    /// Every action, on a screen of any length: more elements than any screen has.
    pub fn any() -> Self {
        Self::on(Numbers::up_to(99_999))
    }

    /// Every action, each on all of `elements`.
    pub fn on(elements: Numbers) -> Self {
        let drag = Drag {
            page: true,
            elements: elements.clone(),
        };
        let drags = std::array::from_fn(|_| drag.clone());
        Offer {
            tap: elements.clone(),
            long_press: elements.clone(),
            type_into: elements.clone(),
            clear: elements,
            scroll: drags.clone(),
            swipe: drags,
            home: true,
            wait: Some(1),
            ask: true,
            tools: true,
            vision: true,
            picture: true,
            thought: true,
        }
    }

    /// The ways to write `spec` in a reply to this request; none when it cannot be used.
    fn forms(&self, spec: &'static ActionSpec) -> Vec<Form> {
        let on = |elements: &Numbers| {
            let field = |f: &'static FieldSpec| match f.kind {
                FieldKind::Element => Part::of(f, Holds::Element(elements.clone())),
                _ => Part::plain(f),
            };
            let form = spec.fields.iter().map(field).collect();
            (!elements.is_empty()).then_some(form).into_iter().collect()
        };
        let plain = |open: bool| {
            let form = spec.fields.iter().map(Part::plain).collect();
            open.then_some(form).into_iter().collect()
        };
        match spec.name {
            "tap" => on(&self.tap),
            "long_press" => on(&self.long_press),
            "type" => on(&self.type_into),
            "clear" => on(&self.clear),
            "scroll" => drag_forms(spec, &self.scroll),
            "swipe" => drag_forms(spec, &self.swipe),
            "press_home" => plain(self.home),
            "wait" => self
                .wait
                .map(|from| wait_form(spec, from))
                .into_iter()
                .collect(),
            "ask_user" => plain(self.ask),
            "call_tool" => plain(self.tools),
            "look" => plain(self.vision),
            "tap_point" => plain(self.picture),
            _ => plain(true),
        }
    }

    /// The actions of this request, each with the ways to write it.
    fn actions(&self) -> impl Iterator<Item = (&'static ActionSpec, Vec<Form>)> + '_ {
        let forms = ACTIONS.iter().map(|a| (a, self.forms(a)));
        forms.filter(|(_, forms)| !forms.is_empty())
    }
}

/// One way to write an action: its fields, in canonical order.
type Form = Vec<Part>;

/// A field in one [`Form`].
struct Part {
    name: &'static str,
    /// It may be left out.
    optional: bool,
    holds: Holds,
}

/// What a field can hold in one request.
#[derive(Clone)]
enum Holds {
    Element(Numbers),
    Direction(Vec<&'static str>),
    Any(FieldKind),
}

impl Part {
    fn of(field: &FieldSpec, holds: Holds) -> Self {
        Part {
            name: field.name,
            optional: field.need == Need::Optional,
            holds,
        }
    }

    fn plain(field: &FieldSpec) -> Self {
        Self::of(field, Holds::Any(field.kind))
    }
}

/// The ways to write a scroll or a swipe: one for all the directions that go the same way.
fn drag_forms(spec: &ActionSpec, drags: &Drags) -> Vec<Form> {
    let mut groups: Vec<(&Drag, Vec<&'static str>)> = Vec::new();
    for (drag, direction) in drags.iter().zip(DIRECTIONS) {
        if !drag.page && drag.elements.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|(d, _)| *d == drag) {
            Some((_, directions)) => directions.push(direction),
            None => groups.push((drag, vec![direction])),
        }
    }
    let form = |(drag, directions): (&Drag, Vec<&'static str>)| {
        let field = |f: &FieldSpec| match f.kind {
            FieldKind::Direction => Some(Part::of(f, Holds::Direction(directions.clone()))),
            FieldKind::Element if drag.elements.is_empty() => None,
            FieldKind::Element => Some(Part {
                optional: drag.page,
                ..Part::of(f, Holds::Element(drag.elements.clone()))
            }),
            _ => Some(Part::plain(f)),
        };
        spec.fields.iter().filter_map(field).collect()
    };
    groups.into_iter().map(form).collect()
}

/// A wait of at least `from` milliseconds. One without a duration is a short one, so a longer
/// one has to be written out.
fn wait_form(spec: &ActionSpec, from: u64) -> Form {
    let field = |f: &FieldSpec| match f.kind {
        FieldKind::Millis(least, most) if from > least => Part {
            optional: false,
            ..Part::of(f, Holds::Any(FieldKind::Millis(from.min(most), most)))
        },
        _ => Part::plain(f),
    };
    spec.fields.iter().map(field).collect()
}

fn whole_schema(min: u64, max: u64) -> String {
    format!(r#"{{"type":"integer","minimum":{min},"maximum":{max}}}"#)
}

fn field_schema(kind: FieldKind) -> String {
    match kind {
        FieldKind::Element => r#"{"type":"integer"}"#.to_owned(),
        FieldKind::Text => r#"{"type":"string"}"#.to_owned(),
        FieldKind::Bool => r#"{"type":"boolean"}"#.to_owned(),
        FieldKind::Direction => direction_schema(&DIRECTIONS),
        FieldKind::Fraction => r#"{"type":"number","minimum":0,"maximum":1}"#.to_owned(),
        FieldKind::Millis(min, max) => whole_schema(min, max),
        FieldKind::Object => r#"{"type":"object"}"#.to_owned(),
    }
}

fn direction_schema(directions: &[&str]) -> String {
    let quoted: Vec<String> = directions.iter().map(|d| format!("\"{d}\"")).collect();
    format!(r#"{{"type":"string","enum":[{}]}}"#, quoted.join(","))
}

/// A property of one variant of the schema: its name, whether it is required, what it holds.
type Property = (&'static str, bool, String);

/// `form` as variants of the schema. A client can hold a whole number between two limits and to
/// nothing finer (Apple's guided generation), so elements with others between them take one
/// variant for each range; the variants exclude each other.
fn variants(form: &Form) -> Vec<Vec<Property>> {
    let mut out: Vec<Vec<Property>> = vec![Vec::new()];
    for part in form {
        let every = |out: &mut Vec<Vec<Property>>, required: bool, schema: String| {
            for variant in out {
                variant.push((part.name, required, schema.clone()));
            }
        };
        match &part.holds {
            Holds::Any(kind) => every(&mut out, !part.optional, field_schema(*kind)),
            Holds::Direction(list) => every(&mut out, !part.optional, direction_schema(list)),
            Holds::Element(numbers) => {
                let ranges: Vec<String> = numbers
                    .0
                    .iter()
                    .map(|(first, last)| whole_schema(u64::from(*first), u64::from(*last)))
                    .collect();
                if let [one] = ranges.as_slice() {
                    every(&mut out, !part.optional, one.clone());
                    continue;
                }
                let without = part.optional.then(|| out.clone()).into_iter().flatten();
                let with = ranges.into_iter().flat_map(|range| {
                    let mut of_range = out.clone();
                    every(&mut of_range, true, range);
                    of_range
                });
                out = without.chain(with).collect();
            }
        }
    }
    out
}

/// [`action_json_schema_for`] any request.
pub fn action_json_schema() -> String {
    action_json_schema_for(&Offer::any())
}

/// JSON schema (draft 2020-12 subset) of the canonical action object: a `oneOf` of closed object
/// schemas, one for each way to write an action (one an action, unless what it can name or where
/// it can go has gaps: [`variants`]). It allows exactly what [`action_gbnf_for`] allows.
///
/// The text is put together by hand because its order is part of what it says. llama.cpp
/// makes a model write the required properties in the order in which they stand here, then
/// the optional ones, so the thought and the action come first and every field that a
/// canonical reply holds is required. A JSON map would sort the keys; whoever sends the
/// schema on sends this text as it is.
pub fn action_json_schema_for(offer: &Offer) -> String {
    let mut all = Vec::new();
    for (action, forms) in offer.actions() {
        for fields in forms.iter().flat_map(variants) {
            let mut properties = Vec::new();
            let mut required = Vec::new();
            if offer.thought {
                properties.push(format!(
                    r#""thought":{{"type":"string","maxLength":{MAX_THOUGHT_CHARS}}}"#
                ));
                required.push(r#""thought""#.to_owned());
            }
            properties.push(format!(r#""action":{{"const":"{}"}}"#, action.name));
            required.push(r#""action""#.to_owned());
            for (name, needed, schema) in fields {
                properties.push(format!(r#""{name}":{schema}"#));
                if needed {
                    required.push(format!(r#""{name}""#));
                }
            }
            all.push(format!(
                r#"{{"type":"object","properties":{{{}}},"required":[{}],"additionalProperties":false}}"#,
                properties.join(","),
                required.join(",")
            ));
        }
    }
    format!(
        r#"{{"$schema":"https://json-schema.org/draft/2020-12/schema","title":"JarvisAction","oneOf":[{}]}}"#,
        all.join(",")
    )
}

/// GBNF alternatives for the whole numbers from `min` to `max`, without leading zeros.
///
/// Written digit by digit instead of as a list of numbers: llama.cpp follows every
/// alternative that still fits at every token, so a list of 150 numbers would cost 150 times
/// the work where this costs three or four.
fn whole_number(min: u64, max: u64) -> String {
    let mut alternatives = Vec::new();
    let mut from = min;
    while from <= max {
        // Up to the last number with as many digits as `from`.
        let digits = from.to_string().len();
        let longest = "9".repeat(digits).parse().unwrap_or(max);
        let to = max.min(longest);
        alternatives.push(same_length(&from.to_string(), &to.to_string()));
        from = to.saturating_add(1);
    }
    alternatives.join(" | ")
}

/// The numbers from `from` to `to`, which have the same number of digits.
fn same_length(from: &str, to: &str) -> String {
    let any = |n: usize| match n {
        0 => String::new(),
        1 => " [0-9]".to_owned(),
        n => format!(" [0-9]{{{n}}}"),
    };
    let digit = |a: char, b: char| {
        if a == b {
            format!("\"{a}\"")
        } else {
            format!("[{a}-{b}]")
        }
    };
    let (Some(a), Some(b)) = (from.chars().next(), to.chars().next()) else {
        return String::new();
    };
    let (rest_a, rest_b) = (&from[1..], &to[1..]);
    let n = rest_a.len();
    let (zeros, nines) = ("0".repeat(n), "9".repeat(n));
    if rest_a == zeros && rest_b == nines {
        return format!("{}{}", digit(a, b), any(n));
    }
    if a == b {
        return format!("{} ({})", digit(a, a), same_length(rest_a, rest_b));
    }
    let next = |c: char| char::from_u32(u32::from(c) + 1).unwrap_or(c);
    let before = |c: char| char::from_u32(u32::from(c) - 1).unwrap_or(c);
    let mut parts = Vec::new();
    // The first digit with the rest from `from` on, the digits between with any rest, the
    // last digit with the rest up to `to`.
    let low = if rest_a == zeros {
        a
    } else {
        parts.push(format!("{} ({})", digit(a, a), same_length(rest_a, &nines)));
        next(a)
    };
    let high = if rest_b == nines { b } else { before(b) };
    if low <= high {
        parts.push(format!("{}{}", digit(low, high), any(n)));
    }
    if high != b {
        parts.push(format!("{} ({})", digit(b, b), same_length(&zeros, rest_b)));
    }
    parts.join(" | ")
}

fn gbnf_rule_name(action: &str) -> String {
    format!("act-{}", action.replace('_', "-"))
}

fn gbnf_value(kind: FieldKind) -> String {
    match kind {
        FieldKind::Element => "element".to_owned(),
        FieldKind::Text => "string".to_owned(),
        FieldKind::Bool => "boolean".to_owned(),
        FieldKind::Direction => "direction".to_owned(),
        FieldKind::Fraction => "fraction".to_owned(),
        FieldKind::Millis(min, max) => format!("({})", whole_number(min, max)),
        FieldKind::Object => "object".to_owned(),
    }
}

/// The rules for the numbers of elements: one for each different set of them.
#[derive(Default)]
struct ElementRules(Vec<Numbers>);

impl ElementRules {
    /// The name of the rule for `numbers`.
    fn name(&mut self, numbers: &Numbers) -> String {
        let place = self.0.iter().position(|n| n == numbers).unwrap_or_else(|| {
            self.0.push(numbers.clone());
            self.0.len() - 1
        });
        match place {
            0 => "element".to_owned(),
            n => format!("element-{}", n + 1),
        }
    }

    fn write(&self, out: &mut String) {
        let mut names = Self::default();
        for numbers in &self.0 {
            let ranges = numbers.0.iter();
            let ranges: Vec<String> = ranges
                .map(|(first, last)| whole_number(u64::from(*first), u64::from(*last)))
                .collect();
            let name = names.name(numbers);
            out.push_str(&format!("{name} ::= {}\n", ranges.join(" | ")));
        }
    }
}

/// `form` without the action's name.
fn gbnf_form(form: &Form, elements: &mut ElementRules) -> String {
    let field = |part: &Part| {
        let value = match &part.holds {
            Holds::Element(numbers) => elements.name(numbers),
            Holds::Direction(list) if list.len() == DIRECTIONS.len() => "direction".to_owned(),
            Holds::Direction(list) => {
                let texts: Vec<String> = list.iter().map(|d| format!("\"\\\"{d}\\\"\"")).collect();
                format!("({})", texts.join(" | "))
            }
            Holds::Any(kind) => gbnf_value(*kind),
        };
        let written = format!("\",\\\"{}\\\":\" {value}", part.name);
        if part.optional {
            format!(" ( {written} )?")
        } else {
            format!(" {written}")
        }
    };
    form.iter().map(field).collect()
}

/// [`action_gbnf_for`] any request.
pub fn action_gbnf() -> String {
    action_gbnf_for(&Offer::any())
}

/// GBNF grammar (llama.cpp dialect) of the canonical action object, written the one way the
/// prompt shows it: no space outside of a text. So what the model decides is the action and
/// its values, and the engine writes everything between them itself (`jarvis-llm`,
/// `forced.rs`). What the actions have in common stands before the choice between them, so
/// that only one path is followed until the action's name.
pub fn action_gbnf_for(offer: &Offer) -> String {
    let mut out = String::new();
    if offer.thought {
        out.push_str("root ::= \"{\" thought \"\\\"action\\\":\" action \"}\"\n");
        out.push_str(&format!(
            "thought ::= \"\\\"thought\\\":\\\"\" char{{0,{MAX_THOUGHT_CHARS}}} \"\\\",\"\n"
        ));
    } else {
        out.push_str("root ::= \"{\\\"action\\\":\" action \"}\"\n");
    }
    let names: Vec<String> = offer
        .actions()
        .map(|(a, _)| gbnf_rule_name(a.name))
        .collect();
    out.push_str(&format!("action ::= {}\n", names.join(" | ")));
    let mut elements = ElementRules::default();
    for (action, forms) in offer.actions() {
        let forms: Vec<String> = forms
            .iter()
            .map(|form| gbnf_form(form, &mut elements))
            .collect();
        let fields = match forms.as_slice() {
            [one] => one.clone(),
            several => format!(" ({} )", several.join(" |")),
        };
        out.push_str(&format!(
            "{} ::= \"\\\"{}\\\"\"{fields}\n",
            gbnf_rule_name(action.name),
            action.name
        ));
    }
    elements.write(&mut out);
    if offer.picture {
        out.push_str("fraction ::= \"0\" (\".\" [0-9]{1,4})? | \"1\" (\".\" \"0\"{1,4})?\n");
    }
    if offer.tools {
        out.push_str(concat!(
            "object ::= \"{\" ( string \":\" value ( \",\" string \":\" value )* )? \"}\"\n",
            "array ::= \"[\" ( value ( \",\" value )* )? \"]\"\n",
            "value ::= object | array | string | number | boolean | \"null\"\n",
            "number ::= \"-\"? (\"0\" | [1-9] [0-9]{0,15}) (\".\" [0-9]{1,15})?\n",
        ));
    }
    out.push_str(concat!(
        "boolean ::= \"true\" | \"false\"\n",
        "direction ::= \"\\\"up\\\"\" | \"\\\"down\\\"\" | \"\\\"left\\\"\" | \"\\\"right\\\"\"\n",
        "string ::= \"\\\"\" char* \"\\\"\"\n",
        "char ::= [^\"\\\\\\x7F\\x00-\\x1F] | \"\\\\\" ([\"\\\\/bfnrt] | \"u\" unit)\n",
        // A character as four hex digits, or as the two halves of a pair: half a pair is no
        // character.
        "unit ::= [0-9a-cA-CeEfF] hex{3} | [dD] ([0-7] hex{2} | [89abAB] hex{2} \"\\\\u\" [dD] [c-fC-F] hex{2})\n",
        "hex ::= [0-9a-fA-F]\n",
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
