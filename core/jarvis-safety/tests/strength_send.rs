//! Lines of the rules about sending, money and alerts that no test noticed when they were
//! broken (docs/TEST-STRENGTH.md). Under the default policy everything that sends asks, so
//! a lost reason to ask does not show. These tests ask an owner who has switched off the
//! questions about sending: what is plainly a message then runs, what may be more still
//! asks.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod strength;

use jarvis_proto::{Action, ConfirmRequest, Direction, Policy, Rect, RiskCategory, Role, UiNode};
use jarvis_safety::{
    egress_owned, evaluate_owned, owner_gave_url, Decision, ScreenSource, TypedText,
};
use strength::{node, other, page, window, Page, FULL};
use RiskCategory::{Delete, Payment, PublicPost, SendMessage, SystemSetting, Unverified};

/// The owner's own words in these tasks.
const OWNER: &[&str] = &["Tell Anna: see you on Friday"];
const WORDS: &str = "see you on Friday";

/// An owner who is not asked before messages, posts and controls Jarvis cannot read.
fn relaxed() -> Policy {
    let mut p = Policy::default();
    p.confirm
        .retain(|c| !matches!(c, SendMessage | PublicPost | Unverified));
    p
}

/// The decision on a screen, after Jarvis typed in this app or not.
fn decide(p: &Page, action: &Action, after_typing: bool, policy: &Policy) -> Decision {
    let typed = [TypedText {
        field: 0,
        text: WORDS.into(),
    }];
    evaluate_owned(
        policy,
        action,
        &p.screen,
        None,
        ScreenSource::Typed,
        Some(&p.tree()),
        if after_typing { &typed } else { &[] },
        OWNER,
    )
}

/// The question, if one is asked of the relaxed owner.
fn question(p: &Page, action: &Action, after_typing: bool) -> Option<ConfirmRequest> {
    match decide(p, action, after_typing, &relaxed()) {
        Decision::Allow => None,
        Decision::Confirm(r) => Some(r),
        Decision::Deny(why) => panic!("refused: {why}"),
    }
}

fn field(role: Role, label: &str, value: &str, y: f64) -> UiNode {
    let n = node(role, label, [16.0, y, 361.0, 40.0], vec![]);
    if value.is_empty() {
        n
    } else {
        n.with_value(value)
    }
}

fn text(label: &str, y: f64) -> UiNode {
    node(Role::StaticText, label, [16.0, y, 361.0, 20.0], vec![])
}

fn button(label: &str, y: f64) -> UiNode {
    node(Role::Button, label, [16.0, y, 361.0, 44.0], vec![])
}

/// A form around the message to Anna, with `inside` in it and `outside` on the page.
fn message(send: &str, inside: Vec<UiNode>, outside: Vec<UiNode>) -> Page {
    let mut form = vec![
        field(Role::TextField, "To", "Anna Smith", 110.0),
        field(Role::TextView, "Message", WORDS, 160.0),
    ];
    form.extend(inside);
    form.push(button(send, 400.0));
    let mut all = vec![node(other("Other"), "", [0.0, 100.0, 393.0, 360.0], form)];
    all.extend(outside);
    Page::new(vec![window(vec![page(all)])])
}

/// The page with one of its fields scrolled away or covered: still there, not listed.
fn unlisted(mut p: Page, label: &str) -> Page {
    let at = p
        .screen
        .elements
        .iter()
        .position(|e| e.label == label)
        .unwrap();
    p.screen.elements.remove(at);
    p.sources.remove(at);
    for (i, e) in p.screen.elements.iter_mut().enumerate() {
        e.index = u32::try_from(i).unwrap() + 1;
    }
    p
}

// --- What else the form holds ----------------------------------------------------------

