//! iOS's own suggestions for a sign-in in the bar above the keyboard: what is listed and
//! hashed of them, and what is never taken for one (`jarvis_observe`'s layout docs,
//! *Suggestions*). Built from the real keyboard of the iOS 26 captures (`login_keyboard`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::ios::fixture;
use common::labels;
use jarvis_observe::{
    compact, compact_view, compact_view_unverified, render, screen_digest, screen_digest_input,
};
use jarvis_proto::{Offer, OfferKind, Rect, RiskCategory, Role, Screen, UiNode};
use jarvis_safety::{insert_control, tap_spot, ScreenTree};

const PASSWORD: &str = "alex@example.com for acme.example";
const CODE: &str = "From Messages 482913";

fn edit(n: &mut UiNode, f: &mut impl FnMut(&mut UiNode)) {
    f(n);
    n.children.iter_mut().for_each(|c| edit(c, f));
}

/// The real login form with its real keyboard, whose bar's one button (the "Passwords" key)
/// reads `label`.
fn with_bar(label: &str) -> Screen {
    let mut s = fixture("login_keyboard");
    let mut n = 0;
    edit(&mut s.root, &mut |x| {
        if x.label.as_deref() == Some("Passwords") {
            x.label = Some(label.to_owned());
            n += 1;
        }
    });
    assert_eq!(n, 1, "the fixture's bar has one button");
    s
}

fn bar(s: &mut Screen, f: &mut impl FnMut(&mut UiNode)) {
    edit(&mut s.root, &mut |x| {
        if x.identifier.as_deref() == Some("SystemInputAssistantView") {
            f(x);
        }
    });
}

#[test]
fn a_saved_password_is_listed_hashed_and_can_be_tapped() {
    let s = with_bar(PASSWORD);
    let v = compact_view(&s);
    let c = &v.screen;
    let last = c.elements.last().unwrap();
    assert_eq!(last.label, "saved password for alex@example.com");
    assert_eq!(last.role, Role::Button);
    assert_eq!(
        c.cues.offers,
        [Offer {
            index: last.index,
            kind: OfferKind::Password
        }]
    );
    let (index, offer) = &v.suggestions[0];
    assert_eq!(*index, last.index);
    assert_eq!(offer.account.as_deref(), Some("alex@example.com"));
    assert_eq!(offer.site.as_deref(), Some("acme.example"));
    assert!(render(c, 2_000).contains("\"saved password for alex@example.com\" (offered by iOS)"));
    // The one element in the keyboard's area a tap reaches, by the rule every tap follows.
    let tree = ScreenTree {
        sources: &v.sources,
        parents: &v.parents,
        ends: &v.ends,
        bars: &v.bars,
        nodes: &v.nodes,
        inputs: &v.inputs,
    };
    let p = tap_spot(last, c, Some(&tree), None).unwrap();
    assert!(p.y > 611.0 && p.y < 655.0, "{p:?}");
    assert!(c.cues.covered.iter().all(|k| k.index != last.index));
    // Listed, so hashed: another account, or none, is another screen.
    let plain = fixture("login_keyboard");
    assert_ne!(screen_digest(&s), screen_digest(&plain));
    assert_ne!(
        screen_digest(&s),
        screen_digest(&with_bar("sam@example.com for acme.example"))
    );
    assert!(compact(&plain).cues.offers.is_empty(), "the key alone");
    // Known to be iOS's own, or not listed at all: nothing is in doubt.
    assert!(c.cues.maybe_offers.is_empty() && compact(&plain).cues.maybe_offers.is_empty());
}

#[test]
fn a_code_is_listed_without_its_digits_anywhere() {
    let s = with_bar(CODE);
    let v = compact_view(&s);
    let c = &v.screen;
    assert_eq!(c.elements.last().unwrap().label, "one-time code");
    assert_eq!(c.cues.offers[0].kind, OfferKind::Code);
    let all = format!("{v:?}\n{}", render(c, 2_000));
    assert!(!all.contains("482913"), "{all}");
    assert!(!String::from_utf8_lossy(&screen_digest_input(&s)).contains("482913"));
    // The same offer with another code is the same screen to Jarvis.
    assert_eq!(
        screen_digest(&s),
        screen_digest(&with_bar("From Messages 111222"))
    );
}

