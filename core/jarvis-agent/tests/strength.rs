//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in whole sessions:
//! where a question points, a phone that locks at a bad moment, what a "no" covers and what
//! it does not, Return on a screen that moved on.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{keyboard, node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    ConfirmRequest, ConfirmStage, Effect, Event, ImageRef, Key, ModelOutput, Observation, Outcome,
    OutcomeStatus, RiskCategory, Role, RunnerCommand, RunnerResult, Screen, SessionConfig,
    TaskSpec, TimedEvent, UiNode,
};

/// A session led step by step.
struct Talk {
    s: Session,
    now: u64,
}

impl Talk {
    fn new(config: SessionConfig, task: &str, memory: MemoryStore) -> Talk {
        Talk {
            s: Session::new(config, TaskSpec::new("t", task), memory),
            now: 1_000,
        }
    }

    fn step(&mut self, e: Event) -> Effect {
        self.now += 50;
        self.s.step(TimedEvent::new(self.now, e))
    }

    /// The phone shows this.
    fn sees(&mut self, s: &Screen) -> Effect {
        self.step(Event::Observed(Observation::new(s.clone())))
    }

    /// The phone is looked at while it is locked.
    fn sees_a_locked_phone(&mut self) -> Effect {
        self.step(Event::Observed(Observation {
            device_locked: true,
            ..Observation::new(home_screen())
        }))
    }

    /// The model answers.
    fn says(&mut self, reply: &str) -> Effect {
        self.step(Event::ModelOutput(ModelOutput { text: reply.into() }))
    }

    /// The phone did what it was told.
    fn done(&mut self) -> Effect {
        self.step(Event::ActResult(RunnerResult::ok()))
    }

    /// The first look and the model's first answer.
    fn begin(&mut self, s: &Screen, reply: &str) -> Effect {
        assert!(matches!(self.step(Event::Start), Effect::Observe { .. }));
        assert!(matches!(self.sees(s), Effect::Infer(_)));
        self.says(reply)
    }
}

/// The question put to the owner.
fn question(e: Effect) -> ConfirmRequest {
    match e {
        Effect::Confirm(q) => q,
        other => panic!("no question: {other:?}"),
    }
}

/// What the model is told.
fn told(e: Effect) -> String {
    match e {
        Effect::Infer(r) => r.user,
        other => panic!("the model is not asked: {other:?}"),
    }
}

fn finished(e: Effect) -> Outcome {
    match e {
        Effect::Finished(o) => o,
        other => panic!("not the end: {other:?}"),
    }
}

fn looks(e: &Effect) -> bool {
    matches!(e, Effect::Observe { .. })
}

fn presses_return(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Act(RunnerCommand::PressKey {
            key: Key::Return,
            ..
        })
    )
}

fn waits_for_the_owner_to_unlock(e: &Effect) -> bool {
    matches!(e, Effect::AwaitUnlock { .. })
}