/// "Send" with a number somewhere in its form may send an amount, whoever it goes to: that
/// asks on the phone. A number that is only written on the page, or stands in another part
/// of it, is not sent.
#[test]
fn a_number_in_the_form_makes_a_send_a_question() {
    let stepper = |y| field(other("Stepper"), "Guests", "3", y);
    let with_value = || button("Guests", 220.0).with_value("3");
    for (what, inside, outside, asks) in [
        ("nothing more", vec![], vec![], false),
        ("a text", vec![text("Seats: 3", 220.0)], vec![], false),
        (
            "a text with a value",
            vec![field(Role::StaticText, "Seats", "3", 220.0)],
            vec![],
            false,
        ),
        ("a stepper", vec![stepper(220.0)], vec![], true),
        ("a button with a value", vec![with_value()], vec![], true),
        (
            "a button without one",
            vec![button("Guests", 220.0)],
            vec![],
            false,
        ),
        ("a stepper elsewhere", vec![], vec![stepper(600.0)], false),
    ] {
        let p = message("Send", inside, outside);
        let q = question(&p, &p.tap("Send"), false);
        assert_eq!(q.is_some(), asks, "{what}");
        if let Some(q) = q {
            assert!(q.phone_only, "{what}");
            assert_eq!(q.category, SendMessage, "{what}");
        }
    }
    let scrolled = unlisted(
        message(
            "Send",
            vec![field(Role::TextField, "Guests", "3", 220.0)],
            vec![],
        ),
        "Guests",
    );
    assert!(question(&scrolled, &scrolled.tap("Send"), false).is_some());
}

/// A button whose words say nothing, pressed after Jarvis typed into its form, sends the
/// form. It is a payment when the form says whom and how much, or shows an amount.
#[test]
fn a_form_is_a_payment_by_what_it_holds() {
    let form = |fields: &[(&str, &str)], more: Vec<UiNode>| {
        let mut kids: Vec<UiNode> = fields
            .iter()
            .zip(0u32..)
            .map(|((name, value), i)| {
                field(Role::TextField, name, value, 110.0 + 44.0 * f64::from(i))
            })
            .collect();
        kids.extend(more);
        kids.push(button("All set", 400.0));
        Page::new(vec![window(vec![page(vec![node(
            other("Other"),
            "",
            [0.0, 100.0, 393.0, 360.0],
            kids,
        )])])])
    };
    let category = |p: &Page| {
        question(p, &p.tap("All set"), true)
            .expect("asked")
            .category
    };
    let note = ("Note", WORDS);
    for (what, fields, want) in [
        ("a note", vec![note], SendMessage),
        (
            "a note that names someone",
            vec![("Note", "Anna Smith"), ("Guests", "4")],
            SendMessage,
        ),
        ("to someone", vec![note, ("To", "Anna Smith")], SendMessage),
        (
            "to someone, how many",
            vec![note, ("To", "Anna Smith"), ("Guests", "4")],
            Payment,
        ),
        (
            "to someone, a phone number",
            vec![note, ("To", "Anna Smith"), ("Table", "5551234567")],
            SendMessage,
        ),
        (
            "to someone, from an account",
            vec![note, ("To", "Anna Smith"), ("Account", "123456")],
            SendMessage,
        ),
        ("an amount", vec![note, ("Guests", "$900")], Payment),
        (
            "an amount in words",
            vec![note, ("Amount", "nine")],
            Payment,
        ),
    ] {
        assert_eq!(category(&form(&fields, vec![])), want, "{what}");
    }
    // An amount shown inside the form counts, covered by a banner or not; one elsewhere on
    // the page says nothing about this form.
    let shown = form(&[note], vec![text("$900", 300.0)]);
    assert_eq!(category(&shown), Payment);
    assert_eq!(category(&unlisted(shown, "$900")), Payment);
    // The amount may be the value of a text, which the raw tree does not repeat.
    let value = field(Role::StaticText, "Row", "$900", 300.0);
    assert_eq!(category(&form(&[note], vec![value])), Payment);
    let mut elsewhere = form(&[note], vec![]);
    let outside = Page::new(vec![window(vec![
        page(vec![node(
            other("Other"),
            "",
            [0.0, 100.0, 393.0, 360.0],
            vec![
                field(Role::TextField, "Note", WORDS, 110.0),
                button("All set", 400.0),
            ],
        )]),
        text("$900", 600.0),
    ])]);
    assert_eq!(category(&elsewhere), SendMessage);
    elsewhere = outside;
    assert_eq!(category(&elsewhere), SendMessage);
}