/// Everything a page or an app can draw that looks like the bar and is not where the system
/// draws it.
#[test]
fn nothing_that_only_looks_like_the_bar_is_an_offer() {
    let none = |s: &Screen, what: &str| {
        let v = compact_view(s);
        assert!(v.suggestions.is_empty(), "{what}");
        assert!(v.screen.cues.offers.is_empty(), "{what}");
        assert!(
            !render(&v.screen, 4_000).contains("(offered by iOS)"),
            "{what}"
        );
        // Not known to be iOS's own is not known not to be: a press on what is listed of it
        // is asked about like one that enters a password (Rule P).
        for e in v
            .screen
            .elements
            .iter()
            .filter(|e| e.label.contains("alex"))
        {
            let tap = jarvis_proto::Action::Tap { element: e.index };
            assert!(v.screen.cues.maybe_offers.contains(&e.index), "{what}");
            assert_eq!(
                insert_control(&tap, &v.screen, None),
                Some(RiskCategory::Credential),
                "{what}"
            );
        }
    };
    let button = || {
        UiNode::new(Role::Button, Rect::new(30.0, 300.0, 380.0, 44.0))
            .with_label(PASSWORD)
            .push_child(
                UiNode::new(Role::Image, Rect::new(40.0, 310.0, 13.0, 23.0))
                    .with_identifier("kb-autofill-key"),
            )
    };
    let fake = |frame: Rect| {
        UiNode::new(Role::Other("Other".into()), frame)
            .with_identifier("SystemInputAssistantView")
            .push_child(button())
    };

    // A page's own button, in the app's window.
    let mut page = fixture("login_keyboard");
    page.root.children[0].children.push(button());
    none(&page, "a button in the page");
    assert!(labels(&compact(&page)).contains(&PASSWORD), "it is content");

    // A web page that draws the whole thing, keyboard included, in place of the real one.
    let mut web = fixture("login_keyboard");
    let real = web.root.children.clone();
    let view = UiNode::new(Role::WebView, web.bounds()).with_children(real);
    web.root.children = vec![UiNode::new(Role::Window, web.bounds()).push_child(view)];
    bar(&mut web, &mut |b| {
        edit(b, &mut |x| {
            if x.label.as_deref() == Some("Passwords") {
                x.label = Some(PASSWORD.to_owned());
            }
        })
    });
    none(&web, "a page that draws the keyboard's window");

    // An app that puts a bar of its own beside the real one: two bars, no bar.
    let mut two = with_bar(PASSWORD);
    let last = two.root.children.len() - 1;
    two.root.children[last]
        .children
        .push(fake(Rect::new(0.0, 567.0, 440.0, 44.0)));
    none(&two, "a second bar in the keyboard's window");

    // A window drawn over the keyboard's.
    let mut over = with_bar(PASSWORD);
    let bounds = over.bounds();
    over.root.children.push(UiNode::new(Role::Window, bounds));
    none(&over, "another window over the keyboard's");

    // A bar that is not where the system's is, with its button in it: only its place says so.
    let moved = |frame: Rect| {
        let mut s = with_bar(PASSWORD);
        bar(&mut s, &mut |b| {
            edit(b, &mut |x| {
                x.frame = Rect::new(frame.x + 40.0, frame.y + 2.0, 120.0, 40.0);
            });
            b.frame = frame;
        });
        s
    };
    let real = moved(Rect::new(0.0, 611.0, 440.0, 44.0));
    assert_eq!(compact_view(&real).suggestions.len(), 1, "where iOS has it");
    for (what, frame) in [
        ("higher up", Rect::new(0.0, 300.0, 440.0, 44.0)),
        ("narrower", Rect::new(100.0, 611.0, 200.0, 44.0)),
        ("tall", Rect::new(0.0, 100.0, 440.0, 555.0)),
    ] {
        none(&moved(frame), what);
    }

    // Runner text: what is on the screen can write any structure into it.
    let v = compact_view_unverified(&with_bar(PASSWORD));
    assert!(v.suggestions.is_empty() && v.screen.cues.offers.is_empty());
    assert!(
        !labels(&v.screen).iter().any(|l| l.contains("alex")),
        "the bar stays unread"
    );
}

#[test]
fn a_filled_password_field_says_only_that_it_is_filled() {
    let mut s = fixture("login_keyboard");
    edit(&mut s.root, &mut |x| {
        if x.role == Role::SecureTextField {
            x.filled = Some(77);
            x.value = Some("hunter2".into());
        }
    });
    let v = compact_view(&s);
    let field = v.screen.elements.iter().find(|e| e.secure).unwrap();
    assert!(v.screen.cues.is_filled(field.index));
    assert_eq!(field.value, None);
    let text = render(&v.screen, 2_000);
    assert!(
        text.contains("SecureTextField") && text.contains("(filled)"),
        "{text}"
    );
    assert!(!format!("{v:?}{text}").contains("hunter2"));
    // The mark is for telling two looks apart, not part of an approval.
    let mut t = s.clone();
    edit(&mut t.root, &mut |x| {
        if x.role == Role::SecureTextField {
            x.filled = Some(78);
        }
    });
    assert_eq!(screen_digest(&s), screen_digest(&t));
    assert_ne!(v.input_marks, compact_view(&t).input_marks);
}
