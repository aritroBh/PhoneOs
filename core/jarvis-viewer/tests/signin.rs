//! What the Live view (and through it a paired device) shows of a sign-in: that iOS offers to
//! fill something in and that a field is a secret one, never an account, a password or a code.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_proto as p;
use jarvis_viewer::{DeltaEncoder, Gesture, LiveView, ReducerConfig, Update, ViewerTimeline};

const BAR: p::Rect = p::Rect::new(0.0, 500.0, 393.0, 44.0);
const CODE: &str = "482913";

fn screen(children: Vec<N>, bar: Vec<N>) -> p::UiNode {
    let full = PHONE.to_rect();
    let keyboard = node(
        p::Role::Keyboard,
        None,
        rect(0.0, 544.0, PHONE.width, 243.0),
    );
    node(p::Role::Application, Some("Acme"), full)
        .children(vec![
            node(p::Role::Window, None, full).children(children),
            node(p::Role::Window, None, full).children(vec![
                node(p::Role::Other("Other".into()), None, BAR)
                    .identifier("SystemInputAssistantView")
                    .children(vec![node(
                        p::Role::Other("Other".into()),
                        Some("Typing Predictions"),
                        BAR,
                    )
                    .children(bar)]),
                keyboard,
            ]),
        ])
        .build()
}

fn field(label: &str, value: Option<&str>) -> N {
    let n = node(
        p::Role::TextField,
        Some(label),
        rect(16.0, 200.0, 361.0, 44.0),
    )
    .focused(true);
    match value {
        Some(v) => n.value(v),
        None => n,
    }
}

fn button(label: &str, x: f64) -> N {
    node(p::Role::Button, Some(label), rect(x, 500.0, 170.0, 44.0))
}

fn labels(run: &Run) -> Vec<String> {
    run.timeline()
        .current_screen()
        .unwrap()
        .elements
        .iter()
        .filter_map(|e| e.label.clone())
        .collect()
}

/// The bar above the keyboard holds the code itself, and account names: neither is shown, in
/// the picture or in the caption of the tap; that iOS offers them is.
#[test]
fn the_bar_above_the_keyboard_is_shown_by_what_it_fills_in() {
    let keyed = button("alex@example.com for acme.example", 200.0).children(vec![node(
        p::Role::Image,
        None,
        rect(210.0, 512.0, 13.0, 20.0),
    )
    .identifier("kb-autofill-key")]);
    let from = format!("From Messages {CODE}");
    let bar = vec![
        button(&from, 20.0).children(vec![node(
            p::Role::StaticText,
            Some(CODE),
            rect(30.0, 512.0, 80.0, 20.0),
        )]),
        keyed,
        node(
            p::Role::Other("Other".into()),
            Some("Lovelace"),
            rect(375.0, 500.0, 18.0, 44.0),
        ),
    ];
    let mut run = Run::new("task-1");
    run.observe(observed(screen(
        vec![field("Verification code", None)],
        bar,
    )));
    let shown = labels(&run);
    assert!(shown.contains(&"one-time code".to_owned()), "{shown:?}");
    assert!(shown.contains(&"saved password".to_owned()), "{shown:?}");
    assert!(shown.contains(&"Verification code".to_owned()), "{shown:?}");
    // The tap on the offered code, on its text.
    run.act(tap(60.0, 522.0));
    let t = run.timeline();
    let step = t.steps.last().unwrap();
    assert!(matches!(step.gesture, Gesture::Tap(_)));
    assert!(step.caption.contains("one-time code"), "{}", step.caption);
    let all = json(&t);
    for hidden in [CODE, "alex@example.com", "acme.example", "Lovelace"] {
        assert!(!all.contains(hidden), "{hidden}: {all}");
    }
}

