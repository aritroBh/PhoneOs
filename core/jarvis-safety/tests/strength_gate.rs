//! Lines of the gate and its small neighbours that no test noticed when they were broken
//! (docs/TEST-STRENGTH.md): what an approval holds on, what a denied app is called, what
//! stays refused on a screen Jarvis cannot trust, and where a drag may go.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{app_screen, button, el, field, label, screen};
use jarvis_proto::{
    Action, AppRule, CompactScreen, Direction, Element, Point, Policy, RiskCategory, Role, Size,
    TrustLevel, PASSWORDS_BUNDLE_ID, WALLET_BUNDLE_ID,
};
use jarvis_safety::gestures::{
    drag_gesture, gesture, safe_area, shortened, Gesture, GestureError, GestureKind,
};
use jarvis_safety::{
    app_level, approval_context, check_app, denied_app_names, first_use_question, gate_on,
    gate_owned, search_names_denied_app, touches_screen, Budget, FirstUse, Foreign, Gate,
};

fn tap(element: u32) -> Action {
    Action::Tap { element }
}

fn type_here(text: &str) -> Action {
    Action::Type {
        element: None,
        text: text.into(),
        submit: false,
    }
}

// --- What an approval holds on ---------------------------------------------------------

/// A shop's checkout: what the owner sees when Jarvis asks about "Next" (element 3).
fn checkout() -> CompactScreen {
    app_screen(vec![
        label(1, "Total $20.00"),
        field(2, Role::TextField, "Coupon"),
        button(3, "Next"),
    ])
}

/// A yes to "Next" is for the screen as it was. Each case changes one thing only.
#[test]
fn an_approval_ends_when_any_one_thing_changes() {
    let mut asked_on = checkout();
    asked_on.cues.return_key = Some("return".into());
    let yes = approval_context(&tap(3), &asked_on);
    assert!(yes.holds_on(&tap(3), &asked_on));

    let mut return_sends = asked_on.clone();
    return_sends.cues.return_key = Some("send".into());
    let mut other_app = asked_on.clone();
    other_app.app_bundle_id = "com.other.shop".into();
    let mut one_more = asked_on.clone();
    one_more
        .elements
        .push(label(4, "Subscribe to our newsletter"));
    for (what, now) in [
        ("the Return key now sends", &return_sends),
        ("another app shows the same screen", &other_app),
        ("one more line at the end", &one_more),
    ] {
        assert!(!yes.holds_on(&tap(3), now), "{what}");
        assert!(!yes.differences(&tap(3), now).is_empty(), "{what}");
    }
}

/// REAL-5: the same words in other letters are the same words, but for the control's own and
/// for what a text field holds; and nothing else may differ along with them.
#[test]
fn letter_case_ends_an_approval_in_the_controls_own_words_and_in_fields_only() {
    let mut asked_on = checkout();
    asked_on.elements[0].value = Some("Paid Later".into());
    asked_on.elements[1].value = Some("Summer20".into());
    asked_on.elements[1].placeholder = Some("Code".into());
    let yes = approval_context(&tap(3), &asked_on);
    let now = |change: &dyn Fn(&mut CompactScreen)| {
        let mut s = asked_on.clone();
        change(&mut s);
        s
    };
    let small = now(&|s| {
        s.elements[0].label = "total $20.00".into();
        s.elements[0].value = Some("paid later".into());
        s.elements[1].label = "COUPON".into();
        s.elements[1].placeholder = Some("code".into());
    });
    assert!(yes.holds_in_any_case(&tap(3), &asked_on));
    assert!(yes.holds_in_any_case(&tap(3), &small));
    // The exact check still sees it, and it is not named as what changed.
    assert!(!yes.holds_on(&tap(3), &small));
    assert_eq!(yes.change_note(&tap(3), &small), None);
    // Nor is it when something else did change.
    let mut paid = small.clone();
    paid.elements[1].value = Some("Summer50".into());
    assert_eq!(
        yes.change_note(&tap(3), &paid).as_deref(),
        yes.change_note(&tap(3), &now(&|s| s.elements[1] = paid.elements[1].clone()))
            .as_deref()
    );
    for (what, now) in [
        (
            "its own words",
            now(&|s| s.elements[2].label = "NEXT".into()),
        ),
        (
            "what a field holds",
            now(&|s| s.elements[1].value = Some("SUMMER20".into())),
        ),
        (
            "another amount",
            now(&|s| s.elements[0].label = "total $21.00".into()),
        ),
        ("another state", now(&|s| s.elements[0].selected = true)),
        (
            "another app",
            now(&|s| s.app_bundle_id = "com.other.shop".into()),
        ),
        (
            "another Return key",
            now(&|s| s.cues.return_key = Some("send".into())),
        ),
        ("one line less", now(&|s| s.elements.truncate(2))),
        ("one line more", now(&|s| s.elements.push(label(4, "Sale")))),
    ] {
        assert!(!yes.holds_in_any_case(&tap(3), &now), "{what}");
    }
}

