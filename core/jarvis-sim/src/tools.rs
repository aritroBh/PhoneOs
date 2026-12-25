//! The simulated phone's tools: what the shell offers through Apple's frameworks and the
//! owner's Shortcuts, carried out on the state of the simulated apps.
//!
//! `tools/native.json` is a list of [`SimTool`]. Its `spec` is what the session is told about
//! the tool, word for word what the shell declares (JarvisKit's tests compare its own with
//! this file), so a scripted task or a local model meets the tools the phone has. The rest
//! says what a call does on the small phone; on the everyday phone [`crate::native`] does.
//!
//! Expressions and templates ([`crate::expr`]) see `args` (the call's arguments), and, with a
//! `find`, `count` (how many items match), `index` (the first one's position), `lines` (the
//! matches, each as `line` says, joined with `; `), then the state of the tool's `app`.

use jarvis_proto::{ToolCall, ToolResult, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::app::Effect;
use crate::expr::{eval, eval_bool, render_string, Env, ExprError};

/// Tools of the built-in phone as JSON text.
pub const TOOL_SOURCE: &str = include_str!("../tools/native.json");

/// One simulated tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimTool {
    /// The group it belongs to (`calendar`), as the owner switches it on in the app.
    pub group: String,
    /// What the session is told about it.
    pub spec: ToolSpec,
    /// Id of the simulated app whose state it reads and changes; none for a tool that only
    /// answers.
    #[serde(default)]
    pub app: Option<String>,
    /// The items of that app a call is about.
    #[serde(default)]
    pub find: Option<ToolFind>,
    /// Reasons to refuse a call: the first whose `when` is true answers, nothing changes.
    #[serde(default)]
    pub refuse: Vec<ToolRefusal>,
    /// What a call changes in the app.
    #[serde(default, rename = "do")]
    pub effects: Vec<Effect>,
    /// What it answers (template, read after `do`).
    pub output: String,
}

/// Which items of an app's state a call is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolFind {
    /// The list (expression).
    pub for_each: String,
    /// Name an item is bound to.
    pub item: String,
    /// Whether an item matches (expression).
    pub when: String,
    /// How a match reads in the answer (template).
    pub line: String,
}

/// One reason to refuse a call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolRefusal {
    /// When it applies (expression).
    pub when: String,
    /// What the call answers (template).
    pub error: String,
}

impl SimTool {
    /// Whether every expression of the tool parses.
    pub fn check(&self) -> Result<(), ExprError> {
        let finds = self.find.iter().flat_map(|f| [&f.for_each, &f.when]);
        for text in finds.chain(self.refuse.iter().map(|r| &r.when)) {
            eval(text, &Env::new())?;
        }
        Ok(())
    }

    /// What the templates of `call` see, given the app's `state`.
    pub(crate) fn scope(&self, call: &ToolCall, state: &Value) -> Value {
        let mut scope = json!({ "args": call.args });
        let Some(find) = &self.find else {
            return scope;
        };
        let env = Env::new().with(&scope).with(state);
        let items = match eval(&find.for_each, &env) {
            Ok(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        let mut lines: Vec<String> = Vec::new();
        let mut first = Value::Null;
        for (i, item) in items.into_iter().enumerate() {
            let own = json!({ find.item.as_str(): item, "index": i });
            let env = Env::new().with(&own).with(&scope).with(state);
            if eval_bool(&find.when, &env).unwrap_or(false) {
                if lines.is_empty() {
                    first = Value::from(i);
                }
                lines.push(render_string(&find.line, &env));
            }
        }
        if let Value::Object(m) = &mut scope {
            m.insert("count".to_owned(), Value::from(lines.len()));
            m.insert("index".to_owned(), first);
            m.insert("lines".to_owned(), Value::String(lines.join("; ")));
        }
        scope
    }

    /// Why `scope` is refused, if it is.
    pub(crate) fn refusal(&self, scope: &Value, state: &Value) -> Option<String> {
        let env = Env::new().with(scope).with(state);
        self.refuse
            .iter()
            .find(|r| eval_bool(&r.when, &env).unwrap_or(false))
            .map(|r| render_string(&r.error, &env))
    }
}

/// A failed call with the reason.
pub(crate) fn failed(error: String) -> ToolResult {
    ToolResult {
        ok: false,
        output: String::new(),
        error: Some(error),
        unanswered: false,
    }
}