fn tap(i: u32) -> String {
    format!(r#"{{"action":"tap","element":{i}}}"#)
}

/// The place of the first node with this label when the tree is read from the top.
fn place_in_tree(s: &Screen, label: &str) -> u32 {
    fn walk(n: &UiNode, label: &str, at: &mut u32) -> bool {
        if n.label.as_deref() == Some(label) {
            return true;
        }
        n.children.iter().any(|c| {
            *at += 1;
            walk(c, label, at)
        })
    }
    let mut at = 0;
    assert!(walk(&s.root, label, &mut at), "{label:?} is not there");
    at
}

fn app(bundle: &str, name: &str, kids: Vec<UiNode>, keyboard_up: bool) -> Screen {
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(kids);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label(name)
        .with_children(vec![window]);
    screen(bundle, name, root, keyboard_up)
}

/// A field with what it holds.
fn field(label: &str, y: f64, value: Option<&str>, focused: bool) -> UiNode {
    let mut f = UiNode::new(Role::TextField, rect(16.0, y, 361.0, 44.0))
        .with_label(label)
        .hittable(true)
        .focused(focused);
    if let Some(v) = value {
        f = f.with_value(v);
    }
    f
}

const CHAT: &str = "com.example.chat";

/// A chat with Alice; the message holds `value`.
fn chat_with(message: UiNode) -> Screen {
    let to = text("To: alice@example.com", rect(16.0, 80.0, 300.0, 40.0));
    app(CHAT, "Chat", vec![to, message, keyboard("send")], true)
}

fn chat(value: Option<&str>) -> Screen {
    chat_with(field("Message", 200.0, value, true))
}

/// The owner's task and the step that carries it out.
const TELL: &str = "Tell Alice I'm on my way";
const SEND: &str = r#"{"action":"type","element":2,"text":"On my way","submit":true}"#;

/// Up to the question about Return: the text is in the field.
fn typed(t: &mut Talk) -> ConfirmRequest {
    let e = t.begin(&chat(None), SEND);
    assert!(
        matches!(e, Effect::Act(RunnerCommand::TypeText { .. })),
        "{e:?}"
    );
    assert!(looks(&t.done()));
    question(t.sees(&chat(Some("On my way"))))
}

/// Up to Return being on its way to the phone.
fn return_sent(t: &mut Talk) {
    typed(t);
    assert!(looks(&t.step(Event::phone_decision(true))));
    let e = t.sees(&chat(Some("On my way")));
    assert!(presses_return(&e), "{e:?}");
}

// ---------------------------------------------------------------------------------------
// Where a question points.
// ---------------------------------------------------------------------------------------

/// The question's marker on the screen is the control that will be used: its number, its
/// node, its frame, and the point the finger goes to.
#[test]
fn a_question_points_at_the_control_that_will_be_used() {
    let shop = product_screen();
    let buy = index_of(&shop, "Buy now");
    let mut t = Talk::new(config(), "Buy the headphones", MemoryStore::new());
    let q = question(t.begin(&shop, &tap(buy)));
    assert_eq!(q.stage, ConfirmStage::Whole);
    let target = q.target.expect("a control");
    let frame = rect(16.0, 600.0, 361.0, 50.0);
    assert_eq!((target.element, target.frame), (Some(buy), Some(frame)));
    assert_eq!(target.node, Some(place_in_tree(&shop, "Buy now")));
    assert!(looks(&t.step(Event::phone_decision(true))));
    match t.sees(&shop) {
        Effect::Act(cmd) => assert_eq!(point_of(&cmd), target.point),
        other => panic!("{other:?}"),
    }
}

/// Return is pressed on the keyboard: its question shows the field, and no point.
#[test]
fn a_question_about_return_shows_the_field_and_no_point() {
    let mut t = Talk::new(config(), TELL, MemoryStore::new());
    let q = typed(&mut t);
    assert_eq!(q.stage, ConfirmStage::Return);
    let target = q.target.expect("the field");
    let node = place_in_tree(&chat(None), "Message");
    assert_eq!((target.element, target.node), (Some(2), Some(node)));
    assert_eq!(target.point, None);
}

// ---------------------------------------------------------------------------------------
// The phone locks.
// ---------------------------------------------------------------------------------------

/// Locked for the time the owner allows, the task ends, also when the phone is looked at
/// again and again meanwhile.
#[test]
fn a_phone_that_stays_locked_ends_the_task() {
    let c = config();
    let limit = c.policy.max_locked_wait_ms;
    let mut t = Talk::new(c, TELL, MemoryStore::new());
    assert!(looks(&t.step(Event::Start)));
    assert!(waits_for_the_owner_to_unlock(&t.sees_a_locked_phone()));
    let start = t.now;
    while t.now + 60_050 < start + limit {
        t.now += 60_000;
        assert!(waits_for_the_owner_to_unlock(&t.sees_a_locked_phone()));
    }
    t.now += 60_000;
    let o = finished(t.sees_a_locked_phone());
    assert_eq!(o.status, OutcomeStatus::Interrupted);
}

/// While the phone is locked only what is still owed may come late: the model's answer, if
/// the model was thinking; never the result of a tap that was not sent.
#[test]
fn a_result_nobody_waits_for_ends_the_task() {
    let mut t = Talk::new(config(), TELL, MemoryStore::new());
    assert!(looks(&t.step(Event::Start)));
    assert!(matches!(t.sees(&chat(None)), Effect::Infer(_)));
    assert!(waits_for_the_owner_to_unlock(&t.step(Event::DeviceLocked)));
    let o = finished(t.done());
    assert!(o.summary.starts_with("protocol error"), "{}", o.summary);
}

/// Return and the lock: refused by a locked phone it was not pressed, and the model is told
/// so; on its way when the phone locked, nobody knows.
#[test]
fn the_model_is_told_whether_return_was_pressed_before_the_lock() {
    let unlock = |t: &mut Talk| {
        assert!(looks(&t.step(Event::DeviceUnlocked)));
        told(t.sees(&chat(Some("On my way"))))
    };
    let mut t = Talk::new(config(), TELL, MemoryStore::new());
    return_sent(&mut t);
    let refused = t.step(Event::ActResult(RunnerResult::device_locked()));
    assert!(waits_for_the_owner_to_unlock(&refused));
    let user = unlock(&mut t);
    assert!(user.contains("so Return was not pressed"), "{user}");
    assert!(!user.contains("may or may not"), "{user}");

    let mut t = Talk::new(config(), TELL, MemoryStore::new());
    return_sent(&mut t);
    assert!(waits_for_the_owner_to_unlock(&t.step(Event::DeviceLocked)));
    let user = unlock(&mut t);
    assert!(user.contains("may or may not have happened"), "{user}");
    assert!(!user.contains("Return was not pressed"), "{user}");
}

/// A saved routine whose Return is being asked about when the phone locks asks again after
/// the unlock. It does not start the step over: the text is in the field already.
#[test]
fn a_saved_routine_does_not_type_its_text_twice_after_a_lock() {
    let phone = Phone::new(chat(None), |cmd, _| match cmd {
        RunnerCommand::TypeText { text, .. } => Transition::Go(chat(Some(text))),
        RunnerCommand::PressKey {
            key: Key::Return, ..
        } => Transition::Go(app(
            CHAT,
            "Chat",
            vec![text("Delivered", rect(16.0, 300.0, 300.0, 30.0))],
            false,
        )),
        _ => Transition::Stay,
    });
    let script = Script::model(&[SEND, r#"{"action":"done","summary":"sent"}"#]);
    let first = run(
        config(),
        TELL,
        MemoryStore::new(),
        phone,
        script.decisions(&[true]),
    );
    let mut t = Talk::new(config(), TELL, first.memory);
    assert!(looks(&t.step(Event::Start)));
    let e = t.sees(&chat(None));
    assert!(
        matches!(e, Effect::Act(RunnerCommand::TypeText { .. })),
        "the routine begins without the model: {e:?}"
    );
    assert!(looks(&t.done()));
    let there = chat(Some("On my way"));
    let q = question(t.sees(&there));
    assert!(waits_for_the_owner_to_unlock(&t.step(Event::DeviceLocked)));
    assert!(looks(&t.step(Event::DeviceUnlocked)));
    assert_eq!(question(t.sees(&there)), q);
    // The same when it locks after the "yes", before the look.
    assert!(looks(&t.step(Event::phone_decision(true))));
    assert!(waits_for_the_owner_to_unlock(&t.sees_a_locked_phone()));
    assert!(looks(&t.step(Event::DeviceUnlocked)));
    assert_eq!(question(t.sees(&there)), q);
}

// ---------------------------------------------------------------------------------------
// What a "no" covers.
// ---------------------------------------------------------------------------------------

const SAFARI: &str = "com.apple.mobilesafari";
const WAIT: &str = r#"{"action":"wait","ms":500}"#;

/// A page of this site, its address in the browser's own bar.
fn page(host: &str, kids: Vec<UiNode>) -> Screen {
    let web = UiNode::new(Role::WebView, rect(0.0, 100.0, 393.0, 650.0)).with_children(kids);
    let address = UiNode::new(Role::Button, rect(100.0, 800.0, 200.0, 30.0))
        .with_label("Address")
        .with_value(host)
        .with_identifier("TabBarItemTitle");
    app(SAFARI, "Safari", vec![web, address], false)
}

/// An article with a button to the next one.
fn article() -> Screen {
    let next = node(Role::Button, "Next", rect(16.0, 300.0, 361.0, 44.0));
    let title = text("Welcome", rect(16.0, 140.0, 361.0, 30.0));
    page("news.example", vec![title, next])
}

/// A message ready to be sent.
fn draft() -> Screen {
    let send = node(Role::Button, "Send", rect(300.0, 260.0, 77.0, 44.0));
    let kids = vec![
        text("To: alice@example.com", rect(16.0, 80.0, 300.0, 40.0)),
        field("Message", 200.0, Some("On my way"), false),
        send,
    ];
    app(CHAT, "Chat", kids, false)
}

/// Steps until the phone shows `s` while Jarvis waits.
fn wait_for(t: &mut Talk, s: &Screen) -> Effect {
    assert!(matches!(
        t.says(WAIT),
        Effect::Act(RunnerCommand::Wait { .. })
    ));
    assert!(looks(&t.done()));
    t.sees(s)
}

/// "What you read in Messages may not reach this page" is no "never send anything": a
/// message elsewhere is still asked about.
#[test]
fn a_no_to_passing_something_on_is_no_no_to_every_message() {
    let code = text("Your code is 482913.", rect(16.0, 140.0, 361.0, 40.0));
    let messages = app("com.apple.MobileSMS", "Messages", vec![code], false);
    let mut t = Talk::new(
        config(),
        "Read the news, then text Alice",
        MemoryStore::new(),
    );
    assert!(looks(&t.step(Event::Start)));
    assert!(matches!(t.sees(&messages), Effect::Infer(_)));
    told(wait_for(&mut t, &article()));
    let q = question(t.says(&tap(index_of(&article(), "Next"))));
    assert!(q.flow_only, "{}", q.summary);
    let user = told(t.step(Event::phone_decision(false)));
    assert!(user.contains("did not allow what you read"), "{user}");
    // The owner is asked what to do and opens the chat.
    let ask = r#"{"action":"ask_user","question":"What now?"}"#;
    assert!(matches!(t.says(ask), Effect::AskUser { .. }));
    let answer = Event::UserAnswer {
        text: "Send my message to Alice".into(),
    };
    assert!(looks(&t.step(answer)));
    told(t.sees(&draft()));
    let q = question(t.says(&tap(index_of(&draft(), "Send"))));
    assert_eq!(
        (q.category, q.flow_only),
        (RiskCategory::SendMessage, false)
    );
}

/// After a "no" to buying, a purchase in another app ends the task at once: the owner is
/// not first asked whether Jarvis may use that app. The end says what was declined.
#[test]
fn a_declined_purchase_is_not_asked_about_again_in_a_new_app() {
    let shop = product_screen();
    let mut other = product_screen();
    other.app_bundle_id = "com.example.acme".into();
    other.app_name = Some("Acme".into());
    let buy = tap(index_of(&shop, "Buy now"));
    let mut memory = MemoryStore::new();
    memory.approve_app("com.example.shop");
    let mut t = Talk::new(first_use_config(), "Buy headphones", memory);
    let q = question(t.begin(&shop, &buy));
    assert_eq!(q.category, RiskCategory::Purchase);
    told(t.step(Event::phone_decision(false)));
    told(wait_for(&mut t, &other));
    let o = finished(t.says(&buy));
    assert_eq!(o.status, OutcomeStatus::Blocked);
    assert_eq!(
        o.summary,
        "Blocked: the owner already declined a purchase action."
    );
}

// ---------------------------------------------------------------------------------------
// Return waits until the screen is the one it is for.
// ---------------------------------------------------------------------------------------

const HOME: &str = "com.apple.springboard";

/// The phone's own search with a text and its results.
fn search_in(bundle: &str, query: Option<&str>, results: &[&str]) -> Screen {
    let mut f = field("Search", 120.0, query, true);
    f.role = Role::SearchField;
    let mut kids = vec![f];
    for (y, r) in (0..).map(|k| 200.0 + 60.0 * f64::from(k)).zip(results) {
        kids.push(node(Role::Button, r, rect(16.0, y, 361.0, 50.0)));
    }
    kids.push(keyboard("go"));
    app(bundle, "Home", kids, true)
}

fn results(names: &[&str]) -> Screen {
    search_in(HOME, Some("weather"), names)
}

/// "Search for weather" typed, up to the first look at the results.
fn searched() -> Talk {
    let mut t = Talk::new(config(), "Search for weather", MemoryStore::new());
    let e = t.begin(
        &search_in(HOME, None, &[]),
        r#"{"action":"type","element":1,"text":"weather","submit":true}"#,
    );
    assert!(
        matches!(e, Effect::Act(RunnerCommand::TypeText { .. })),
        "{e:?}"
    );
    assert!(looks(&t.done()));
    t
}

/// Return opens the first result, whatever it is by then: the owner is asked about it only
/// when two looks in a row show the same results.
#[test]
fn return_waits_until_the_results_stand_still() {
    let mut t = searched();
    assert!(looks(&t.sees(&results(&["We"]))));
    assert!(looks(&t.sees(&results(&["Weather", "We"]))), "still coming");
    let q = question(t.sees(&results(&["Weather", "We"])));
    assert_eq!(q.stage, ConfirmStage::Return);

    // They never stand still.
    let mut t = searched();
    let names = ["a", "b", "c", "d", "e", "f"];
    let mut e = t.sees(&results(&["0"]));
    let mut seen = 1;
    while looks(&e) {
        e = t.sees(&results(&names[seen - 1..=seen]));
        seen += 1;
    }
    assert_eq!(seen, 4);
    let user = told(e);
    assert!(user.contains("the search results kept changing"), "{user}");

    // The other search of the phone came up with the same results.
    let mut t = searched();
    assert!(looks(&t.sees(&results(&["Weather"]))));
    let other = search_in("com.apple.Spotlight", Some("weather"), &["Weather"]);
    let user = told(t.sees(&other));
    assert!(user.contains("the screen changed before Return"), "{user}");
}

/// Typed into the message; the field Return would go to now is not that field any more.
#[test]
fn return_is_not_pressed_in_another_field() {
    let after_typing = |seen: Screen| {
        // Nothing asks here: a Return that is not held back would be pressed at once.
        let mut c = config();
        c.policy.confirm = Default::default();
        let mut t = Talk::new(c, TELL, MemoryStore::new());
        t.begin(&chat(None), SEND);
        assert!(looks(&t.done()));
        t.sees(&seen)
    };
    let there = after_typing(chat(Some("On my way")));
    assert!(presses_return(&there), "{there:?}");

    let search = |value, focused| {
        let to = text("New chat", rect(16.0, 80.0, 300.0, 40.0));
        let kids = vec![to, field("Name", 300.0, value, focused), keyboard("go")];
        app(CHAT, "Chat", kids, true)
    };
    let twin = {
        let mut s = chat(None);
        s.app_bundle_id = "com.example.other".into();
        s
    };
    let greyed = {
        let mut f = field("Message", 200.0, Some("On my way"), false);
        f.enabled = false;
        chat_with(f)
    };
    for (what, seen) in [
        (
            "a new page with a field ready to type in",
            search(None, true),
        ),
        (
            "another field that holds the same words",
            search(Some("On my way"), false),
        ),
        ("another app with the same field, empty", twin),
        ("the field is greyed out", greyed),
    ] {
        let user = told(after_typing(seen));
        assert!(user.contains("Return was not pressed"), "{what}: {user}");
    }
}

// ---------------------------------------------------------------------------------------
// What Jarvis does not touch and does not pass on.
// ---------------------------------------------------------------------------------------

/// Typing without naming a field goes to the one that is ready to type in. When that is the
/// password, the owner types it, whatever other field stands above it.
#[test]
fn a_password_is_left_to_the_owner_and_only_a_password() {
    let sign_in = |on_password: bool| {
        let mut password = field("Password", 200.0, None, on_password);
        password.role = Role::SecureTextField;
        password.secure = true;
        let name = field("User name", 300.0, None, !on_password);
        let note = field("Note", 100.0, None, false);
        app("com.example.acme", "Acme", vec![note, password, name], true)
    };
    let reply = r#"{"action":"type","text":"anna"}"#;
    let mut t = Talk::new(config(), "Sign in as anna", MemoryStore::new());
    let e = t.begin(&sign_in(false), reply);
    assert!(
        matches!(e, Effect::Act(RunnerCommand::TypeText { .. })),
        "{e:?}"
    );
    let mut t = Talk::new(config(), "Sign in as anna", MemoryStore::new());
    match t.begin(&sign_in(true), reply) {
        Effect::AskUser { question } => assert!(question.contains("password"), "{question}"),
        other => panic!("{other:?}"),
    }
}

/// The model asked for a picture of a shop; when it is taken, the owner has Jarvis open.
/// The model gets neither the picture nor what Jarvis shows.
#[test]
fn a_picture_of_jarvis_itself_does_not_reach_the_model() {
    let picture = |s: Screen| {
        Event::Observed(Observation {
            screenshot: Some(ImageRef {
                id: "shot".into(),
                width: 1179,
                height: 2556,
            }),
            ..Observation::new(s)
        })
    };
    let mut c = vision_config();
    c.agent_bundle_ids = vec!["dev.jarvis.app".into()];
    let secret = text("Your last task: pay rent", rect(16.0, 140.0, 361.0, 40.0));
    let own = app("dev.jarvis.app", "Jarvis", vec![secret], false);
    for (seen, reaches) in [(product_screen(), true), (own, false)] {
        let mut t = Talk::new(c.clone(), "Buy the headphones", MemoryStore::new());
        let e = t.begin(&product_screen(), r#"{"action":"look"}"#);
        assert_eq!(e, Effect::Observe { screenshot: true });
        match t.step(picture(seen)) {
            Effect::Infer(r) => {
                assert_eq!(r.image.is_some(), reaches);
                assert_eq!(!r.marks.is_empty(), reaches);
                assert!(!r.user.contains("pay rent"), "{}", r.user);
            }
            other => panic!("{other:?}"),
        }
    }
}

const NOTES: &str = "com.apple.mobilenotes";

fn menu_item(name: &str) -> UiNode {
    let role = Role::Other("MenuItem".into());
    node(role, name, rect(16.0, 200.0, 100.0, 40.0))
}

/// A note with the menu over its selected text, or without it.
fn note(menu: bool) -> Screen {
    let mut kids = vec![text("Milk, bread", rect(16.0, 140.0, 361.0, 40.0))];
    kids.extend(menu.then(|| menu_item("Copy")));
    app(NOTES, "Notes", kids, false)
}

/// A page of a shop with a list to fill in.
fn list_page(host: &str, value: Option<&str>) -> Screen {
    let list = field("Shopping list", 300.0, value, true);
    page(host, vec![menu_item("Paste"), list])
}

/// The owner said yes to "what was copied in Notes may go to shop.example". The saved
/// routine carries it there again without that part of the question, and asks for it when
/// the link leads to another site.
#[test]
fn a_saved_paste_is_for_the_place_it_was_learned_in() {
    let phone = |host: &'static str| {
        Phone::new(note(true), move |cmd, s| match cmd {
            RunnerCommand::OpenUrl { .. } => Transition::Go(list_page(host, None)),
            RunnerCommand::Tap { .. } if s.app_bundle_id == NOTES => Transition::Go(note(false)),
            RunnerCommand::Tap { .. } => Transition::Go(list_page(host, Some("Milk, bread"))),
            _ => Transition::Stay,
        })
    };
    let task = "Put my note on https://shop.example/list";
    let first = run(
        config(),
        task,
        MemoryStore::new(),
        phone("shop.example"),
        Script::model(&[
            &tap(index_of(&note(true), "Copy")),
            r#"{"action":"open_url","url":"https://shop.example/list"}"#,
            &tap(index_of(&list_page("shop.example", None), "Paste")),
            r#"{"action":"done","summary":"done"}"#,
        ])
        .decisions(&[true; 6]),
    );
    assert_eq!(first.outcome.status, OutcomeStatus::Success);
    let again = |host| {
        let script = Script::model(&[]).decisions(&[true; 6]);
        run(config(), task, first.memory.clone(), phone(host), script)
    };
    for (host, asks) in [("shop.example", false), ("other.example", true)] {
        let r = again(host);
        assert_eq!(r.outcome.status, OutcomeStatus::Success, "{host}");
        let last = &r.confirms.last().expect("a paste is always asked").summary;
        assert_eq!(last.contains("could be passed on"), asks, "{last}");
        assert!(last.contains(&format!("into {host}")), "{last}");
    }
}