/// "Type my address" was approved for the field that had the cursor. When the cursor moves
/// to another field, everything listed is still the same and the yes no longer fits.
#[test]
fn an_approval_to_type_does_not_follow_the_cursor() {
    let fields = |cursor: u32| {
        let mut elements = vec![
            el(1, Role::TextField, "Delivery address"),
            el(2, Role::TextField, "Public review"),
        ];
        for e in &mut elements {
            e.focused = e.index == cursor;
        }
        let mut s = app_screen(elements);
        s.keyboard_visible = true;
        s
    };
    let typing = type_here("12 Main Street");
    let yes = approval_context(&typing, &fields(1));
    assert!(yes.holds_on(&typing, &fields(1)));
    assert!(!yes.holds_on(&typing, &fields(2)));
    assert_eq!(yes.differences(&typing, &fields(2)), ["target"]);
    assert_eq!(
        yes.change_note(&typing, &fields(2)).as_deref(),
        Some("the approved control is no longer where it was")
    );
}

/// The note that says why an approval is gone. It quotes an amount, never other typed text.
#[test]
fn the_note_about_a_change_names_the_change_and_keeps_typed_text_out() {
    let with = |change: &dyn Fn(&mut Vec<Element>)| {
        let mut s = app_screen(vec![
            el(1, Role::TextField, "Amount"),
            el(2, Role::TextField, "Message"),
            el(3, Role::Switch, "Gift wrap"),
            button(4, "Next"),
        ]);
        s.elements[0].value = Some("$20.00".into());
        change(&mut s.elements);
        s
    };
    let yes = approval_context(&tap(4), &with(&|_| {}));
    let note = |change: &dyn Fn(&mut Vec<Element>)| {
        yes.change_note(&tap(4), &with(change))
            .expect("a change is named")
    };
    assert_eq!(yes.change_note(&tap(4), &with(&|_| {})), None);
    assert_eq!(
        note(&|e| e[0].value = Some("$200.00".into())),
        "the text field \"Amount $20.00\" is now \"Amount $200.00\""
    );
    assert_eq!(
        note(&|e| e[0].value = Some(" ".into())),
        "the text field \"Amount $20.00\" is now \"Amount\""
    );
    assert_eq!(
        note(&|e| e[1].value = Some("my diagnosis".into())),
        "the text field \"Message\" is now \"Message (filled)\""
    );
    assert_eq!(
        note(&|e| e[1].value = Some("  ".into())),
        "the text field \"Message\" changed"
    );
    assert_eq!(
        note(&|e| e[2].selected = true),
        "the switch \"Gift wrap\" is now selected"
    );
    assert_eq!(
        note(&|e| e[3].enabled = false),
        "the button \"Next\" is now disabled"
    );
}

/// A password is never part of the record, whether the field says so by its role or by its
/// flag: neither what was typed nor that it changed.
#[test]
fn an_approval_never_keeps_a_password() {
    let sign_in = |role: Role, secure: bool, value: &str| {
        let mut e = el(1, role, "Password");
        e.secure = secure;
        e.value = Some(value.into());
        app_screen(vec![e, button(2, "Continue")])
    };
    for (role, secure) in [(Role::SecureTextField, false), (Role::TextField, true)] {
        let yes = approval_context(&tap(2), &sign_in(role.clone(), secure, "hunter2"));
        let now = sign_in(role.clone(), secure, "correct horse");
        assert!(yes.holds_on(&tap(2), &now), "{role:?} {secure}");
        assert_eq!(yes.change_note(&tap(2), &now), None, "{role:?} {secure}");
    }
}

// --- Which apps are denied -------------------------------------------------------------

/// A bank's bundle id can end in words that name no app. The bank is still refused by its
/// name, and nothing else is refused for being called an "app".
#[test]
fn a_denied_bank_is_refused_by_name_whatever_its_id_ends_in() {
    let policy = Policy {
        denied_apps: vec!["com.examplebank.app.mobile".into()],
        ..Policy::default()
    };
    assert!(check_app(&policy, "ExampleBank").is_denied());
    assert!(!check_app(&policy, "the Weather app").is_denied());
}

