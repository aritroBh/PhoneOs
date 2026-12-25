//! Lines of the tap-point rule that no test noticed when they were broken
//! (docs/TEST-STRENGTH.md): when a tap on a bar's button would land on something drawn over
//! the bar, and when a tap on a card would land on a button inside it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod strength;

use jarvis_proto::{BarNode, Element, Point, Policy, Rect, Role, Size, UiNode};
use jarvis_safety::{
    evaluate_with, point_is_clear, system_bar, tap_spot, Bar, CoveredBy, Decision, Edge,
    ScreenSource, SYSTEM_BAR_MAX_BOTTOM_HEIGHT, SYSTEM_BAR_MIN_CAP, TAP_GRID,
};
use strength::{node, other, page, window, Page, FULL, SIZE};

/// Where a tap on the element with this label goes, or what is in its way.
fn spot(p: &Page, label: &str) -> Result<Point, CoveredBy> {
    tap_spot(p.find(label), &p.screen, Some(&p.tree()), None).map_err(|c| c.by)
}

/// The number of a listed element, as a cover.
fn control(e: &Element) -> CoveredBy {
    CoveredBy::Control(e.index)
}

/// The navigation bar with its Back button.
fn nav_bar() -> UiNode {
    node(
        Role::NavigationBar,
        "",
        [0.0, 59.0, 393.0, 44.0],
        vec![node(Role::Button, "Back", [16.0, 59.0, 44.0, 44.0], vec![])],
    )
}

/// A list that has a button exactly where the bar shows "Back".
fn list_with_buy() -> UiNode {
    page(vec![node(
        Role::Button,
        "Buy",
        [0.0, 50.0, 393.0, 60.0],
        vec![],
    )])
}

/// A page's own content scrolls under the bar: Back is on top. The same list inside a
/// sheet, an alert, a menu or a popover lies over the bar: a tap on Back would buy.
#[test]
fn what_a_sheet_shows_lies_over_the_bar() {
    let under = Page::new(vec![window(vec![nav_bar(), list_with_buy()])]);
    assert!(spot(&under, "Back").is_ok());
    for holder in [
        Role::Sheet,
        Role::Alert,
        other("Menu"),
        other("Popover"),
        other("Dialog"),
    ] {
        let over = Page::new(vec![window(vec![
            nav_bar(),
            node(holder.clone(), "", FULL, vec![list_with_buy()]),
        ])]);
        assert_eq!(
            spot(&over, "Back"),
            Err(control(over.find("Buy"))),
            "{holder:?}"
        );
    }
    // A button of a menu is no menu.
    let item = Page::new(vec![window(vec![
        nav_bar(),
        page(vec![node(
            other("MenuItem"),
            "",
            [0.0, 50.0, 393.0, 60.0],
            vec![node(
                Role::StaticText,
                "Offer",
                [0.0, 50.0, 393.0, 60.0],
                vec![],
            )],
        )]),
    ])]);
    assert!(spot(&item, "Back").is_ok());
}

/// A window the app draws later lies over the bar whatever it holds; one drawn earlier is
/// the page under the bar.
#[test]
fn a_later_window_lies_over_the_bar() {
    let later = Page::new(vec![window(vec![nav_bar()]), window(vec![list_with_buy()])]);
    assert_eq!(spot(&later, "Back"), Err(control(later.find("Buy"))));
    let earlier = Page::new(vec![window(vec![list_with_buy()]), window(vec![nav_bar()])]);
    assert!(spot(&earlier, "Back").is_ok());
}

/// A card that is a button, with another button in it: a tap in the inner one is not a tap
/// on the card, on whichever side of the card it sits. The card's own button (the same
/// frame within a point, no other name) is the card.
#[test]
fn a_button_inside_a_card_is_not_the_card() {
    let card = [16.0, 300.0, 361.0, 80.0];
    let with = |inner: [f64; 4], label: Option<&str>| {
        let mut p = Page::new(vec![window(vec![node(
            Role::Button,
            "Open chat",
            card,
            vec![node(Role::Button, "", inner, vec![])],
        )])]);
        p.nodes.last_mut().unwrap().label = label.map(str::to_owned);
        p
    };
    let press = |p: &Page, inner: [f64; 4]| {
        let middle = Rect::new(inner[0], inner[1], inner[2], inner[3]).center();
        point_is_clear(middle, p.find("Open chat"), &p.screen, Some(&p.tree())).map_err(|c| c.by)
    };
    for inner in [
        [20.0, 300.0, 357.0, 80.0], // starts 4 points further right
        [16.0, 304.0, 361.0, 76.0], // 4 points lower
        [16.0, 300.0, 357.0, 80.0], // ends 4 points earlier
        [16.0, 300.0, 361.0, 76.0], // 4 points higher
        [300.0, 320.0, 60.0, 40.0], // a small one at the right
    ] {
        let p = with(inner, None);
        assert_eq!(press(&p, inner), Err(CoveredBy::Inner(3)), "{inner:?}");
    }
    for inner in [
        [16.8, 300.0, 360.2, 80.0],
        [16.0, 300.8, 361.0, 79.2],
        [16.0, 300.0, 360.2, 80.0],
        [16.0, 300.0, 361.0, 79.2],
    ] {
        for label in [None, Some(" "), Some("open chat")] {
            assert_eq!(
                press(&with(inner, label), inner),
                Ok(()),
                "{inner:?} {label:?}"
            );
        }
        assert_eq!(
            press(&with(inner, Some("Delete chat")), inner),
            Err(CoveredBy::Inner(3)),
            "{inner:?}"
        );
    }
}

