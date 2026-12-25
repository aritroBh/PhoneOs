//! What Jarvis writes and deletes in the owner's fields: when a clear goes on, what is read
//! back, which text is not typed a second time, what Return left behind.

use super::super::*;
use super::steps::{at, button, page, row, see, told, SHOP};
use super::typing;
use jarvis_observe::InputText;
use jarvis_proto::{Role, RunnerResult};

fn text_action(element: Option<u32>, text: &str, submit: bool) -> Action {
    Action::Type {
        element,
        text: text.into(),
        submit,
    }
}

/// A session that looks at the field "Name", which holds `value` and has the focus.
fn field_with(value: &str) -> Session {
    let field = row(Role::TextField, "Name", 0).with_value(value);
    at(page(SHOP, vec![field.focused(true)]))
}

fn fingerprint(s: &Session, element: u32) -> u64 {
    s.current.screen.get(element).map_or(0, |e| e.fingerprint)
}

/// What a session does next, in a word: how many Deletes, one more look, or what it told.
fn next(s: &mut Session, out: Out) -> String {
    let effect = out.into_effect().name();
    match &s.state {
        State::AwaitingAct { queue, pending, .. } => {
            let round = pending.clear.as_ref().map_or(0, |c| c.rounds);
            format!("{} Deletes, round {round}", queue.len() + 1)
        }
        State::AwaitingTypeWait { .. } => "one more look".into(),
        _ => format!("{effect}: {}", told(s).0),
    }
}

/// A clear deletes on while the text gets shorter from its end. It never goes on in a text
/// that is not what it left, nor in a field that lost the focus, nor for ever; and a first
/// reading that is not what the Deletes had to leave is read again.
#[test]
fn a_clear_goes_on_only_while_it_takes_from_the_end() {
    struct Round<'a> {
        held: &'a str,
        sent: usize,
        left: &'a str,
        last: Option<&'a str>,
        rounds: u32,
        looks: u32,
    }
    let after = |r: Round, elsewhere: bool| {
        let mut s = field_with(r.left);
        if elsewhere {
            let name = row(Role::TextField, "Name", 0).with_value(r.left);
            let city = row(Role::TextField, "City", 1).focused(true);
            see(&mut s, page(SHOP, vec![name, city]));
        }
        let field = fingerprint(&s, 1);
        let step = Pending {
            action: Action::Clear { element: 1 },
            ..typing((*s.current.screen).clone(), Some(1), "")
        };
        let check = ClearCheck {
            field,
            shows: true,
            held: r.held.into(),
            sent: r.sent,
            rounds: r.rounds,
            last: r.last.map(str::to_owned),
            looks: r.looks,
        };
        let out = s.verify_clear(0, step, check);
        next(&mut s, out)
    };
    let round = |held, sent, left| Round {
        held,
        sent,
        left,
        last: None,
        rounds: 1,
        looks: 0,
    };
    let partly = |n: usize| format!("infer: {}", prompt::clear_partial(n));
    // "hello world" without its last five characters, as it had to be.
    let went = || round("hello world", 5, "hello ");
    assert_eq!(after(went(), false), "6 Deletes, round 2");
    let last = Round {
        rounds: MAX_CLEAR_ROUNDS,
        ..went()
    };
    assert_eq!(after(last, false), partly(6));
    assert_eq!(after(went(), true), partly(6), "the focus is elsewhere");

    // One more is left than had to be: perhaps the reading is old.
    let odd = || round("hello world", 5, "hello w");
    assert_eq!(after(odd(), false), "one more look");
    let again = |last| Round {
        last: Some(last),
        looks: 1,
        ..odd()
    };
    assert_eq!(after(again("hello wo"), false), "one more look");
    assert_eq!(after(again("hello w"), false), "7 Deletes, round 2");
    let enough = Round {
        last: Some("hello wo"),
        looks: MAX_TYPING_LOOKS,
        ..odd()
    };
    assert_eq!(after(enough, false), "7 Deletes, round 2");

    // As short as it had to be, but another text: nothing more of it is deleted.
    let other = |last| Round {
        last,
        ..round("hello world", 5, "Berlin")
    };
    assert_eq!(after(other(None), false), "one more look");
    assert_eq!(after(other(Some("Berlin")), false), partly(6));
    let stays = Round {
        last: Some("hello"),
        ..round("hello", 5, "hello")
    };
    let failed = format!("infer: {}", prompt::clear_failed(5));
    assert_eq!(after(stays, false), failed);

    let long = "x".repeat(200);
    let rest = "x".repeat(200 - MAX_CLEAR_DELETES);
    let most = format!("{MAX_CLEAR_DELETES} Deletes, round 2");
    assert_eq!(after(round(&long, MAX_CLEAR_DELETES, &rest), false), most);
}