/// The owner denies Wallet and allows Passwords, or the other way round. Searching for one
/// is refused, for the other it is not.
#[test]
fn denying_wallet_does_not_deny_passwords() {
    let deny = |id: &str| Policy {
        denied_apps: vec![id.to_owned()],
        ..Policy::default()
    };
    let refused =
        |policy: &Policy, text: &str| search_names_denied_app(policy, &[], text).is_some();

    let no_wallet = deny(WALLET_BUNDLE_ID);
    assert!(refused(&no_wallet, "Apple Wallet") && refused(&no_wallet, "Passbook"));
    assert!(!refused(&no_wallet, "Passwords") && !refused(&no_wallet, "Apple Passwords"));

    let no_passwords = deny(PASSWORDS_BUNDLE_ID);
    assert!(refused(&no_passwords, "Apple Passwords") && refused(&no_passwords, "Passwords"));
    assert!(!refused(&no_passwords, "Wallet") && !refused(&no_passwords, "Apple Wallet"));
    assert_eq!(
        denied_app_names(&no_passwords, &[]),
        ["applepasswords", "passwords"]
    );
}

/// Two rules for the same app: the first one counts, so a rule added later cannot open an
/// app the owner denied.
#[test]
fn the_first_of_two_rules_for_one_app_counts() {
    let policy = Policy {
        app_rules: vec![
            AppRule::new("com.example.shop", TrustLevel::Denied),
            AppRule::new("com.example.shop", TrustLevel::Trusted),
        ],
        ..Policy::default()
    };
    assert_eq!(app_level(&policy, "com.example.shop"), TrustLevel::Denied);
}

// --- What stays refused, whatever else asks --------------------------------------------

/// A screen that Jarvis could not read for certain makes every change ask. It never turns
/// a refusal into a question: not for a denied app, not for a denied category.
#[test]
fn a_doubtful_screen_asks_and_a_refusal_stays_a_refusal() {
    let policy = Policy {
        confirm: vec![],
        deny_categories: vec![RiskCategory::Payment],
        ..Policy::default()
    };
    let s = app_screen(vec![button(1, "Open"), button(2, "Pay $20")]);
    let reads = Action::Scroll {
        direction: Direction::Down,
        element: None,
    };
    let owned = |category, level, action: &Action, doubtful| {
        gate_owned(&policy, category, level, action, &s, doubtful, false, false)
    };
    let on = |category, level, action: &Action, doubtful| {
        gate_on(&policy, category, level, action, &s, doubtful)
    };
    use RiskCategory::{None as Harmless, Payment};
    use TrustLevel::{Denied, Guarded, Trusted};
    for doubtful in [false, true] {
        assert_eq!(owned(Payment, Guarded, &tap(2), doubtful), Gate::Deny);
        assert_eq!(owned(Harmless, Denied, &tap(1), doubtful), Gate::Deny);
        assert_eq!(on(Payment, Guarded, &tap(2), doubtful), Gate::Deny);
        assert_eq!(on(Harmless, Denied, &tap(1), doubtful), Gate::Deny);
        // Scrolling down to read changes nothing.
        assert_eq!(on(Harmless, Trusted, &reads, doubtful), Gate::Allow);
    }
    // Even in a trusted app, with every question switched off.
    assert_eq!(owned(Harmless, Trusted, &tap(1), true), Gate::Confirm);
    assert_eq!(on(Harmless, Trusted, &tap(1), true), Gate::Confirm);
    assert_eq!(owned(Harmless, Trusted, &tap(1), false), Gate::Allow);
    assert_eq!(on(Harmless, Trusted, &tap(1), false), Gate::Allow);
}

/// Only an action that reaches the page in front needs a fresh look at that page before it
/// runs. "Go to the home screen" with an old plan does not.
#[test]
fn only_actions_that_reach_the_page_need_a_fresh_look() {
    let reaches = [
        tap(1),
        Action::LongPress {
            element: 1,
            duration_ms: 500,
        },
        Action::TapPoint { x: 0.5, y: 0.5 },
        Action::Swipe {
            direction: Direction::Left,
            element: None,
        },
        Action::Scroll {
            direction: Direction::Down,
            element: None,
        },
        type_here("hello"),
        Action::Clear { element: 1 },
    ];
    let does_not = [
        Action::PressHome,
        Action::OpenApp {
            app: "Notes".into(),
        },
        Action::OpenUrl {
            url: "https://example.com".into(),
        },
        Action::CallTool {
            name: "set_timer".into(),
            args: serde_json::json!({"minutes": 5}),
        },
        Action::Wait { ms: 100 },
        Action::AskUser {
            question: "Which one?".into(),
        },
        Action::Look,
        Action::Done {
            summary: "Done.".into(),
        },
        Action::Fail {
            reason: "No such button.".into(),
        },
    ];
    for a in &reaches {
        assert!(touches_screen(a), "{}", a.name());
    }
    for a in &does_not {
        assert!(!touches_screen(a), "{}", a.name());
    }
}

