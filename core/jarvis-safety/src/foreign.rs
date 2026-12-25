//! Which part of what an action sends, opens or runs is not from the owner's request (P42A-27,
//! FLO-2). One rule for every value a question shows: the text that is typed, the link that is
//! opened (a page, a message, a call), each argument of a tool and the name of a Shortcut. The
//! gate asks by it, and the question says which of them the request does not hold.

use jarvis_proto::{Action, CompactScreen, ParamKind, QuestionRow, ToolSpec, SHORTCUT_TOOL_PREFIX};

use crate::evaluate::{not_from_request, not_owner_note, opens_link_not_given};
use crate::shape::owner_words;

/// What of an action is not from the owner's request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Foreign {
    /// The text a `type` types.
    pub text: bool,
    /// The link that is opened: by `open_url`, or by a Return after text that is the owner's.
    pub link: bool,
    /// The arguments of a tool call, by their names.
    pub arguments: Vec<String>,
    /// The name of the Shortcut that is run.
    pub shortcut: bool,
}

impl Foreign {
    /// What of `action` on `screen` is not in one of the `owner`'s texts. `tool` and `tainted`
    /// as in [`crate::egress_owned_by`].
    pub fn of(
        action: &Action,
        screen: &CompactScreen,
        owner: &[&str],
        tool: Option<&ToolSpec>,
        tainted: bool,
    ) -> Foreign {
        let mut foreign = Foreign::sent(action, owner, tool, tainted);
        foreign.link = !foreign.text
            && !matches!(action, Action::CallTool { .. })
            && opens_link_not_given(action, screen, owner);
        foreign.shortcut = match action {
            Action::CallTool { name, .. } => name
                .strip_prefix(SHORTCUT_TOOL_PREFIX)
                .is_some_and(|shortcut| !owner.iter().any(|text| names(text, shortcut))),
            _ => false,
        };
        foreign
    }

    /// The text of `action` that leaves for the phone or a tool: what the typing gate (R1) asks
    /// about.
    pub(crate) fn sent(
        action: &Action,
        owner: &[&str],
        tool: Option<&ToolSpec>,
        tainted: bool,
    ) -> Foreign {
        match action {
            Action::Type { text, .. } => Foreign {
                text: !owner_words(text, owner),
                ..Foreign::default()
            },
            Action::CallTool { name, args } => {
                let tool = tool.filter(|t| t.name == *name);
                match args.as_object() {
                    Some(args) => Foreign {
                        arguments: foreign_arguments(args, owner, tool, tainted),
                        ..Foreign::default()
                    },
                    // No names to give: `check_call` lets no such call through.
                    None => {
                        let mut texts = Vec::new();
                        crate::classify::tool_texts(args, &mut texts);
                        Foreign {
                            text: texts.len() >= crate::classify::MAX_TOOL_STRINGS
                                || !texts.iter().all(|t| owner_words(t, owner)),
                            ..Foreign::default()
                        }
                    }
                }
            }
            _ => Foreign::default(),
        }
    }

    /// Whether text that is not the owner's is typed or handed to a tool.
    pub fn sends(&self) -> bool {
        self.text || !self.arguments.is_empty()
    }

    /// The remark after the action line: `. This text is not from your request`, of a tool
    /// `. Not from your request: calendar`. `None` for what the line itself says (a link, the
    /// name of a Shortcut).
    pub fn note(&self) -> Option<QuestionRow> {
        if self.text {
            Some(not_owner_note())
        } else if self.arguments.is_empty() {
            None
        } else {
            Some(not_from_request(&self.arguments))
        }
    }
}