/// A bar an app draws in its own page, and a bar the runner's text describes, are not iOS's:
/// nothing in them is called an offer, and their text is not shown either.
#[test]
fn a_drawn_bar_offers_nothing() {
    let drawn = node(p::Role::Other("Other".into()), None, BAR)
        .identifier("SystemInputAssistantView")
        .children(vec![button("alex@example.com, password", 20.0)]);
    let page =
        node(p::Role::WebView, None, rect(0.0, 100.0, PHONE.width, 600.0)).children(vec![drawn]);
    let mut run = Run::new("task-1");
    run.observe(observed(screen(vec![page], Vec::new())));
    let shown = labels(&run);
    assert!(
        !shown
            .iter()
            .any(|l| l.contains("saved") || l.contains("alex")),
        "{shown:?}"
    );
}

/// What a field holds is never shown, wherever the tree repeats it: in the field's own name
/// (Spotlight's field in the iOS 26 trees), or in a text drawn inside it (a page's text view).
#[test]
fn a_fields_content_is_not_shown_where_the_tree_repeats_it() {
    let inside =
        |label: &str, role: p::Role| node(role, Some(label), rect(20.0, 210.0, 90.0, 20.0));
    let f = node(
        p::Role::TextField,
        Some("alex@example.com"),
        rect(16.0, 200.0, 361.0, 44.0),
    )
    .value("alex@example.com")
    .placeholder("Email")
    .children(vec![
        inside("alex@example.com", p::Role::StaticText),
        inside("Clear text", p::Role::Button),
    ]);
    let mut run = Run::new("task-1");
    run.observe(observed(screen(vec![f], Vec::new())));
    let shown = labels(&run);
    assert!(shown.contains(&"Email".to_owned()), "{shown:?}");
    assert!(shown.contains(&"Clear text".to_owned()), "{shown:?}");
    assert!(!json(&run.timeline()).contains("alex@"));
}

/// Nor is a part of it: a "To:" field lists each recipient as a button, a note its links.
#[test]
fn a_part_of_what_a_field_holds_is_not_shown_either() {
    let inside =
        |label: &str, role: p::Role, x: f64| node(role, Some(label), rect(x, 210.0, 90.0, 20.0));
    let to = node(
        p::Role::TextField,
        Some("To:"),
        rect(16.0, 200.0, 361.0, 44.0),
    )
    .value("Kate Bell, Anna Haro")
    .children(vec![
        inside("Kate Bell", p::Role::Button, 20.0),
        inside("Anna Haro", p::Role::Link, 120.0),
        inside("Add Contact", p::Role::Button, 260.0),
    ]);
    let mut run = Run::new("task-1");
    run.observe(observed(screen(vec![to], Vec::new())));
    run.act(tap(60.0, 220.0));
    let shown = labels(&run);
    assert!(shown.contains(&"To:".to_owned()), "{shown:?}");
    assert!(shown.contains(&"Add Contact".to_owned()), "{shown:?}");
    let all = json(&run.timeline());
    assert!(!all.contains("Kate") && !all.contains("Anna"), "{all}");
}

/// A tap is named by the core's own list, which names a field by its label and a row by the
/// words in it: not by a label that only repeats what the field holds, and not by the words of a
/// bar an app or a page draws like the one above the keyboard.
#[test]
fn a_tap_does_not_name_what_a_field_holds_or_a_bar_offers() {
    let typed = "alex@example.com";
    let f = node(
        p::Role::TextField,
        Some(typed),
        rect(16.0, 200.0, 361.0, 44.0),
    )
    .value(typed)
    .placeholder("Email")
    .children(vec![node(
        p::Role::StaticText,
        Some(typed),
        rect(20.0, 210.0, 90.0, 20.0),
    )]);
    let from = format!("From Messages {CODE}");
    let drawn = node(p::Role::Other("Other".into()), None, BAR)
        .identifier("SystemInputAssistantView")
        .children(vec![button(&from, 20.0)]);
    let page =
        node(p::Role::WebView, None, rect(0.0, 100.0, PHONE.width, 440.0)).children(vec![f, drawn]);
    let full = PHONE.to_rect();
    let root = node(p::Role::Application, Some("Acme"), full)
        .children(vec![node(p::Role::Window, None, full).children(vec![page])])
        .build();
    let mut run = Run::new("task-1");
    run.observe(observed(root));
    run.act(tap(60.0, 222.0));
    run.act(tap(100.0, 522.0));
    let t = run.timeline();
    assert_eq!(t.steps.len(), 2);
    let all = json(&t);
    assert!(!all.contains(typed) && !all.contains(CODE), "{all}");
}