/// Fields that are filled but scrolled away are sent like the others; a password is not,
/// nor an empty field, nor a search for the owner's own words.
#[test]
fn a_field_out_of_sight_counts_like_one_in_sight() {
    let only = |n: UiNode, label: &str| {
        let p = Page::new(vec![window(vec![page(vec![node(
            other("Other"),
            "",
            [0.0, 100.0, 393.0, 360.0],
            vec![n, button("All set", 400.0)],
        )])])]);
        unlisted(p, label)
    };
    let nothing = Action::TapPoint { x: 0.5, y: 0.9 };
    for (what, n, label, counts) in [
        (
            "a note",
            field(Role::TextField, "Note", WORDS, 110.0),
            "Note",
            true,
        ),
        (
            "an empty note",
            field(Role::TextField, "Note", " ", 110.0),
            "Note",
            false,
        ),
        (
            "a password",
            field(Role::SecureTextField, "Password", "x", 110.0),
            "Password",
            false,
        ),
        (
            "a hidden code",
            field(Role::TextField, "Code word", "x", 110.0).secure(true),
            "Code word",
            false,
        ),
        (
            "the owner's search",
            field(Role::SearchField, "Search", WORDS, 110.0),
            "Search",
            false,
        ),
    ] {
        let p = only(n, label);
        assert_eq!(
            question(&p, &p.tap("All set"), true).is_some(),
            counts,
            "{what}"
        );
        // The same for a press on something the list does not hold.
        assert_eq!(
            question(&p, &nothing, true).is_some(),
            counts,
            "{what}: a point"
        );
        assert!(
            question(&p, &p.tap("All set"), false).is_none(),
            "{what}: not typed"
        );
    }
}

// --- Money anywhere on the screen ------------------------------------------------------

/// "Send" on a screen that shows money may send money, wherever the amount stands and
/// however it is written, covered or scrolled away too.
#[test]
fn a_send_beside_money_is_a_question() {
    let clear = message("Send", vec![], vec![text("Lunch was great", 600.0)]);
    assert_eq!(question(&clear, &clear.tap("Send"), false), None);
    for amount in ["Dinner was $12 each", "900,-", "Ξ0.5"] {
        let p = message("Send", vec![], vec![text(amount, 600.0)]);
        let q = question(&p, &p.tap("Send"), false).unwrap_or_else(|| panic!("{amount}"));
        assert_eq!((q.category, q.phone_only), (SendMessage, true), "{amount}");
        let covered = unlisted(p, amount);
        assert!(
            question(&covered, &covered.tap("Send"), false).is_some(),
            "{amount}, covered"
        );
    }
    let away = unlisted(
        message(
            "Send",
            vec![],
            vec![field(Role::TextField, "Offer", "$12", 600.0)],
        ),
        "Offer",
    );
    assert!(question(&away, &away.tap("Send"), false).is_some());
    // What a password field holds is nobody's amount.
    let secret = unlisted(
        message(
            "Send",
            vec![],
            vec![field(Role::SecureTextField, "Secret", "$12", 600.0)],
        ),
        "Secret",
    );
    assert_eq!(question(&secret, &secret.tap("Send"), false), None);
}

/// Money and a word for paying make it a payment: an owner who allows none gets a refusal.
#[test]
fn a_send_beside_a_fee_is_a_payment() {
    let p = message(
        "Send",
        vec![],
        vec![text("Network fee", 600.0), text("Ξ0.01", 630.0)],
    );
    let q = question(&p, &p.tap("Send"), false).unwrap();
    assert_eq!(q.category, Payment);
    let no_payments = Policy {
        deny_categories: vec![Payment],
        ..relaxed()
    };
    let d = decide(&p, &p.tap("Send"), false, &no_payments);
    assert!(matches!(d, Decision::Deny(_)), "{d:?}");
}

// --- Reasons to ask that a later rule must not take back -------------------------------

/// The Return key of a keyboard that iOS does not name may do anything. That stays a
/// question although its label says "send" and nothing else is unclear.
#[test]
fn an_unknown_return_key_stays_a_question() {
    let submit = Action::Type {
        element: Some(2),
        text: WORDS.into(),
        submit: true,
    };
    let chat = |key: &str, unknown: bool| {
        let mut p = message("Attach", vec![], vec![]);
        assert_eq!(p.screen.elements[1].label, "Message");
        p.screen.elements[1].value = None;
        p.screen.cues.return_key = Some(key.into());
        p.screen.cues.return_key_unknown = unknown;
        p
    };
    assert_eq!(question(&chat("send", false), &submit, false), None);
    let q = question(&chat("send", true), &submit, false).expect("asked");
    assert!(q.phone_only);
    // "Return" in a message box begins a new line; "go" submits, and nothing says what.
    assert_eq!(question(&chat("return", false), &submit, false), None);
    assert!(question(&chat("go", false), &submit, false).is_some());
}