/// The names of the arguments whose text is not the owner's. Past
/// [`crate::classify::MAX_TOOL_STRINGS`] texts nothing is read any more: that argument and
/// those after it are not the owner's either.
fn foreign_arguments(
    args: &serde_json::Map<String, serde_json::Value>,
    owner: &[&str],
    tool: Option<&ToolSpec>,
    tainted: bool,
) -> Vec<String> {
    let mut read = 0usize;
    args.iter()
        .filter(|(name, value)| !is_no_text(tool, name, value, tainted))
        .filter(|(_, value)| {
            // Sixteenth review (F7): numbers are model text too; top-level keys are the
            // declared parameter names (`check_call` rejects any other), nested keys ask.
            let mut texts = Vec::new();
            crate::classify::tool_texts(value, &mut texts);
            read = read.saturating_add(texts.len());
            read >= crate::classify::MAX_TOOL_STRINGS
                || !texts.iter().all(|t| owner_words(t, owner))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// Two kinds of argument are not text the model wrote ([`crate::egress_owned_by`]).
fn is_no_text(
    tool: Option<&ToolSpec>,
    name: &str,
    value: &serde_json::Value,
    tainted: bool,
) -> bool {
    let kind = tool
        .and_then(|t| t.params.iter().find(|p| p.name == name))
        .map(|p| &p.kind);
    match (kind, value.as_str()) {
        (Some(ParamKind::Choice(words)), Some(s)) => words.iter().any(|w| w == s),
        (Some(ParamKind::Date | ParamKind::DateTime | ParamKind::Duration), Some(s)) => {
            !tainted && time_shaped(s)
        }
        _ => false,
    }
}

/// Whether `s` has the one shape of a length of time (`HH:MM:SS`), of a day (`YYYY-MM-DD`) or
/// of a local time on a day (`YYYY-MM-DDTHH:MM`): digits and its fixed separators, nothing
/// else.
pub(crate) fn time_shaped(s: &str) -> bool {
    let shape: &[u8] = match s.len() {
        8 => b"dd:dd:dd",
        10 => b"dddd-dd-dd",
        16 => b"dddd-dd-ddTdd:dd",
        _ => return false,
    };
    s.bytes().zip(shape).all(|(b, want)| match want {
        b'd' => b.is_ascii_digit(),
        w => b == *w,
    })
}

/// Whether the owner's `text` names the Shortcut `name`: every word of it but an article stands
/// there, in whatever order and capitals ("turn the lights off" names `Lights Off`), or its
/// letters do in a row, however either puts the spaces (`goodnight`; a script written without
/// them). A name without letters has to stand there as it is.
fn names(text: &str, name: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let article = |w: &String| matches!(w.as_str(), "a" | "an" | "the");
    let (said, wanted) = (words(text), words(name));
    if wanted.is_empty() {
        let name = name.trim();
        return !name.is_empty() && text.contains(name);
    }
    if wanted.iter().any(|w| !article(w)) && wanted.iter().all(|w| article(w) || said.contains(w)) {
        return true;
    }
    let whole = wanted.concat();
    if whole.chars().any(crate::lang::is_unspaced) {
        return said.concat().contains(&whole);
    }
    // Whole words of the text in a row that spell it.
    (0..said.len()).any(|from| {
        let mut left = whole.as_str();
        for word in said.iter().skip(from) {
            match left.strip_prefix(word.as_str()) {
                Some("") => return true,
                Some(rest) => left = rest,
                None => return false,
            }
        }
        false
    })
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn a_shortcut_is_named_by_its_words() {
        for (text, name) in [
            ("Run Unlock the door", "Unlock the door"),
            ("please turn the lights off", "Lights Off"),
            ("unlock door", "Unlock the door"),
            ("LOG WATER, 250 ml", "Log water"),
            ("goodnight, Jarvis", "Good Night"),
            ("start my work-out", "Workout"),
            ("请开灯吧", "开灯"),
            ("run 🏠", "🏠"),
        ] {
            assert!(names(text, name), "{text}: {name}");
        }
        for (text, name) in [
            ("help me with this page", "Unlock the door"),
            ("unlock the car", "Unlock the door"),
            ("turn off the TV", "TV on"),
            ("write an offer", "Off"),
            ("run it", "🏠"),
            ("", "Lights Off"),
        ] {
            assert!(!names(text, name), "{text}: {name}");
        }
    }
}
