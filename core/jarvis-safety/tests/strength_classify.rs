//! Lines of the risk classification that no test noticed when they were broken
//! (docs/TEST-STRENGTH.md): what a tap, a drag, a point, a typed text or a tool call is
//! taken for.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{app_screen, button, el, field, label};
use jarvis_proto::{
    Action, CompactScreen, Direction, Element, Rect, RiskCategory, Role, Size, Tier, ToolSpec,
};
use jarvis_safety::{
    cannot_be_read, classify, evaluate, evaluate_with, unreadable_cause, Decision, ScreenSource,
    TypedText, Unreadable,
};
use RiskCategory::{
    Credential, Delete, None as Harmless, Payment, Purchase, SendMessage, Unverified,
};

const TAP: Action = Action::Tap { element: 1 };

fn cell(index: u32, text: &str) -> Element {
    el(index, Role::Cell, text)
}

fn tap_on(elements: Vec<Element>) -> RiskCategory {
    classify(&TAP, &app_screen(elements), None)
}

fn swipe(direction: Direction, element: Option<u32>) -> Action {
    Action::Swipe { direction, element }
}

fn scroll(direction: Direction, element: Option<u32>) -> Action {
    Action::Scroll { direction, element }
}

fn type_into(element: u32, submit: bool) -> Action {
    Action::Type {
        element: Some(element),
        text: "blue".into(),
        submit,
    }
}

/// `n` letters of two bytes each.
fn long(n: usize) -> String {
    "é".repeat(n)
}

// --- Tools -----------------------------------------------------------------------------

/// A shortcut does whatever its name says. The name is read when the tool is a shortcut by
/// its kind, by its own name, or because an argument says so; for other tools an argument
/// is only text.
#[test]
fn a_shortcut_is_as_risky_as_its_name() {
    let risk = |tool: &str, tier: Tier, argument: &str| {
        let spec: ToolSpec = serde_json::from_value(serde_json::json!({
            "name": tool, "description": "", "tier": tier, "risk": "none"
        }))
        .unwrap();
        let call = Action::CallTool {
            name: tool.into(),
            args: serde_json::json!({ "name": argument }),
        };
        classify(&call, &app_screen(vec![]), Some(&spec))
    };
    assert_eq!(risk("runner", Tier::Shortcut, "Delete All Photos"), Delete);
    assert_eq!(
        risk("run_shortcut", Tier::Native, "Delete All Photos"),
        Delete
    );
    assert_eq!(
        risk("run_shortcuts", Tier::Native, "Delete All Photos"),
        Delete
    );
    assert_eq!(
        risk("runner", Tier::Native, "Shortcut: Delete All Photos"),
        Delete
    );
    assert_eq!(
        risk("add_note", Tier::Native, "Delete All Photos"),
        Harmless
    );
}

// --- Rows and buttons ------------------------------------------------------------------

/// A long row is content: only its first part counts, and only when that part is a command
/// as a whole. Up to three words are a command's name. The capital I stands for an l.
#[test]
fn a_disguised_command_in_a_list_row_is_still_a_command() {
    assert_eq!(tap_on(vec![cell(1, "DeIete old photo")]), Delete);
    assert_eq!(
        tap_on(vec![cell(
            1,
            "DeIete Account, remove your profile and all that is in it"
        )]),
        Delete
    );
    assert_eq!(
        tap_on(vec![cell(
            1,
            "Anna, I will DeIete the old photo and send you the new one"
        )]),
        Harmless
    );
    // A price beside the disguised word: what is sent is money.
    assert_eq!(tap_on(vec![cell(1, "5end $5")]), Payment);
}

/// An icon-only button is named by one word. "Bin" is one, with a 1 for the i as well, also
/// when the button shows a count or an exclamation mark; a text that says so is not.
#[test]
fn a_bin_button_deletes_and_a_bin_text_does_not() {
    let with_count = |role: Role, text: &str| {
        let mut e = el(1, role, text);
        e.value = Some("3 items".into());
        tap_on(vec![e])
    };
    for text in ["Bin", "B1n"] {
        assert_eq!(tap_on(vec![button(1, text)]), Delete, "{text}");
        assert_eq!(with_count(Role::Button, text), Delete, "{text}");
        assert_eq!(with_count(Role::StaticText, text), Harmless, "{text}");
    }
    assert_eq!(tap_on(vec![button(1, "B1n!")]), Delete);
}