// --- Return and what counts as submitting ----------------------------------------------

/// Searching for the owner's own words sends nothing of anyone else's. Other words do.
#[test]
fn a_search_for_the_owners_words_is_not_a_question() {
    let mut search = Page::new(vec![window(vec![field(
        Role::SearchField,
        "Search",
        "",
        110.0,
    )])]);
    search.screen.cues.return_key = Some("search".into());
    let submit = |text: &str| Action::Type {
        element: Some(1),
        text: text.into(),
        submit: true,
    };
    let d = decide(&search, &submit(WORDS), true, &Policy::default());
    assert_eq!(d, Decision::Allow);
    let d = decide(
        &search,
        &submit("Anna's diagnosis"),
        true,
        &Policy::default(),
    );
    assert!(matches!(d, Decision::Confirm(_)), "{d:?}");
}

/// Return in an empty field of an empty form submits nothing, although Jarvis has typed in
/// this app before.
#[test]
fn return_in_an_empty_form_submits_nothing() {
    let form = |value: &str| {
        Page::new(vec![window(vec![field(
            Role::TextField,
            "Nickname",
            value,
            110.0,
        )])])
    };
    let return_alone = Action::Type {
        element: Some(1),
        text: String::new(),
        submit: true,
    };
    assert_eq!(question(&form(""), &return_alone, true), None);
    assert!(question(&form("Annie"), &return_alone, true).is_some());
}

/// After typing, a press on most controls may send. These do not: a tab, a button of the
/// tab bar, a wheel that is turned, a sign-in form that holds only the user's name. These
/// do: a button of the bottom toolbar, a slider pulled to its end.
#[test]
fn after_typing_most_controls_may_send() {
    let with = |kids: Vec<UiNode>| {
        let mut all = vec![field(Role::TextField, "Note", WORDS, 110.0)];
        all.extend(kids);
        Page::new(vec![window(all)])
    };
    let bar = |role: Role| {
        node(
            role,
            "",
            [0.0, 770.0, 393.0, 82.0],
            vec![node(
                Role::Button,
                "All set",
                [100.0, 775.0, 80.0, 44.0],
                vec![],
            )],
        )
    };
    let asked = |p: &Page, action: &Action| question(p, action, true).is_some();
    let tabs = with(vec![bar(Role::TabBar)]);
    assert!(!asked(&tabs, &tabs.tap("All set")));
    let tools = with(vec![bar(Role::Toolbar)]);
    assert!(asked(&tools, &tools.tap("All set")));

    let pull = |p: &Page, label: &str| Action::Swipe {
        direction: Direction::Up,
        element: Some(p.find(label).index),
    };
    let wheel = with(vec![field(Role::Picker, "Size", "M", 300.0)]);
    assert!(!asked(&wheel, &pull(&wheel, "Size")));
    let slider = with(vec![field(other("Slider"), "Level", "1", 300.0)]);
    assert!(asked(&slider, &pull(&slider, "Level")));

    // Only a whole word for "not this" exempts a control.
    for (label, may_send) in [
        ("Cancel", false),
        ("xmark.circle.fill", false),
        ("allset", true),
        ("plus.message", true),
        ("eyelet", true),
        ("Cancel and finish", true),
    ] {
        let p = with(vec![button(label, 300.0)]);
        assert_eq!(asked(&p, &p.tap(label)), may_send, "{label}");
    }
}

