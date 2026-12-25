//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md): what an approval's
//! digest is made of, and what of a screen is listed and told.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_observe::{screen_digest, screen_digest_input, ScreenDigest};
use jarvis_proto::fixtures::{keyboard, node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{Role, Screen, UiNode};

const SHOP: &str = "com.example.shop";

fn page(children: Vec<UiNode>) -> Screen {
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(children);
    screen(SHOP, "Shop", root, false)
}

// ---- the digest an approval is held to ----------------------------------------------------------

/// Everything a control says or shows is part of the approval; where the cursor stands and
/// whether the runner could press it are not.
#[test]
fn every_fact_of_a_control_is_part_of_the_approval() {
    let control = || {
        node(Role::Button, "Buy", rect(16.0, 200.0, 200.0, 44.0))
            .with_value("1 item")
            .with_identifier("buy")
            .with_placeholder("none")
    };
    let digest = |change: &dyn Fn(&mut UiNode)| {
        let mut n = control();
        change(&mut n);
        screen_digest(&page(vec![n]))
    };
    let asked = digest(&|_| {});
    assert_eq!(asked, digest(&|_| {}));
    type Set<'a> = (&'a str, &'a dyn Fn(&mut UiNode));
    let facts: [Set; 14] = [
        ("its kind", &|n| n.role = Role::Link),
        ("its name", &|n| n.label = Some("Bye".into())),
        ("no name", &|n| n.label = None),
        ("an empty name", &|n| n.label = Some(String::new())),
        ("its value", &|n| n.value = Some("2 items".into())),
        ("its identifier", &|n| n.identifier = Some("buy2".into())),
        ("its hint", &|n| n.placeholder = Some("some".into())),
        ("greyed out", &|n| n.enabled = false),
        ("selected", &|n| n.selected = true),
        ("a password field", &|n| n.secure = true),
        ("hidden", &|n| n.visible = false),
        ("further right", &|n| n.frame.x += 1.0),
        ("lower", &|n| n.frame.y += 1.0),
        ("wider", &|n| n.frame.width += 1.0),
    ];
    for (what, set) in facts {
        assert_ne!(digest(set), asked, "{what}");
    }
    assert_eq!(digest(&|n| n.focused = true), asked, "the cursor");
    assert_eq!(digest(&|n| n.hittable = false), asked, "the runner's guess");

    let mut other = page(vec![control()]);
    other.app_bundle_id = "com.example.other".into();
    assert_ne!(screen_digest(&other), asked, "another app");
    let mut turned = page(vec![control()]);
    turned.size.width += 1.0;
    assert_ne!(screen_digest(&turned), asked, "another screen size");
}

/// Two screens that hold the same letters in other places are two screens: each text ends
/// where it ends, and a control belongs to the group it is in.
#[test]
fn texts_and_groups_do_not_run_into_each_other() {
    let row = |label: &str, value: &str| {
        let n = node(Role::Cell, label, rect(16.0, 200.0, 361.0, 44.0));
        screen_digest(&page(vec![n.with_value(value)]))
    };
    assert_ne!(row("Pay Bob", "20"), row("Pay Bo", "b20"));
    assert_ne!(row("Pay", ""), row("", "Pay"));
    // An app may write the sign that begins a text into its own texts.
    let field = |label: &str, value: Option<&str>, id: Option<&str>, hint: &str| {
        let mut n = node(Role::Cell, label, rect(16.0, 200.0, 361.0, 44.0));
        n.value = value.map(str::to_owned);
        n.identifier = id.map(str::to_owned);
        n.placeholder = Some(hint.to_owned());
        screen_digest(&page(vec![n]))
    };
    assert_ne!(
        field("Pay", Some("Bob"), None, "a\u{1}b"),
        field("Pay\u{1}Bob", None, Some("a"), "b")
    );
    let frame = rect(16.0, 200.0, 361.0, 44.0);
    let cell = |children: Vec<UiNode>| UiNode::new(Role::Cell, frame).with_children(children);
    let (one, two) = (|| text("Bob", frame), || text("20", frame));
    let digests = [
        screen_digest(&page(vec![cell(vec![one(), two()]), cell(vec![])])),
        screen_digest(&page(vec![cell(vec![one()]), cell(vec![two()])])),
        screen_digest(&page(vec![cell(vec![]), cell(vec![one(), two()])])),
        screen_digest(&page(vec![cell(vec![two(), one()]), cell(vec![])])),
    ];
    for (i, a) in digests.iter().enumerate() {
        assert!(digests.iter().skip(i + 1).all(|b| a != b), "{i}");
    }
}

/// A question names the screen it was asked on by the digest in letters and digits: another
/// screen has another name.
#[test]
fn a_screen_is_named_by_all_of_its_digest() {
    let name = |label: &str| {
        let button = node(Role::Button, label, rect(16.0, 200.0, 361.0, 44.0));
        screen_digest(&page(vec![button])).to_hex()
    };
    let buy = name("Buy");
    assert!(buy.len() == 64 && buy.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(buy, name("Buy"));
    assert_ne!(buy, name("Sell"));
    assert_eq!(ScreenDigest::default().to_hex(), "0".repeat(64));
}

/// What a password field holds never enters the digest, whether the field says so by its
/// kind or by its flag.
#[test]
fn a_password_never_enters_the_digest() {
    let field = |role: Role, secure: bool, value: &str| {
        let mut n = node(role, "Password", rect(16.0, 200.0, 361.0, 44.0)).with_value(value);
        n.secure = secure;
        page(vec![n])
    };
    let holds = |s: &Screen, text: &str| {
        let input = screen_digest_input(s);
        input.windows(text.len()).any(|w| w == text.as_bytes())
    };
    for (role, secure) in [(Role::SecureTextField, false), (Role::TextField, true)] {
        let (a, b) = (
            field(role.clone(), secure, "hunter2"),
            field(role.clone(), secure, "correct horse"),
        );
        assert!(!holds(&a, "hunter2"), "{role:?}");
        assert_eq!(screen_digest(&a), screen_digest(&b), "{role:?}");
    }
    let plain = field(Role::TextField, false, "hunter2");
    assert!(holds(&plain, "hunter2"));
}

/// Where a list stands is no reason to ask again, as iOS tells it: "Vertical scroll bar, 3
/// pages" at "12%". Anything that only looks like it counts.
#[test]
fn only_a_scroll_position_may_change() {
    let bar = |label: &str, value: &str| {
        let role = Role::Other("other".into());
        let n = node(role, label, rect(380.0, 100.0, 10.0, 600.0));
        screen_digest(&page(vec![n.with_value(value)]))
    };
    let moves = |label: &str, a: &str, b: &str| bar(label, a) == bar(label, b);
    for label in [
        "Vertical scroll bar, 3 pages",
        "Horizontal scroll bar, 1 page",
        "vertical scroll bar, 12 pages",
    ] {
        assert!(moves(label, "12%", "100%"), "{label}");
    }
    for label in [
        "Scroll bar, 3 pages",
        "Vertical scroll bar",
        "Vertical scroll bar, pages",
        "Vertical scroll bar, many pages",
        "Vertical scroll bar, 3 items",
    ] {
        assert!(!moves(label, "12%", "40%"), "{label}");
    }
    let vertical = "Vertical scroll bar, 3 pages";
    for value in ["%", "x%", "12", "1234%", "1.5%"] {
        assert!(!moves(vertical, "12%", value), "{value}");
    }
}

/// The keys of the keyboard may change by themselves; the Return key and the places of the
/// keys may not.
#[test]
fn the_return_key_and_the_keys_places_count() {
    let with = |change: &dyn Fn(&mut UiNode)| {
        let mut kb = keyboard("send");
        change(&mut kb);
        let field = node(Role::TextField, "Message", rect(16.0, 400.0, 361.0, 44.0));
        let mut s = page(vec![field, kb]);
        s.keyboard_visible = true;
        screen_digest(&s)
    };
    let asked = with(&|_| {});
    let last = |kb: &mut UiNode| kb.children.len() - 1;
    assert_eq!(with(&|kb| kb.children[0].label = Some("Q".into())), asked);
    assert_ne!(
        with(&|kb| {
            let i = last(kb);
            kb.children[i].label = Some("search".into());
        }),
        asked
    );
    assert_ne!(
        with(&|kb| {
            let i = last(kb);
            kb.children[i].identifier = Some("Go".into());
        }),
        asked
    );
    assert_ne!(with(&|kb| kb.children[0].frame.x += 2.0), asked);
    assert_ne!(with(&|kb| kb.children[0].visible = false), asked);
    assert_ne!(
        with(&|kb| {
            kb.children.remove(0);
        }),
        asked
    );
}