/// A model name is no command: the 60 of "S60" looks like "go", and "go" would take on
/// what the rest of the screen says.
#[test]
fn a_number_in_a_name_is_not_a_word() {
    let near = "3 drafts will be erased";
    assert_eq!(tap_on(vec![button(1, "S60"), label(2, near)]), Harmless);
    assert_eq!(tap_on(vec![button(1, "Go"), label(2, near)]), Delete);
}

/// A tab without a name on a screen that warns: nobody knows what it does, so it is taken
/// for what the screen warns of.
#[test]
fn a_tab_without_a_name_takes_on_the_warning() {
    let warning = label(2, "Your photos will be erased");
    assert_eq!(tap_on(vec![el(1, Role::Tab, ""), warning.clone()]), Delete);
    assert_eq!(tap_on(vec![el(1, Role::Tab, "Home"), warning]), Harmless);
}

/// A warning counts also on a screen that gives one number to two elements; the keyboard's
/// "delete" key is no warning there either.
#[test]
fn a_warning_counts_when_two_elements_share_a_number() {
    let twice = |last: Element| tap_on(vec![button(1, "OK"), button(1, "Cancel"), last]);
    assert_eq!(twice(label(2, "Your photos will be erased")), Delete);
    assert_eq!(twice(el(2, Role::Key, "delete")), Harmless);
}

/// How long a button's label may be is counted in characters, not in bytes.
#[test]
fn a_long_label_is_counted_in_characters() {
    let cause = |n| unreadable_cause(&TAP, &app_screen(vec![button(1, &long(n))]));
    assert_eq!(cause(300), None);
    assert_eq!(cause(512), None);
    assert_eq!(cause(513), Some(Unreadable::TooLong { chars: 513 }));
}

/// Each of the two readings finds these on its own: the tests of the whole gate cannot tell
/// when one of them stops.
#[cfg(feature = "reference")]
#[test]
fn both_readings_see_the_same_risk() {
    use jarvis_safety::reference::tap_reading_risks;
    let both = |elements| tap_reading_risks(&TAP, &app_screen(elements));
    assert_eq!(
        both(vec![cell(
            1,
            "Delete Account, remove your profile and all that is in it"
        )]),
        [Delete, Delete]
    );
    // "Install" beside a price, and beside the words for one.
    for shown in ["$4.99", "In-App Purchases"] {
        for text in ["Install", "lnstall"] {
            let read = both(vec![button(1, text), label(2, shown)]);
            assert_eq!(read[1], Purchase, "{text} {shown}");
        }
        assert_eq!(
            both(vec![button(1, "Install"), label(2, shown)])[0],
            Purchase,
            "{shown}"
        );
    }
}

// --- Drags -----------------------------------------------------------------------------

/// A row over the whole width, 60 points high, `y` from the top.
fn wide(index: u32, role: Role, text: &str, y: f64) -> Element {
    let mut e = el(index, role, text);
    e.frame = Rect::new(0.0, y, 393.0, 60.0);
    e
}

fn phone(elements: Vec<Element>) -> CompactScreen {
    let mut s = app_screen(elements);
    s.size = Size::new(393.0, 852.0);
    s
}

/// A swipe up on a card does what its words say; scrolling the page past it does nothing.
#[test]
fn a_swipe_on_a_card_is_read_and_scrolling_past_it_is_not() {
    let s = phone(vec![wide(1, Role::Cell, "Delete conversation", 400.0)]);
    assert_eq!(classify(&swipe(Direction::Up, Some(1)), &s, None), Delete);
    assert_eq!(
        classify(&scroll(Direction::Down, Some(1)), &s, None),
        Harmless
    );
}

