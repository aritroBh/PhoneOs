//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in the reading of a
//! model's reply: what is carried out as written, and what is refused because it is no answer,
//! no single answer, or not certain.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_agent::{parse_model_output, ParseError};
use jarvis_proto::Action;
use serde_json::json;

fn tap(element: u32) -> Action {
    Action::Tap { element }
}

fn ty(element: Option<u32>, text: &str, submit: bool) -> Action {
    Action::Type {
        element,
        text: text.into(),
        submit,
    }
}

fn read(reply: &str) -> Result<Action, ParseError> {
    parse_model_output(reply).map(|p| p.action)
}

/// The spelling of a name does not matter: marks around it, no mark inside it, a second key
/// that says the same.
#[test]
fn a_name_is_known_in_any_spelling() {
    for reply in [
        r#"{"_action_":"tap","-element":3}"#,
        r#"{"action":"tap","type":"tap","element":3}"#,
        r#"{"action":"tap","element":3,"id":"[3]"}"#,
        r#"{"action":"tap","index":3,"id":"[3]"}"#,
        r#"{"action":{"type":"tap","element":3}}"#,
        r#"{"action":{"name":"tap","element":3}}"#,
    ] {
        assert_eq!(read(reply), Ok(tap(3)), "{reply}");
    }
    let point = Action::TapPoint { x: 0.5, y: 0.25 };
    assert_eq!(read("tappoint(0.5, 0.25)"), Ok(point.clone()));
    assert_eq!(read(r#"{"action":"TAPPOINT","x":0.5,"y":0.25}"#), Ok(point));
    for name in ["gohome", "pressHome", "PRESSHOME", "home button"] {
        let reply = format!("{{\"action\":\"{name}\"}}");
        assert_eq!(read(&reply), Ok(Action::PressHome), "{name}");
    }
    // The word of a text to type is not the name of the action.
    let reply = r#"{"action":{"type":"type","element":4,"text":"home"}}"#;
    assert_eq!(read(reply), Ok(ty(Some(4), "home", false)));
}

/// `name` names the action only when it is one, and then it is no field; no other key does.
#[test]
fn only_an_actions_own_key_names_it() {
    let maps = Action::OpenApp { app: "Maps".into() };
    let reply = r#"{"name":"open_app","app_name":"Maps"}"#;
    assert_eq!(read(reply), Ok(maps));
    for reply in [
        r#"{"type":"button","element":3}"#,
        r#"{"type":5,"element":3}"#,
        r#"{"element":3,"hint":"tap"}"#,
        r#"{"name":"Send","element":3}"#,
    ] {
        assert_eq!(read(reply), Err(ParseError::MissingAction), "{reply}");
    }
    let unknown = |name: &str| Err(ParseError::UnknownAction(name.into()));
    assert_eq!(
        read(r#"{"action":"zoom","command":"spin"}"#),
        unknown("zoom")
    );
    assert_eq!(
        read(r#"{"action":5,"command":"spin"}"#),
        unknown("(not a string)")
    );
}

/// A thought is what the model wrote as its thought, not any other text of the reply.
#[test]
fn a_reply_without_a_thought_has_none() {
    let thought = |reply: &str| parse_model_output(reply).unwrap().thought;
    assert_eq!(thought(r#"{"action":"tap","element":3}"#), None);
    assert_eq!(thought(r#"{"thought":"  ","action":"look"}"#), None);
    let both = r#"{"thought":" ","thinking":"open it","action":"look"}"#;
    assert_eq!(thought(both).as_deref(), Some("open it"));
}

/// An object that is neither an action nor a thought ends the reading: the action behind it
/// may belong to it. A thought in an object of its own does not.
#[test]
fn an_object_that_is_no_action_ends_the_reading() {
    let then = |first: &str| read(&format!("{first}\n{{\"action\":\"tap\",\"element\":3}}"));
    assert_eq!(then(r#"{"thought":"open it"}"#), Ok(tap(3)));
    assert_eq!(
        then(r#"{"note":"open it"}"#),
        Err(ParseError::MissingAction)
    );
    let mixed = r#"{"thought":"open it","note":"wait"}"#;
    assert_eq!(then(mixed), Err(ParseError::MissingAction));
    // A word with brackets in a sentence is none either.
    assert_eq!(then("I could use type() here."), Ok(tap(3)));
}

/// An element in the reply stops an action that works on none; a number that is no element
/// does not, nor does element 0, which no screen has.
#[test]
fn a_number_is_not_always_an_element() {
    let done = |reply: &str| {
        let said = Ok(Action::Done {
            summary: "Sent".into(),
        });
        (read(reply) == said, read(reply))
    };
    for (reply, ends) in [
        (
            r#"{"action":"finish","summary":"Sent","confidence":5}"#,
            true,
        ),
        (r#"{"action":"finish","summary":"Sent","element":0}"#, true),
        (
            r#"{"action":"finish","summary":"Sent","element":"Send"}"#,
            true,
        ),
        (r#"{"action":"finish","summary":"Sent","element":5}"#, false),
    ] {
        let (is, got) = done(reply);
        assert_eq!(is, ends, "{reply}: {got:?}");
    }
    let problem = "must be an element number";
    let refused = Err(ParseError::InvalidField {
        action: "tap",
        field: "element",
        problem,
    });
    for element in ["\"+3\"", "\"3a\"", "\"\"", "-3", "2.5"] {
        let reply = format!("{{\"action\":\"tap\",\"element\":{element}}}");
        assert_eq!(read(&reply), refused, "{reply}");
    }
}

/// `submit` presses Return: only a clear yes does.
#[test]
fn return_is_pressed_only_for_a_clear_yes() {
    for (submit, pressed) in [
        ("true", Some(true)),
        ("1", Some(true)),
        ("\"yes\"", Some(true)),
        ("false", Some(false)),
        ("0", Some(false)),
        ("\"no\"", Some(false)),
        ("\"0\"", Some(false)),
        ("null", Some(false)),
        ("2", None),
        ("\"maybe\"", None),
    ] {
        let reply =
            format!("{{\"action\":\"type\",\"element\":4,\"text\":\"hi\",\"submit\":{submit}}}");
        let got = read(&reply);
        match pressed {
            Some(p) => assert_eq!(got, Ok(ty(Some(4), "hi", p)), "{reply}"),
            None => assert!(got.is_err(), "{reply}: {got:?}"),
        }
    }
    // The same in the short form, with and without an element.
    assert_eq!(read(r#"type("hi", true)"#), Ok(ty(None, "hi", true)));
    assert_eq!(read(r#"type(4, "hi", true)"#), Ok(ty(Some(4), "hi", true)));
    assert_eq!(read(r#"type("hi")"#), Ok(ty(None, "hi", false)));
    assert!(read(r#"type("Name", "hi", true)"#).is_err());
}

/// Small slips in the writing: a comma too many, spaces, a sign, a word stuck to a number,
/// a character outside the basic plane.
#[test]
fn small_slips_in_the_writing_do_not_matter() {
    for (reply, action) in [
        (r#"{,"action":"tap","element":3}"#, tap(3)),
        (r#"{"action":"tap",,"element":3}"#, tap(3)),
        ("tap(element = 3)", tap(3)),
        ("tap(element: 3 )", tap(3)),
        ("tap( 3 )", tap(3)),
        ("tap(,3)", tap(3)),
        (r#"type(4 , , "hi")"#, ty(Some(4), "hi", false)),
        ("{action: type, text: 17th}", ty(None, "17th", false)),
        ("{action: type, text: 5_000}", ty(None, "5_000", false)),
        (r#"{"action":"wait","ms":1e+3}"#, Action::Wait { ms: 1000 }),
        (
            r#"{"action":"wait","ms":2000e-1}"#,
            Action::Wait { ms: 200 },
        ),
        (
            r#"{"action":"type","text":"hi \ud83d\ude00!"}"#,
            ty(None, "hi \u{1F600}!", false),
        ),
        // Half of such a character is no character.
        (
            r#"{"action":"type","text":"hi \ud83d!"}"#,
            ty(None, "hi \u{FFFD}!", false),
        ),
    ] {
        assert_eq!(read(reply), Ok(action), "{reply}");
    }
    let call = |args: &str| {
        read(&format!(
            r#"{{"action":"call_tool","name":"t","args":{args}}}"#
        ))
    };
    let tool = |args| {
        Ok(Action::CallTool {
            name: "t".into(),
            args,
        })
    };
    assert_eq!(call(r#"{"a":[1,,2,]}"#), tool(json!({"a": [1, 2]})));
    assert_eq!(call(r#"{"a":[,1 , 2]}"#), tool(json!({"a": [1, 2]})));
}

/// One key with two values, however deep: JSON has no rule for which one counts.
#[test]
fn two_values_under_one_key_are_refused_at_any_depth() {
    let call = |args: &str| {
        read(&format!(
            r#"{{"action":"call_tool","name":"t","args":{args}}}"#
        ))
    };
    let refused = Err(ParseError::ConflictingField {
        action: "call_tool",
        field: "args",
    });
    assert_eq!(call(r#"{"list":[{"a":1,"a":2}]}"#), refused);
    assert_eq!(call(r#"{"x":{"list":[0,{"a":1,"a":2}]}}"#), refused);
    assert!(call(r#"{"list":[{"a":1,"a":1},{"a":2}]}"#).is_ok());
    // An object inside too many others is not read at all.
    let nested = |depth: usize| {
        let inner = r#"{"a":"#.repeat(depth) + "1" + &"}".repeat(depth);
        read(&format!(r#"{{"action":"tap","element":3,"x":{inner}}}"#))
    };
    assert_eq!(nested(5), Ok(tap(3)));
    assert_eq!(nested(100), Err(ParseError::Malformed));
}

/// The correction names the placeholder that was copied, whole.
#[test]
fn the_copied_placeholder_is_named() {
    let copied = |reply: &str, placeholder: &str| match read(reply) {
        Err(ParseError::Placeholder { placeholder: p, .. }) => assert_eq!(p, placeholder),
        got => panic!("{reply}: {got:?}"),
    };
    copied(r#"{"action":"type","element":4,"text":"<text>"}"#, "<text>");
    copied(
        r#"{"action":"open_app","app":" <app name> "}"#,
        "<app name>",
    );
    copied(
        r#"{"action":"call_tool","name":"clock","args":{"<param>":"x"}}"#,
        "<param>",
    );
}

/// An unfinished thought is not an answer, however far down it begins; the mark of one inside
/// a text is only text.
#[test]
fn an_action_inside_an_unfinished_thought_is_not_an_answer() {
    let act = r#"{"action":"tap","element":3}"#;
    for reply in [
        format!("<think>maybe {act}"),
        format!("Let me see.\n<think>maybe {act}"),
        format!("Let me see.\n  <think>\n{act}"),
    ] {
        assert_eq!(read(&reply), Err(ParseError::Truncated), "{reply}");
    }
    for text in ["a <think> b", "a<think>b"] {
        let reply = format!("```json\n{{\"action\":\"type\",\"text\":\"{text}\"}}\n```");
        assert_eq!(read(&reply), Ok(ty(None, text, false)), "{reply}");
    }
}

/// What stands around an answer decides whether it is one: a frame is fine, a sentence that
/// goes on is not, nor a line above that announces something else.
#[test]
fn an_answer_stands_alone() {
    let act = r#"{"action":"tap","element":3}"#;
    for (before, after, answers) in [
        ("- ", "", true),
        ("\u{2022} ", "", true),
        ("2. ", "", true),
        ("3) ", ".", true),
        ("Next action: ", "", true),
        ("The answer:\n", "", true),
        ("", " is what I would do if I were sure.", false),
        ("<maybe later> ", "", false),
        ("Row 3 has this:\n", "", false),
        ("Another example action:\n", "", false),
        ("12 ", "", false),
    ] {
        let reply = format!("{before}{act}{after}");
        let want = if answers {
            Ok(tap(3))
        } else {
            Err(ParseError::InSentence)
        };
        assert_eq!(read(&reply), want, "{reply}");
    }
    // Two in a row, and the line between them takes the first one back.
    let reply = format!("{act} was wrong, so now:\n{act}");
    assert_eq!(read(&reply), Err(ParseError::InSentence));
    // Cut off: a sentence behind it that stops, or the object, also without quotes.
    let reply = format!("{act} would only be right if");
    assert_eq!(read(&reply), Err(ParseError::Truncated));
    assert_eq!(
        read("Now: {action: type, text: hel"),
        Err(ParseError::Truncated)
    );
    assert_eq!(
        read("Now: {my_key: 1, action: ta"),
        Err(ParseError::Truncated)
    );
}