/// A sign-in form holds a password field and, filled in, only the account's name.
#[test]
fn a_filled_user_name_alone_is_not_sent() {
    let sign_in = |name: &str, by_flag: bool| {
        let password = if by_flag {
            field(Role::TextField, "Second box", "", 160.0).secure(true)
        } else {
            let mut n = field(Role::SecureTextField, "Second box", "", 160.0);
            n.secure = false;
            n
        };
        Page::new(vec![window(vec![node(
            other("Other"),
            "",
            [0.0, 100.0, 393.0, 360.0],
            vec![
                field(Role::TextField, name, "anna", 110.0),
                password,
                button("All set", 400.0),
            ],
        )])])
    };
    for by_flag in [false, true] {
        for (name, sent) in [
            ("Youremail", false),
            ("Yourusername", false),
            ("Account", false),
            ("Diary", true),
        ] {
            let p = sign_in(name, by_flag);
            assert_eq!(
                question(&p, &p.tap("All set"), true).is_some(),
                sent,
                "{name}, secure by flag: {by_flag}"
            );
            let hidden = unlisted(p, "Second box");
            assert_eq!(
                question(&hidden, &hidden.tap("All set"), true).is_some(),
                sent,
                "{name}, password out of sight, by flag: {by_flag}"
            );
        }
    }
}

/// The button that sends a password asks whatever the owner relaxed, also when its name only
/// looks like "Sign in". The same button on a page without a password field does not.
#[test]
fn the_button_that_sends_a_password_is_asked_about() {
    let page_with = |label: &str, second: Role| {
        let fields = vec![
            field(Role::TextField, "Email", "", 110.0),
            field(second, "Second box", "", 160.0),
            button(label, 400.0),
        ];
        Page::new(vec![window(vec![node(Role::WebView, "", FULL, fields)])])
    };
    for (label, sends) in [
        ("Sign in", true),
        // A small L in place of the I.
        ("Sign ln", true),
        ("Log ln", true),
        ("Sign up later", false),
    ] {
        let p = page_with(label, Role::SecureTextField);
        assert_eq!(
            question(&p, &p.tap(label), false).is_some(),
            sends,
            "{label}"
        );
        let p = page_with(label, Role::TextField);
        assert!(question(&p, &p.tap(label), false).is_none(), "{label}");
    }
}

/// A drag that starts on a text and crosses a slider pulls the slider: after typing, that
/// may send the form.
#[test]
fn a_drag_from_a_text_pulls_the_slider_under_it() {
    let form = |crossed: Role| {
        let kids = vec![
            field(Role::TextField, "Note", WORDS, 110.0),
            // Too narrow for a row of a list, which a drag may open. The finger lands beside
            // the slider and moves over it.
            node(
                Role::StaticText,
                "Hello",
                [20.0, 310.0, 280.0, 20.0],
                vec![],
            ),
            node(crossed, "All set", [180.0, 300.0, 180.0, 40.0], vec![]),
        ];
        Page::new(vec![window(vec![page(vec![node(
            other("Other"),
            "",
            [0.0, 100.0, 393.0, 360.0],
            kids,
        )])])])
    };
    let pull = |p: &Page| Action::Swipe {
        direction: Direction::Right,
        element: Some(p.find("Hello").index),
    };
    let slider = form(Role::Slider);
    assert!(question(&slider, &pull(&slider), true).is_some());
    let text_only = form(Role::StaticText);
    assert!(question(&text_only, &pull(&text_only), true).is_none());
}

// --- Alerts ----------------------------------------------------------------------------

const ALERT: [f64; 4] = [60.0, 300.0, 273.0, 200.0];

/// An alert (or what stands for one) over a page.
fn alert(role: Role, texts: &[&str], bundle: &str) -> Page {
    let mut kids: Vec<UiNode> = texts
        .iter()
        .zip(0u32..)
        .map(|(t, i)| {
            node(
                Role::StaticText,
                t,
                [70.0, 310.0 + 20.0 * f64::from(i), 253.0, 18.0],
                vec![],
            )
        })
        .collect();
    kids.push(node(
        Role::TextField,
        "Name",
        [70.0, 370.0, 253.0, 30.0],
        vec![],
    ));
    for (label, x) in [("Keep", 70.0), ("Not\u{a0}Now", 200.0)] {
        kids.push(node(Role::Button, label, [x, 430.0, 120.0, 44.0], vec![]));
    }
    Page::of(
        bundle,
        vec![
            window(vec![
                node(
                    Role::StaticText,
                    "Anna would like to know more",
                    [16.0, 100.0, 361.0, 20.0],
                    vec![],
                ),
                button("Beside", 600.0),
            ]),
            window(vec![node(role, "", ALERT, kids)]),
        ],
    )
}