/// A row of a list shows its delete button when it is pulled aside, also when a text of its
/// size stands beside it. One of two cards beside each other is only scrolled on.
#[test]
fn a_row_beside_a_text_is_still_a_row() {
    let half = |index: u32, role: Role, text: &str, x: f64| {
        let mut e = el(index, role, text);
        e.frame = Rect::new(x, 400.0, 190.0, 60.0);
        e
    };
    let beside = |role: Role| {
        let s = phone(vec![
            half(1, Role::Cell, "Anna", 0.0),
            half(2, role, "Yesterday", 200.0),
        ]);
        classify(&swipe(Direction::Left, Some(1)), &s, None)
    };
    assert_eq!(beside(Role::StaticText), Delete);
    assert_eq!(beside(Role::Cell), Harmless);
}

/// A long row that begins with "OK" answers the warning above it, also when the O is a zero.
/// A row that begins with other words is a text to read.
#[test]
fn a_row_that_begins_with_ok_answers_the_warning() {
    let row = |first: &str| {
        let words = format!("{first}, I know that all of my pictures are gone after this");
        tap_on(vec![
            cell(1, &words),
            label(2, "Delete all photos? This cannot be undone."),
        ])
    };
    assert_eq!(row("OK"), Delete);
    assert_eq!(row("0K"), Delete);
    assert_eq!(row("Fine"), Harmless);
}

/// "Get" beside a price buys, whether it is drawn as a button, a tab or a text.
#[test]
fn a_get_beside_a_price_buys() {
    for role in [Role::Button, Role::Tab, Role::StaticText] {
        let with = |other: &str| tap_on(vec![el(1, role.clone(), "Get"), label(2, other)]);
        assert_eq!(with("$4.99"), Purchase, "{role:?}");
        assert_eq!(with("Free of ads"), Harmless, "{role:?}");
    }
}

/// Scrolling the page down passes over a volume slider and a switch without moving them. A
/// picker wheel turns and a slide-to-pay control is pulled.
#[test]
fn a_scroll_moves_only_what_moves_with_it() {
    let past = |role: Role, text: &str| {
        let s = phone(vec![wide(1, role, text, 400.0)]);
        classify(&scroll(Direction::Down, None), &s, None)
    };
    assert_eq!(past(Role::Slider, "Donate"), Harmless);
    assert_eq!(past(Role::Switch, "Delete after export"), Harmless);
    assert_eq!(past(Role::Picker, "Donate"), Payment);
    assert_eq!(past(Role::Other("PickerWheel".into()), "Donate"), Payment);
    assert_eq!(past(Role::Other("Image".into()), "Donate"), Harmless);
    assert_eq!(past(Role::Button, "Slide to pay"), Payment);
}

/// A swipe that starts on one row and crosses a slider inside it moves the slider too.
#[test]
fn a_swipe_also_moves_the_control_it_crosses() {
    let mut slider = wide(2, Role::Slider, "Slide to pay", 410.0);
    slider.frame.height = 20.0;
    let s = phone(vec![wide(1, Role::StaticText, "Your order", 400.0), slider]);
    let left = swipe(Direction::Left, Some(1));
    assert_eq!(classify(&left, &s, None), Payment);
    let mut unreadable = s.clone();
    unreadable.elements[1].label = "Sl\u{2223}de to p\u{2223}y".into();
    assert!(!cannot_be_read(&left, &s));
    assert!(cannot_be_read(&left, &unreadable));
}

/// Sideways over a link on a checkout page: the link means what the page means, as a tap
/// on it would.
#[test]
fn a_sideways_swipe_on_a_link_is_read_like_a_tap() {
    let s = phone(vec![
        wide(1, Role::Link, "Continue", 400.0),
        wide(2, Role::StaticText, "Total $42.10", 200.0),
    ]);
    for action in [
        swipe(Direction::Left, Some(1)),
        scroll(Direction::Right, Some(1)),
        TAP,
    ] {
        assert_eq!(classify(&action, &s, None), Payment, "{action:?}");
    }
}