/// What the budget tells the owner and the model about a task: 7 of 10 steps left after 3,
/// two of them worked.
#[test]
fn the_budget_counts_what_happened() {
    let policy = Policy {
        max_steps: 10,
        ..Policy::default()
    };
    let mut b = Budget::new(&policy, 0);
    for _ in 0..3 {
        b.record_step(0);
    }
    b.record_success();
    b.record_success();
    b.record_failure();
    assert_eq!((b.steps(), b.remaining_steps()), (3, 7));
    assert_eq!((b.successes(), b.failures()), (2, 1));
}

// --- Where a drag may go ---------------------------------------------------------------

const PHONE: Size = Size::new(393.0, 852.0);

/// With the keyboard up, a scroll without an element stays on the page above it: a drag
/// that starts on a key could type.
#[test]
fn a_scroll_stays_above_an_open_keyboard() {
    let mut chat = app_screen(vec![field(1, Role::TextField, "Message")]);
    chat.size = PHONE;
    for direction in [Direction::Up, Direction::Down] {
        for kind in [GestureKind::Scroll, GestureKind::Swipe] {
            let g = drag_gesture(kind, direction, None, &chat).unwrap();
            let keyboard_top = PHONE.height / 2.0;
            assert!(
                g.from.y < keyboard_top && g.to.y < keyboard_top,
                "{kind:?} {direction:?}: {g:?}"
            );
        }
    }
}

/// No drag on a screen whose size is not a real one.
#[test]
fn a_screen_without_a_real_size_gets_no_drag() {
    for (w, h) in [
        (393.0, f64::INFINITY),
        (f64::INFINITY, 852.0),
        (393.0, f64::NAN),
        (0.0, 852.0),
        (393.0, 0.0),
    ] {
        let size = Size::new(w, h);
        assert_eq!(safe_area(size), None, "{w} x {h}");
        assert_eq!(
            gesture(GestureKind::Scroll, Direction::Down, None, size),
            Err(GestureError::BadScreen),
            "{w} x {h}"
        );
    }
}

/// A drag that is cut to a safe length starts where it started and goes the same way. One
/// that is short enough stays as it is: it is never made longer or turned round.
#[test]
fn a_shortened_drag_keeps_its_start_and_its_way() {
    let drag = |from: (f64, f64), to: (f64, f64)| Gesture {
        from: Point::new(from.0, from.1),
        to: Point::new(to.0, to.1),
        duration_ms: 200,
    };
    assert_eq!(
        shortened(drag((100.0, 600.0), (100.0, 200.0)), 100.0),
        drag((100.0, 600.0), (100.0, 500.0))
    );
    assert_eq!(
        shortened(drag((300.0, 600.0), (0.0, 200.0)), 250.0),
        drag((300.0, 600.0), (150.0, 400.0))
    );
    let short = drag((300.0, 600.0), (200.0, 600.0));
    for limit in [1000.0, 100.0, -5.0, f64::NAN, f64::INFINITY] {
        assert_eq!(shortened(short, limit), short, "limit {limit}");
    }
}

/// The home screen keeps its own rule: an icon's badge may change, its name may not.
#[test]
fn on_the_home_screen_only_a_badge_may_change() {
    let icon = |i, text: &str| el(i, Role::Other("Icon".into()), text);
    let home = |mail: &str, notes: &str| {
        screen(
            "com.apple.springboard",
            "Home Screen",
            vec![icon(1, mail), icon(2, notes)],
        )
    };
    let yes = approval_context(&tap(2), &home("Mail, 3 unread", "Notes"));
    assert!(yes.holds_on(&tap(2), &home("Mail, 4 unread", "Notes")));
    assert!(!yes.holds_on(&tap(2), &home("Maps, 3 unread", "Notes")));
    assert!(!yes.holds_on(&tap(2), &home("Mail, 3 unread", "Notes, 1 new")));
}

// --- Before the first use --------------------------------------------------------------

/// The question about a link whose site Jarvis cannot read shows the link itself.
#[test]
fn an_unreadable_link_is_shown_before_it_is_opened() {
    let open = Action::OpenUrl {
        url: "https://printer/setup".into(),
    };
    let asked =
        first_use_question(&open, &FirstUse::UnreadableSite, None, &Foreign::default()).summary;
    assert_eq!(
        asked,
        "Let Jarvis open \"https://printer/setup\"? It cannot read which site this is."
    );
}