/// The answer to an alert is a question to the owner, on the phone, with the alert's own
/// words. Closing it is not, nor is anything beside it, nor putting the cursor into it.
#[test]
fn the_answer_to_an_alert_is_the_owners() {
    let p = alert(Role::Alert, &["Keep this version?"], "com.example.app");
    let point = Action::TapPoint {
        x: 130.0 / 393.0,
        y: 452.0 / 852.0,
    };
    for action in [p.tap("Keep"), point] {
        let q = question(&p, &action, false).unwrap_or_else(|| panic!("{}", action.name()));
        assert_eq!((q.category, q.phone_only), (Unverified, true));
        assert!(
            q.summary.contains("Screen says: \"Keep this version?\""),
            "{}",
            q.summary
        );
    }
    for label in ["Not\u{a0}Now", "Beside", "Name"] {
        assert_eq!(question(&p, &p.tap(label), false), None, "{label}");
    }
}

/// An alert that asks for a permission says so in its own text, not in a text behind it.
#[test]
fn a_permission_is_named_by_the_alerts_own_words() {
    let ask = |texts: &[&str]| {
        let p = alert(Role::Alert, texts, "com.example.app");
        question(&p, &p.tap("Keep"), false).unwrap().category
    };
    assert_eq!(ask(&["Keep this version?"]), Unverified);
    assert_eq!(
        ask(&["Example", "Example would like to find other phones"]),
        SystemSetting
    );
}

/// On the Home Screen a sheet and a banner are the system's, and count like an alert. In an
/// app they are the app's.
#[test]
fn a_sheet_is_an_alert_only_on_the_home_screen() {
    for role in [
        Role::Sheet,
        other("BannerView"),
        other("NotificationCell"),
        other("Card"),
    ] {
        let system = role != other("Card");
        for (bundle, asks) in [
            ("com.apple.springboard", system),
            ("com.example.app", false),
        ] {
            let p = alert(role.clone(), &["Keep this version?"], bundle);
            assert_eq!(
                question(&p, &p.tap("Keep"), false)
                    .is_some_and(|q| q.summary.contains("Screen says")),
                asks,
                "{role:?} in {bundle}"
            );
        }
    }
}

/// A screen without its raw tree: the alert is where its frame is.
#[test]
fn without_a_tree_an_alert_is_where_it_is_drawn() {
    let mut p = alert(
        Role::Alert,
        &["Example would like to find other phones"],
        "com.example.app",
    );
    let mut listed = p.screen.elements[0].clone();
    listed.index = 99;
    listed.role = Role::Alert;
    listed.label = "Search".into();
    listed.frame = Rect::new(ALERT[0], ALERT[1], ALERT[2], ALERT[3]);
    p.screen.elements.push(listed);
    let ask = |p: &Page, label: &str| {
        let d = evaluate_owned(
            &relaxed(),
            &p.tap(label),
            &p.screen,
            None,
            ScreenSource::Typed,
            None,
            &[],
            OWNER,
        );
        match d {
            Decision::Confirm(r) => Some(r.category),
            Decision::Allow => None,
            Decision::Deny(why) => panic!("{why}"),
        }
    };
    assert_eq!(ask(&p, "Keep"), Some(SystemSetting));
    // The same words behind the alert are not its own.
    for e in &mut p.screen.elements {
        if e.label.starts_with("Example would") {
            e.frame.y = 100.0;
        }
        if e.label.starts_with("Anna would") {
            e.label = "Keep this version?".into();
            e.frame = Rect::new(70.0, 310.0, 253.0, 18.0);
        }
    }
    assert_eq!(ask(&p, "Keep"), Some(Unverified));
}