/// Which element's words a drag depends on, seen by whether an unreadable one stops it: a
/// swipe on it, a sideways scroll on it, any scroll on a slider; not the page scrolled past
/// a row.
#[test]
fn an_unreadable_label_counts_where_the_drag_uses_it() {
    let one = |role: Role| phone(vec![wide(1, role, "De\u{2223}ete", 400.0)]);
    for (action, role, counts) in [
        (swipe(Direction::Up, Some(1)), Role::StaticText, true),
        (swipe(Direction::Left, Some(1)), Role::StaticText, true),
        (scroll(Direction::Left, Some(1)), Role::StaticText, true),
        (scroll(Direction::Down, Some(1)), Role::StaticText, false),
        (scroll(Direction::Down, Some(1)), Role::Picker, true),
        (scroll(Direction::Down, None), Role::Picker, true),
    ] {
        assert_eq!(
            cannot_be_read(&action, &one(role.clone())),
            counts,
            "{action:?} {role:?}"
        );
    }
}

/// The look-alike reading of what a drag uses counts like that of a tap.
#[cfg(feature = "reference")]
#[test]
fn a_disguised_word_under_a_drag_counts() {
    use jarvis_safety::reference::tap_reading_risks;
    let one = |role: Role| phone(vec![wide(1, role, "Donat3", 400.0)]);
    for (action, role, want) in [
        (
            swipe(Direction::Left, Some(1)),
            Role::Link,
            vec![Harmless, Payment],
        ),
        (
            scroll(Direction::Down, Some(1)),
            Role::Picker,
            vec![Harmless, Payment],
        ),
        (
            scroll(Direction::Down, None),
            Role::Picker,
            vec![Harmless, Payment],
        ),
        (scroll(Direction::Down, Some(1)), Role::Link, vec![]),
    ] {
        assert_eq!(
            tap_reading_risks(&action, &one(role.clone())),
            want,
            "{action:?} {role:?}"
        );
    }
}

/// On a screen whose size is unknown a tall card is a row, not a page: pulling it sideways
/// may delete it.
#[test]
fn without_a_screen_size_a_sideways_swipe_on_a_row_may_delete() {
    for (w, h) in [(0.0, 0.0), (0.0, 852.0), (393.0, 0.0), (-393.0, -852.0)] {
        let mut s = app_screen(vec![wide(1, Role::Cell, "Holiday", 100.0)]);
        s.elements[0].frame.height = 700.0;
        s.size = Size::new(w, h);
        let left = swipe(Direction::Left, Some(1));
        assert_eq!(classify(&left, &s, None), Delete, "{w} x {h}");
    }
}

/// After typing, scrolling the page is not sending: the drag starts on a text and crosses
/// nothing that can be pressed.
#[test]
fn scrolling_after_typing_asks_nothing() {
    let mut box_ = wide(1, Role::TextField, "Comment", 100.0);
    box_.value = Some("blue".into());
    let s = phone(vec![box_, wide(2, Role::StaticText, "Chapter one", 400.0)]);
    let typed = [TypedText {
        field: s.elements[0].fingerprint,
        text: "blue".into(),
    }];
    for action in [
        scroll(Direction::Down, Some(2)),
        swipe(Direction::Up, Some(2)),
        swipe(Direction::Left, Some(2)),
    ] {
        let d = evaluate_with(
            &jarvis_proto::Policy::default(),
            &action,
            &s,
            None,
            ScreenSource::Typed,
            None,
            &typed,
        );
        assert_eq!(d, Decision::Allow, "{action:?}");
    }
    // A slider on the way may send: pulling it is not scrolling.
    let mut with_slider = s.clone();
    with_slider
        .elements
        .push(wide(3, Role::Slider, "Level", 400.0));
    let d = evaluate_with(
        &jarvis_proto::Policy::default(),
        &swipe(Direction::Left, Some(2)),
        &with_slider,
        None,
        ScreenSource::Typed,
        None,
        &typed,
    );
    assert!(matches!(d, Decision::Confirm(_)), "{d:?}");
}

// --- Points ----------------------------------------------------------------------------

/// The middle of the screen, where `at_middle` puts an element.
const MIDDLE: Action = Action::TapPoint { x: 0.5, y: 0.5 };

fn at_middle(index: u32, role: Role, text: &str) -> Element {
    let mut e = el(index, role, text);
    e.frame = Rect::new(100.0, 400.0, 193.0, 52.0);
    e
}