/// A field for a code is drawn as a secret one, whatever the app made it.
#[test]
fn a_field_for_a_code_is_a_secret_field() {
    for name in ["Verification code", "Password", "PIN"] {
        let mut run = Run::new("task-1");
        run.observe(observed(screen(vec![field(name, Some(CODE))], Vec::new())));
        let t = run.timeline();
        let s = t.current_screen().unwrap();
        let e = s
            .elements
            .iter()
            .find(|e| e.label.as_deref() == Some(name))
            .unwrap();
        assert!(e.secure, "{name}");
        assert_eq!(s.focused_input_secure, Some(true), "{name}");
        // The control a tap on it names, from the core's list, too.
        run.act(tap(100.0, 222.0));
        let t = run.timeline();
        assert!(t.steps[0].target.as_ref().unwrap().secure, "{name}");
        assert!(!json(&t).contains(CODE));
    }
}

/// While the task waits for its owner, the phone's own view says for what; the stream to a
/// watching device says only that it waits.
#[test]
fn a_watching_device_hears_that_the_owner_is_needed_not_for_what() {
    let mut live = LiveView::new(config(100, false));
    let mut encoder = DeltaEncoder::new();
    let mut sent = Vec::new();
    let effect = p::Effect::AwaitOwner {
        need: p::OwnerNeed::Identity,
        app: "com.example.acme".into(),
        place: "Acme".into(),
        reason: "Face ID or your passcode is needed in Acme.".into(),
        waited_ms: 0,
    };
    for u in [
        Update::Started {
            task_id: "task-1".into(),
        },
        Update::Effect { effect, number: 1 },
    ] {
        live.apply(u);
        sent.extend(encoder.feed(live.runs(), live.timeline()));
    }
    sent.extend(encoder.snapshot());
    assert!(live.timeline().activity.caption().contains("Face ID"));
    let sent = sent
        .iter()
        .map(|d| String::from_utf8_lossy(&d.encode()).into_owned())
        .collect::<String>();
    assert!(sent.contains("a step only you can do"), "{sent}");
    for hidden in ["Face", "passcode", "Acme"] {
        assert!(!sent.contains(hidden), "{hidden}: {sent}");
    }
}

/// A sheet that is the owner's is not drawn, whatever the runner reported of it.
#[test]
fn a_sheet_of_the_owners_is_not_drawn() {
    let (process, _) = jarvis_safety::SHEET_OWNERS[0];
    let full = PHONE.to_rect();
    let root = node(p::Role::Application, Some("alex@example.com"), full)
        .children(vec![node(p::Role::Window, None, full).children(vec![
            node(
                p::Role::Button,
                Some("Pay $4.99 with Visa 4242"),
                rect(20.0, 700.0, 350.0, 50.0),
            ),
        ])])
        .build();
    let mut run = Run::new("task-1");
    run.observe(observed_full(root, PHONE, false, None, process));
    let t = run.timeline();
    assert!(t.current_screen().unwrap().elements.is_empty());
    let all = json(&t);
    assert!(!all.contains("Visa") && !all.contains("alex"), "{all}");
}

// ---- what a watching device gets of a wait, of a sheet and of a denied app -------------------

/// The phone's view of a run with everything a device that watches from the start, or that
/// starts to watch after any of its updates, is sent of it.
struct Watched {
    live: LiveView,
    encoder: DeltaEncoder,
    number: u64,
    sent: String,
}