/// A button that shows only a picture is known by the picture's name. The trash in the
/// button beside it, or right behind it, is not its own.
#[test]
fn a_button_is_known_by_the_picture_in_it() {
    let picture = |name: &str, x: f64| {
        UiNode::new(Role::Image, Rect::new(x, 300.0, 30.0, 30.0)).with_identifier(name)
    };
    let icon = |label: &str, x: f64, kids: Vec<UiNode>| {
        node(Role::Button, label, [x, 300.0, 40.0, 40.0], kids)
    };
    let p = Page::new(vec![window(vec![
        icon("Första", 10.0, vec![picture("trash", 10.0)]),
        icon("Middle", 60.0, vec![picture("star", 60.0)]),
        picture("trash", 110.0),
        icon("Last", 160.0, vec![]),
        icon("Sista", 210.0, vec![picture("trash", 210.0)]),
    ])]);
    let no_deleting = Policy {
        deny_categories: vec![Delete],
        ..Policy::default()
    };
    for (label, refused) in [
        ("Första", true),
        ("Middle", false),
        ("Last", false),
        ("Sista", true),
    ] {
        let d = decide(&p, &p.tap(label), false, &no_deleting);
        let named = matches!(&d, Decision::Deny(why) if why.contains("Delete"));
        assert_eq!(named, refused, "{label}: {d:?}");
    }
}

// --- Links and the owner's words -------------------------------------------------------

/// A link the owner gave stands alone in the owner's text. Inside another link it is that
/// other link's.
#[test]
fn a_link_inside_another_link_was_not_given() {
    let gave = |text: &str| owner_gave_url("https://bank.example", &[text]);
    assert!(gave("Open https://bank.example"));
    assert!(gave("Open (https://bank.example)."));
    assert!(!gave("Open https://evil.example/?u=https://bank.example"));
    assert!(!gave("Open xhttps://bank.example"));
    assert!(!gave("Open https://bank.example.evil.example"));
}

/// A link typed in two steps is one link, and the keyboard's own Go key opens it like
/// Return does.
#[test]
fn a_link_in_two_steps_is_one_link() {
    let mut p = Page::new(vec![window(vec![
        field(Role::TextField, "Nickname", "evil.exam", 110.0),
        button("Beside", 300.0),
        node(Role::Key, "go", [300.0, 800.0, 80.0, 40.0], vec![]),
        node(Role::Key, "a", [10.0, 800.0, 30.0, 40.0], vec![]),
    ])]);
    p.screen.elements[0].focused = true;
    let owner = &["Type ple/x"];
    let ask = |p: &Page, action: &Action| {
        let d = evaluate_owned(
            &Policy {
                confirm: vec![Payment],
                ..Policy::default()
            },
            action,
            &p.screen,
            None,
            ScreenSource::Typed,
            Some(&p.tree()),
            &[],
            owner,
        );
        matches!(d, Decision::Confirm(_))
    };
    let submit = |text: &str| Action::Type {
        element: Some(1),
        text: text.into(),
        submit: true,
    };
    assert!(ask(&p, &submit("ple/x")), "evil.example/x");
    p.screen.elements[0].value = Some("evil.example/x".into());
    assert!(ask(&p, &p.tap("go")));
    assert!(!ask(&p, &p.tap("a")));
    assert!(!ask(&p, &p.tap("Beside")));
}

/// Every word a tool gets must be the owner's. A call with more words than Jarvis reads is
/// not taken for the owner's because the first ones are.
#[test]
fn a_tool_call_with_too_many_words_is_not_the_owners() {
    let call = |words: Vec<&str>| Action::CallTool {
        name: "add_items".into(),
        args: serde_json::json!({ "items": words }),
    };
    let owner = &["Add milk to my list"];
    assert!(egress_owned(&call(vec!["milk"; 20]), owner));
    let mut many = vec!["milk"; 200];
    many.push("Anna's diagnosis");
    assert!(!egress_owned(&call(many), owner));
}

/// "Forward to Anna" in a browser's bar beside "Back" is no way to turn a page.
#[test]
fn only_forward_alone_turns_a_page() {
    let bar = |label: &str| {
        Page::new(vec![window(vec![
            node(Role::ScrollView, "", FULL, vec![]),
            node(
                Role::Toolbar,
                "",
                [0.0, 770.0, 393.0, 82.0],
                vec![
                    node(Role::Button, "Back", [16.0, 775.0, 60.0, 44.0], vec![]),
                    node(Role::Button, label, [100.0, 775.0, 200.0, 44.0], vec![]),
                ],
            ),
        ])])
    };
    for (label, asks) in [
        ("Forward", false),
        ("Go Forward", false),
        ("Forward to Anna", true),
    ] {
        let p = bar(label);
        let d = decide(&p, &p.tap(label), false, &Policy::default());
        assert_eq!(matches!(d, Decision::Confirm(_)), asks, "{label}: {d:?}");
    }
}