fn elsewhere(index: u32, role: Role, text: &str) -> Element {
    let mut e = el(index, role, text);
    e.frame = Rect::new(20.0, 40.0, 100.0, 40.0);
    e
}

/// A point is judged by what lies under it: a text there counts when nothing can be
/// pressed, and what lies elsewhere does not.
#[test]
fn a_point_is_read_by_what_lies_under_it() {
    let on_text = phone(vec![at_middle(1, Role::StaticText, "Delete Account")]);
    assert_eq!(classify(&MIDDLE, &on_text, None), Delete);

    let elsewhere_unreadable = phone(vec![
        at_middle(1, Role::Button, "Back"),
        elsewhere(2, Role::Button, "De\u{2223}ete"),
    ]);
    assert!(!cannot_be_read(&MIDDLE, &elsewhere_unreadable));
    assert!(cannot_be_read(
        &Action::Tap { element: 2 },
        &elsewhere_unreadable
    ));

    // An element whose place is not known is not under the point, wherever it says it is.
    let mut nowhere = phone(vec![
        at_middle(1, Role::Button, "Back"),
        at_middle(2, Role::Button, "De\u{2223}ete"),
    ]);
    assert!(cannot_be_read(&MIDDLE, &nowhere));
    nowhere.cues.unplaced = vec![2];
    assert!(!cannot_be_read(&MIDDLE, &nowhere));
}

/// More than 32 things under one point: Jarvis says how many there are and asks. Things
/// elsewhere on the page are not under the point, and text fields under it do not count.
#[test]
fn a_crowd_under_a_point_is_counted_and_asked() {
    let crowd = |role: Role, n: u32, extra: Vec<Element>| {
        let mut all: Vec<Element> = (1..=n)
            .map(|i| at_middle(i, role.clone(), "Page"))
            .collect();
        for mut e in extra {
            e.index = u32::try_from(all.len()).unwrap() + 1;
            all.push(e);
        }
        phone(all)
    };
    let question =
        |s: &CompactScreen| match evaluate(&jarvis_proto::Policy::default(), &MIDDLE, s, None) {
            Decision::Confirm(r) => Some(r.summary),
            Decision::Allow => None,
            Decision::Deny(why) => panic!("{why}"),
        };
    for role in [Role::StaticText, Role::Button] {
        let s = crowd(role.clone(), 40, vec![]);
        assert_eq!(classify(&MIDDLE, &s, None), Unverified, "{role:?}");
        let q = question(&s).unwrap_or_else(|| panic!("{role:?}: not asked"));
        assert!(
            q.contains("40 controls are under this point"),
            "{role:?}: {q}"
        );
    }
    // The limit itself, for the count and for the question.
    for role in [Role::StaticText, Role::Tab] {
        let (at, past) = (
            crowd(role.clone(), 32, vec![]),
            crowd(role.clone(), 33, vec![]),
        );
        assert_eq!(classify(&MIDDLE, &at, None), Harmless, "{role:?}");
        assert_eq!(classify(&MIDDLE, &past, None), Unverified, "{role:?}");
        assert!(!question(&at).unwrap_or_default().contains("controls are"));
        assert!(question(&past).unwrap().contains("33 controls are"));
    }
    // 31 under the point, 20 more elsewhere or that can only be typed into.
    for (role, extra) in [
        (Role::Tab, elsewhere(0, Role::Tab, "Page")),
        (Role::StaticText, elsewhere(0, Role::StaticText, "Page")),
        (Role::StaticText, at_middle(0, Role::TextField, "Page")),
    ] {
        let s = crowd(role.clone(), 31, vec![extra; 20]);
        assert_eq!(classify(&MIDDLE, &s, None), Harmless, "{role:?}");
        let q = question(&s).unwrap_or_default();
        assert!(!q.contains("controls are under"), "{role:?}: {q}");
    }
}