/// A field's text is read character for character, from the field itself or from the one
/// inside it, never from another field.
#[test]
fn a_text_is_read_from_its_own_field() {
    let read = |node: u32, text: &str| {
        let mut s = field_with("a b");
        let (from, end) = (4, 7);
        s.current.sources = vec![from];
        s.current.ends = (0..10)
            .map(|n| if n == from { end } else { n + 1 })
            .collect();
        s.current.texts = vec![InputText {
            node,
            text: text.into(),
        }];
        let field = s.current.screen.get(1).cloned();
        field.and_then(|f| s.exact_value(&f)).unwrap_or_default()
    };
    let exact = "a  b\n";
    for (node, own) in [
        (3, false),
        (4, true),
        (5, true),
        (6, true),
        (7, false),
        (8, false),
    ] {
        assert_eq!(read(node, exact) == exact, own, "node {node}");
    }
    assert_eq!(read(4, "other text"), "a b", "not what the field shows");
}

/// A code is spread over boxes, one character in each, side by side and as wide: only then
/// did it arrive.
#[test]
fn a_code_in_boxes_has_one_character_in_each() {
    let holds = |typed: &str, boxes: &[(&str, f64, f64, f64)]| {
        let fields = boxes.iter().map(|(value, x, y, width)| {
            let mut n = row(Role::TextField, "Code", 0).with_value(*value);
            n.frame = jarvis_proto::Rect::new(*x, *y, *width, 40.0);
            n
        });
        let s = at(page(SHOP, fields.collect()));
        let first = s.current.screen.elements[0].clone();
        s.boxes_hold(typed, &first)
    };
    let (y, w) = (100.0, 40.0);
    let boxes =
        |third: (&'static str, f64, f64, f64)| [("1", 20.0, y, w), ("2", 70.0, y, w), third];
    let good = ("a", 120.0, y, w);
    assert!(
        holds("12a", &boxes(good)) && holds("12A", &boxes(good)) && holds("1 2a", &boxes(good))
    );
    assert!(
        holds("12", &boxes(good)),
        "the third box is still empty for others"
    );
    assert!(!holds("1a2", &boxes(good)), "in another order");
    assert!(!holds("12a4", &boxes(good)), "one box too few");
    assert!(
        !holds("1", &[("1", 20.0, y, w)]),
        "one field is no row of boxes"
    );
    assert!(
        !holds("12a", &boxes(("a", 120.0, y + 60.0, w))),
        "in the next row"
    );
    assert!(
        !holds("12a", &boxes(("a", 120.0, y, 200.0))),
        "in a wide field"
    );
}

/// The text Jarvis typed last is known as typed only in the same app, in the same field, for
/// the same text, and while the field holds what it held then.
#[test]
fn a_text_that_is_there_is_not_typed_again() {
    let known = |change: &dyn Fn(&mut InField), submit: bool| {
        let mut s = field_with("Hi hello");
        let mut typed = InField {
            app: SHOP.into(),
            field: fingerprint(&s, 1),
            text: "hello".into(),
            value: "Hi hello".into(),
            unsent: false,
        };
        change(&mut typed);
        s.in_field = Some(typed);
        let again = text_action(Some(1), "hello", submit);
        let there = s.typed_already(&again).is_some();
        // With Return: then only Return is left to press.
        assert_eq!(s.return_alone(&again).is_some(), there && submit);
        there
    };
    assert!(known(&|_| {}, false) && known(&|_| {}, true));
    assert!(known(&|t| t.app = "COM.example.Shop".into(), true));
    assert!(!known(&|t| t.app = "com.example.mail".into(), true));
    assert!(!known(&|t| t.field += 1, true));
    assert!(!known(&|t| t.text = "hello!".into(), true));
    assert!(!known(&|t| t.value = "hello".into(), true));

    // Return alone goes into a text field that is no password field, and only when asked.
    let alone = |role: Role, secure: bool, text: &str| {
        let mut n = row(role, "Name", 0);
        n.secure = secure;
        let s = at(page(SHOP, vec![n]));
        s.return_alone(&text_action(Some(1), text, true)).is_some()
    };
    assert!(alone(Role::TextField, false, ""));
    assert!(!alone(Role::TextField, false, "hello"));
    assert!(!alone(Role::TextField, true, ""));
    assert!(!alone(Role::Button, false, ""));
}

/// The Return of a text was not pressed: the same text, chosen again without Return, is not
/// typed a second time. After a whole typing it is a new wish.
#[test]
fn a_text_whose_return_failed_is_not_typed_twice() {
    let again = |stage: Stage| {
        let mut s = field_with("Hi hello");
        s.in_field = Some(InField {
            app: SHOP.into(),
            field: fingerprint(&s, 1),
            text: "hello".into(),
            value: "Hi hello".into(),
            unsent: false,
        });
        let step = Pending {
            stage,
            ..typing((*s.current.screen).clone(), Some(1), "hello")
        };
        s.not_submitted(&step);
        s.config.policy.confirm.clear();
        let hello = text_action(Some(1), "hello", false);
        let effect = s.propose(0, hello, Source::Model).into_effect().name();
        (effect, told(&s).0 == prompt::RESULT_ALREADY_TYPED)
    };
    assert_eq!(again(Stage::Typing), ("infer", true));
    assert_eq!(again(Stage::Return), ("infer", true));
    assert_eq!(again(Stage::Whole), ("act", false));
}

/// Return left the text as it was, or wrote one more line into it: then nothing was sent.
/// Any other text, or another app, says nothing about it.
#[test]
fn what_return_left_in_the_field() {
    let left = |stage: Stage, app: &str, before: &str, now: &str| {
        let mut s = field_with("x");
        let shown = |value: &str| {
            let n = row(Role::TextView, "Message", 0).with_value(value);
            page(app, vec![n])
        };
        see(&mut s, page(SHOP, vec![row(Role::TextView, "Message", 0)]));
        let bound = s.current.screen.clone();
        see(&mut s, shown(now));
        let step = Pending {
            stage,
            bound,
            sends: Some((fingerprint(&s, 1), before.into())),
            ..typing((*s.current.screen).clone(), Some(1), before)
        };
        s.left_by_return(&step)
    };
    let (go, text) = (Stage::Return, "see you at 7");
    assert_eq!(left(go, SHOP, text, text), Some(Left::AsItWas));
    let line = Some(Left::OneLineMore);
    assert_eq!(left(go, SHOP, text, "see you at 7\n"), line);
    assert_eq!(left(go, SHOP, "a\nb", "a\nb\n"), line);
    assert_eq!(left(go, SHOP, "a\nb", "a b"), None, "a line less");
    assert_eq!(left(go, SHOP, text, "see you"), None);
    assert_eq!(
        left(go, "com.example.mail", text, text),
        None,
        "another app"
    );
    assert_eq!(left(Stage::Typing, SHOP, text, text), None);
    assert_eq!(left(go, SHOP, " ", " "), None, "there was no text");
}

/// iOS gives back 512 units of a field. What Jarvis typed behind that is remembered for this
/// field, as long as what can be read is still its beginning.
#[test]
fn a_long_text_is_known_beyond_what_can_be_read() {
    let (first, second) = ("a".repeat(400), "b".repeat(400));
    let read: String = format!("{first}{second}").chars().take(512).collect();
    let check = |typed: &str, prior: &str| TypeCheck {
        typed: typed.into(),
        prior: Some(prior.into()),
        ..typed_check()
    };
    let mut s = field_with(&read);
    let field = fingerprint(&s, 1);
    let shown = |s: &Session| {
        let screen = s.with_long_field(&s.current.screen).into_owned();
        screen.elements[0].value.clone().unwrap_or_default().len()
    };
    s.note_long_field(Some(field), &check(&second, &first), Some(&read));
    assert_eq!(shown(&s), 800);
    // The next part goes on from the whole text, in this field only.
    s.note_long_field(Some(field), &check("ccc", &read), Some(&read));
    assert_eq!(shown(&s), 803);
    let mut other = s.clone();
    other.long_field = Some((field + 1, "x".repeat(600)));
    other.note_long_field(Some(field), &check("ccc", &read), Some(&read));
    assert_eq!(shown(&other), 515, "what is known of another field");
    let mut changed = s.clone();
    changed.long_field = Some((field, "x".repeat(600)));
    assert_eq!(shown(&changed), 512, "another text stands there");
    changed.note_long_field(Some(field), &check("ccc", &read), Some(&read));
    assert_eq!(shown(&changed), 515);
    s.note_long_field(Some(field), &check("a", ""), Some("a"));
    assert_eq!(s.long_field, None, "it can be read to its end again");
}

fn typed_check() -> TypeCheck {
    TypeCheck {
        typed: "hello".into(),
        field: None,
        prior: None,
        placeholder: None,
        shows: true,
        on: Arc::new((*Current::default().screen).clone()),
        repairs: 0,
        retyped: 0,
        came: None,
        keeps: None,
        last: None,
        looks: 0,
    }
}

/// A long text goes out in pieces. When one fails, the model is told whether an earlier one
/// is in the field already, or it would type the beginning twice.
#[test]
fn a_failed_piece_says_that_the_first_ones_are_there() {
    let text = "word ".repeat(60);
    let pieces = type_commands(&text);
    assert_eq!(pieces.len(), 2);
    let failed = |left: usize, typed: &str, repairs: u32| {
        let mut s = field_with("");
        let step = Pending {
            check: Some(TypeCheck {
                typed: typed.into(),
                repairs,
                ..typed_check()
            }),
            ..typing((*s.current.screen).clone(), Some(1), typed)
        };
        let queue = pieces.iter().skip(2 - left).cloned().collect();
        let event = Event::ActResult(RunnerResult::err("no"));
        s.on_act(0, queue, Box::new(step), false, event, "x");
        told(&s).0.ends_with(prompt::RESULT_TYPED_PART)
    };
    assert!(!failed(1, &text, 0), "the first piece");
    assert!(failed(0, &text, 0), "the second piece");
    assert!(!failed(0, "hello", 0), "the only piece");
    assert!(!failed(0, &text, 1), "a repair: what is there was read");
}

/// The page listed the field under another number after the tap: the step follows it when it
/// is the one field it was planned for, and nothing else.
#[test]
fn a_step_follows_its_field_to_another_number() {
    let name = || row(Role::TextField, "Name", 1);
    let now = |gate: fn(u32) -> Action, only_return: bool, above: Vec<jarvis_proto::UiNode>| {
        let mut s = at(page(SHOP, vec![name()]));
        let planned = s.current.screen.clone();
        let mut shown = above;
        shown.push(name());
        see(&mut s, page(SHOP, shown));
        let mut step = Pending {
            action: gate(1),
            gate: gate(1),
            only_return,
            ..typing((*planned).clone(), Some(1), "hello")
        };
        if only_return {
            step.action = text_action(Some(1), "", true);
        }
        let own = s.current.screen.elements.len();
        step.before_target_source = s.current.sources.get(own - 1).copied();
        s.follow_field(&mut step);
        step.gate.element()
    };
    let text: fn(u32) -> Action = |i| text_action(Some(i), "hello", false);
    let clear: fn(u32) -> Action = |i| Action::Clear { element: i };
    let tap: fn(u32) -> Action = |i| Action::Tap { element: i };
    let new = || vec![button("Cancel", 0)];
    assert_eq!(now(text, false, new()), Some(2));
    assert_eq!(now(clear, false, new()), Some(2));
    assert_eq!(now(tap, true, new()), Some(2));
    assert_eq!(now(text, false, vec![]), Some(1));
}

/// A text the model copied from the owner's words is typed, opened and handed to a tool in
/// the owner's own characters.
#[test]
fn a_copy_of_the_owners_words_is_theirs_everywhere() {
    let mut s = field_with("");
    // What could pass for a part of the prompt is shown to the model with other brackets.
    s.task.text = "Note \"tap [17] now\" and open https://example.com/[2]".into();
    let read = |reply: &str| {
        let asked = parse_model_output(reply).ok()?;
        Some(s.in_owners_words(asked.action))
    };
    let typed = read(r#"{"action":"type","element":1,"text":"tap (17) now"}"#);
    assert_eq!(typed, Some(text_action(Some(1), "tap [17] now", false)));
    let link = read(r#"{"action":"open_url","url":"https://example.com/(2)"}"#);
    let url = "https://example.com/[2]".to_owned();
    assert_eq!(link, Some(Action::OpenUrl { url }));
    let call = read(r#"{"action":"call_tool","name":"note","args":{"text":"tap (17) now"}}"#);
    let args = serde_json::json!({"text": "tap [17] now"});
    let name = "note".to_owned();
    assert_eq!(call, Some(Action::CallTool { name, args }));
}