impl Watched {
    fn new(rules: p::Policy) -> Self {
        let mut w = Watched {
            live: LiveView::new(ReducerConfig {
                rules,
                ..config(100, true)
            }),
            encoder: DeltaEncoder::new(),
            number: 0,
            sent: String::new(),
        };
        w.apply(Update::Started {
            task_id: "task-1".into(),
        });
        w
    }

    fn apply(&mut self, u: Update) {
        self.live.apply(u);
        let mut deltas = self.encoder.feed(self.live.runs(), self.live.timeline());
        deltas.extend(self.encoder.snapshot());
        for d in deltas {
            self.sent += &String::from_utf8(d.encode()).unwrap();
            self.sent += &String::from_utf8(d.without_words().encode()).unwrap();
        }
    }

    /// What the core asks for, and its progress: whether it waits for the owner, or for an
    /// unlock.
    fn effect(&mut self, effect: p::Effect, owner: bool, unlock: bool) {
        self.number += 1;
        let number = self.number;
        self.apply(Update::Effect { effect, number });
        self.apply(Update::Progress(p::Progress {
            owner_need: owner.then_some(p::OwnerNeed::Password),
            waiting_for_unlock: unlock,
            ..p::Progress::default()
        }));
    }

    fn look(&mut self, of_the_wait: bool, event: p::Event) {
        let effect = p::Effect::Observe { screenshot: false };
        self.effect(effect.clone(), of_the_wait, false);
        self.apply(Update::EffectCompleted { effect, event });
    }

    fn wait_for_owner(&mut self, app: &str) {
        let effect = p::Effect::AwaitOwner {
            need: p::OwnerNeed::Password,
            app: app.into(),
            place: "Acme".into(),
            reason: "Please enter the password in Acme.".into(),
            waited_ms: 0,
        };
        self.effect(effect, true, false);
    }

    fn timeline(&self) -> &ViewerTimeline {
        self.live.timeline()
    }

    /// The labels on the phone's current screen.
    fn labels(&self) -> Vec<&str> {
        let screen = self.timeline().current_screen().unwrap();
        (screen.elements.iter())
            .filter_map(|e| e.label.as_deref())
            .collect()
    }

    /// What was sent since the last call.
    fn news(&mut self) -> String {
        std::mem::take(&mut self.sent)
    }
}

const ACME: &str = "com.example.acme";

fn acme(words: &str) -> p::Event {
    let form = screen(vec![button(words, 20.0)], Vec::new());
    observed_full(form, PHONE, false, Some("Acme"), ACME)
}

fn chatter() -> p::Event {
    let full = PHONE.to_rect();
    let line = node(
        p::Role::StaticText,
        Some("See you at the clinic at nine"),
        rect(16.0, 300.0, 361.0, 40.0),
    );
    let root = node(p::Role::Application, Some("Chatter"), full)
        .children(vec![line])
        .build();
    observed_full(root, PHONE, false, Some("Chatter"), "com.example.chat")
}

/// Everything a screen says of itself, in what a device is sent: words, names, ids, outlines.
fn assert_nothing_of_a_screen(sent: &str) {
    for told in [
        "clinic",
        "Chatter",
        "com.example",
        "Acme",
        "\"frame\"",
        "frame_key",
    ] {
        assert!(!sent.contains(told), "{told}: {sent}");
    }
}