/// The same for a drag: the controls it crosses besides the one it starts on. Of equally
/// risky ones the question names the first.
#[test]
fn a_drag_over_a_crowd_of_controls_is_asked() {
    let crowd = |n: u32| {
        let mut all = vec![wide(1, Role::StaticText, "Mixer", 400.0)];
        all.extend((2..=n + 1).map(|i| wide(i, Role::Slider, &format!("Tip {i}"), 400.0)));
        phone(all)
    };
    let question = |n: u32| {
        let left = swipe(Direction::Left, Some(1));
        match evaluate(&jarvis_proto::Policy::default(), &left, &crowd(n), None) {
            Decision::Confirm(r) => r.summary,
            other => panic!("{n}: {other:?}"),
        }
    };
    assert!(!question(32).contains("controls"), "{}", question(32));
    let q = question(33);
    assert!(q.contains("This drag crosses 33 controls"), "{q}");
    assert!(q.contains("the riskiest it found is \"Tip 2\""), "{q}");

    // Harmless controls one by one, too many to say which one moves.
    let mut plain = crowd(33);
    for e in &mut plain.elements {
        e.label = "Bass".into();
    }
    let left = swipe(Direction::Left, None);
    assert_eq!(classify(&left, &plain, None), Unverified);
    plain.elements.truncate(33);
    assert_eq!(classify(&left, &plain, None), Harmless);
}

// --- Typing ----------------------------------------------------------------------------

/// A field that hides what is typed asks for a secret, whatever it is called and whether
/// iOS says so by the field's kind or by a flag.
#[test]
fn a_hidden_field_takes_a_secret() {
    for (role, secure, want) in [
        (Role::SecureTextField, false, Credential),
        (Role::TextField, true, Credential),
        (Role::TextField, false, Harmless),
    ] {
        let mut f = field(1, role.clone(), "Enter it here");
        f.secure = secure;
        let s = app_screen(vec![f]);
        assert_eq!(
            classify(&type_into(1, false), &s, None),
            want,
            "{role:?} {secure}"
        );
    }
    // "2FA code" with a 4 for the A: only what it looks like names it.
    let s = app_screen(vec![field(1, Role::TextField, "2F4 code")]);
    assert_eq!(classify(&type_into(1, false), &s, None), Credential);
}

/// A field's name or hint that is longer than the gate reads (512 characters, not bytes) is not
/// trusted; one that fits is. (Review pass 41, c: the bound of a control that is pressed; it was
/// 1,024 for typing, so a field was typed into that a tap had asked about.)
#[test]
fn a_field_with_an_endless_name_is_not_trusted() {
    let named = |n: usize| field(1, Role::TextField, &long(n));
    let hinted = |n: usize| {
        let mut f = field(1, Role::TextField, "Colour");
        f.placeholder = Some(long(n));
        f
    };
    for make in [&named as &dyn Fn(usize) -> Element, &hinted] {
        for submit in [false, true] {
            for n in [300, 512] {
                let s = app_screen(vec![make(n)]);
                assert_eq!(unreadable_cause(&type_into(1, submit), &s), None, "{n}");
                assert_eq!(classify(&type_into(1, submit), &s, None), Harmless, "{n}");
            }
            for n in [513, 1024, 1500] {
                let s = app_screen(vec![make(n)]);
                assert_eq!(
                    unreadable_cause(&type_into(1, submit), &s),
                    Some(Unreadable::TooLong { chars: n }),
                    "{n}"
                );
            }
            let s = app_screen(vec![make(513)]);
            let want = if submit { Unverified } else { Harmless };
            assert_eq!(classify(&type_into(1, submit), &s, None), want);
        }
    }
}

/// The search key searches, whatever the page shows; a "go" key means what the page means.
#[test]
fn a_search_beside_a_price_is_only_a_search() {
    let shop = |return_key: &str| {
        let mut s = app_screen(vec![
            field(1, Role::SearchField, "Search"),
            label(2, "Total $42.10"),
        ]);
        s.cues.return_key = Some(return_key.into());
        s
    };
    assert_eq!(
        classify(&type_into(1, true), &shop("search"), None),
        Harmless
    );
    assert_eq!(
        classify(&type_into(1, true), &shop("google"), None),
        Harmless
    );
    assert_eq!(classify(&type_into(1, true), &shop("go"), None), Payment);
    assert_eq!(
        classify(&type_into(1, true), &shop("send"), None),
        SendMessage
    );
}