/// Two banners meet exactly where the last places to try for a tap lie: a place on the seam
/// belongs to the second one. The button under both cannot be tapped.
#[test]
fn a_button_under_two_banners_that_meet_cannot_be_tapped() {
    let f = [0.0, 300.0, 100.0, 100.0];
    let last = TAP_GRID.iter().map(|(x, _)| *x).fold(0.0, f64::max) * 100.0;
    for (first, second) in [
        (
            [0.0, 300.0, last, 100.0],
            [last, 300.0, 100.0 - last, 100.0],
        ),
        (
            [0.0, 300.0, 100.0, last],
            [0.0, 300.0 + last, 100.0, 100.0 - last],
        ),
    ] {
        let banner = |label, f| node(Role::Button, label, f, vec![]);
        let p = Page::new(vec![window(vec![
            banner("Save", f),
            banner("Sale", first),
            banner("Sale ends today", second),
        ])]);
        assert!(spot(&p, "Save").is_err(), "{second:?}");
    }
}

/// What a system bar is: full width, at an edge, not too tall. In a window so low that a bar
/// is near both edges, the nearer one counts.
#[test]
fn a_bar_sits_at_the_nearer_edge() {
    let bar = |role: &Role, y: f64, height: f64| BarNode {
        node: 1,
        role: role.clone(),
        frame: Rect::new(0.0, y, 393.0, height),
        page: None,
    };
    let tall = SYSTEM_BAR_MAX_BOTTOM_HEIGHT * SIZE.height;
    assert!(tall - 1.0 > SYSTEM_BAR_MIN_CAP);
    let tab = |height: f64| bar(&Role::TabBar, SIZE.height - height, height);
    assert_eq!(
        system_bar(&tab(tall - 1.0), SIZE),
        Some((Bar::Tab, Edge::Bottom))
    );
    assert_eq!(system_bar(&tab(tall + 1.0), SIZE), None);

    let low = Size::new(393.0, 60.0);
    // 50 points high, its middle at 29, 30 (the window's middle) and 31.
    for (y, edge) in [(4.0, Edge::Top), (5.0, Edge::Bottom), (6.0, Edge::Bottom)] {
        assert_eq!(
            system_bar(&bar(&Role::Toolbar, y, 50.0), low),
            Some((Bar::Tool, edge)),
            "{y}"
        );
    }
    for (w, h) in [(0.0, 0.0), (393.0, 0.0), (0.0, 852.0)] {
        assert_eq!(
            system_bar(&bar(&Role::NavigationBar, 0.0, 0.0), Size::new(w, h)),
            None,
            "{w} x {h}"
        );
    }
}

/// "Forward" beside "Back" in a browser's bar turns a page; "Forward" beside a message sends
/// it on. A "Back" that is only a text, or that is not in the bar, does not make it a
/// browser's.
#[test]
fn forward_turns_a_page_only_beside_a_back_button() {
    let bar = |kids: Vec<UiNode>| node(Role::Toolbar, "", [0.0, 770.0, 393.0, 82.0], kids);
    let forward = || node(Role::Button, "Forward", [100.0, 775.0, 60.0, 44.0], vec![]);
    let back = |role: Role, y: f64| node(role, "Back", [16.0, y, 60.0, 44.0], vec![]);
    let asked = |p: &Page| {
        let action = p.tap("Forward");
        let d = evaluate_with(
            &Policy::default(),
            &action,
            &p.screen,
            None,
            ScreenSource::Typed,
            Some(&p.tree()),
            &[],
        );
        matches!(d, Decision::Confirm(_))
    };
    let browser = Page::new(vec![window(vec![
        page(vec![]),
        bar(vec![back(Role::Button, 775.0), forward()]),
    ])]);
    assert!(!asked(&browser));
    for (what, p) in [
        (
            "no Back",
            Page::new(vec![window(vec![page(vec![]), bar(vec![forward()])])]),
        ),
        (
            "a text",
            Page::new(vec![window(vec![
                page(vec![]),
                bar(vec![back(Role::StaticText, 775.0), forward()]),
            ])]),
        ),
        (
            "on the page",
            Page::new(vec![window(vec![
                page(vec![back(Role::Button, 300.0)]),
                bar(vec![forward()]),
            ])]),
        ),
    ] {
        assert!(asked(&p), "{what}");
    }
}