/// While the task waits for its owner they may have any app open. Its screen is no part of the
/// view, as the session does not read it: no words, no name, no picture. A device gets nothing
/// of any look of the wait, of the app that waits neither, up to the look the wait ends with; a
/// lock in between is part of the wait. After it the view goes on for everybody.
/// Failed before: every look was drawn, and sent, whatever app it was of.
#[test]
fn what_the_owner_opens_during_a_wait_is_not_shown() {
    let mut w = Watched::new(p::Policy::default());
    w.look(false, acme("Sign in"));
    assert!(w.news().contains("Sign in"), "the scenario");

    w.wait_for_owner(ACME);
    assert_nothing_of_a_screen(&w.news());
    assert!(w.labels().contains(&"Sign in"), "the phone's own view");

    let empty = |w: &Watched| {
        let s = w.timeline().current_screen().unwrap();
        let unnamed = s.app_name.is_none() && s.bundle_id.is_empty();
        s.elements.is_empty() && unnamed && s.frame_key.is_none()
    };
    for _ in 0..3 {
        w.look(true, chatter());
        assert!(empty(&w));
        w.wait_for_owner(ACME);
    }
    // A command now would find nothing there to name.
    let mut looking = w.live.reducer().clone();
    looking.apply(Update::Effect {
        effect: p::Effect::Act(tap(100.0, 320.0)),
        number: 99,
    });
    assert_eq!(looking.steps().last().unwrap().target, None);

    // The phone locks and is unlocked with the chat in front: also when that look is the
    // answer to the wait for the unlock (a runner that cannot read the lock's state).
    let locked = p::Effect::AwaitUnlock {
        reason: "Unlock to continue".into(),
        waited_ms: 0,
    };
    w.effect(locked.clone(), false, true);
    w.apply(Update::EffectCompleted {
        effect: locked,
        event: chatter(),
    });
    assert!(empty(&w));
    w.look(true, chatter());
    assert!(empty(&w));

    // The app that waits is in front again, still waiting: the phone draws it, no device does.
    w.wait_for_owner(ACME);
    w.look(true, acme("Forgot password?"));
    assert!(w.labels().contains(&"Forgot password?"));
    w.wait_for_owner(ACME);
    // This look ends the wait.
    w.look(true, acme("Welcome back"));
    w.effect(infer(), false, false);
    assert!(w.labels().contains(&"Welcome back"));
    let sent = w.news();
    assert_nothing_of_a_screen(&sent);
    assert!(!sent.contains("Forgot") && !sent.contains("Welcome"));

    w.look(false, acme("Orders"));
    let sent = w.news();
    assert!(sent.contains("Orders") && sent.contains(ACME), "{sent}");
}

/// Without a progress that says so, the wait is not over: the look counts as one of it.
#[test]
fn a_wait_ends_only_when_the_core_says_so() {
    let mut w = Watched::new(p::Policy::default());
    w.wait_for_owner(ACME);
    w.news();
    let effect = p::Effect::Observe { screenshot: false };
    w.apply(Update::Effect {
        effect: effect.clone(),
        number: 9,
    });
    let event = chatter();
    w.apply(Update::EffectCompleted { effect, event });
    assert!(w.labels().is_empty());
    assert_nothing_of_a_screen(&w.news());
}

/// The id of the process that draws a sheet says what the owner is needed for, and the name of
/// an app they deny is as good as its screen. The phone's own view goes on naming both; a
/// device gets an empty screen. Failed before: it got the names with it.
#[test]
fn a_device_is_not_told_whose_empty_screen_it_is() {
    let mut rules = p::Policy::default();
    rules.denied_apps.push(ACME.to_owned());
    let bare = |process: &str, name: Option<&str>| {
        let root = node(p::Role::Application, name, PHONE.to_rect()).build();
        observed_full(root, PHONE, false, name, process)
    };
    let mut fronts = vec![(ACME, acme("Balance"))];
    for (process, _) in jarvis_safety::SHEET_OWNERS {
        fronts.push((process, bare(process, Some("Apple Pay"))));
    }
    for (id, event) in fronts {
        let mut w = Watched::new(rules.clone());
        w.look(false, event);
        let on_the_phone = w.timeline().current_screen().unwrap();
        assert_eq!(on_the_phone.bundle_id, id);
        assert!(on_the_phone.elements.is_empty());
        let sent = w.news();
        for told in [id, "Acme", "Apple Pay", "Balance", "\"frame\"", "frame_key"] {
            assert!(!sent.contains(told), "{id}, {told}: {sent}");
        }
        assert!(
            sent.contains("\"screen\""),
            "that there is a screen: {sent}"
        );
    }
}
