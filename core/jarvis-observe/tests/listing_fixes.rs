#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! What the listing says of real screens (`docs/reviews/2026-12-24/observe.md`, OBS-1 to
//! OBS-13): each test is driven by the captured tree the finding names. The gate judges what
//! the listing says, so a text that is missing here is a question that is not asked, and a
//! control listed in the wrong place is a tap on something else.

mod common;

use common::ios::{capture, fixture};
use common::*;
use jarvis_observe::{compact, compact_view, diff, screen_digest};
use jarvis_proto::fixtures::{node, text};
use jarvis_proto::{Element, Point, Rect, Role, Screen, UiNode};
use jarvis_safety::{takes_taps, tap_spot, CoveredBy, ScreenTree};

/// The folders with the same probes' captures: iOS 26.5, and iOS 27.2 (what the phone runs).
const BOTH_SYSTEMS: [&str; 2] = ["ios26_probes3", "ios27_probes"];

/// Safari's `confirm()`, `prompt()` and sign-in dialogs.
const JS_CONFIRM: &str = "p6a-safari-page-07-js-confirm-tree";
const JS_PROMPT: &str = "p6a-safari-page-10-js-prompt-tree";
const BASIC_AUTH: &str = "p6b-safari-inputs-13-basic-auth-tree";

/// Applies `f` to every node of `n`'s subtree.
fn edit(n: &mut UiNode, f: &mut impl FnMut(&mut UiNode)) {
    f(n);
    for c in &mut n.children {
        edit(c, f);
    }
}

/// `s` with the words `from` of every label and value replaced by `to`.
fn reworded(s: &Screen, from: &str, to: &str) -> Screen {
    let mut s = s.clone();
    edit(&mut s.root, &mut |n| {
        for t in [&mut n.label, &mut n.value] {
            if let Some(v) = t.as_mut() {
                *v = v.replace(from, to);
            }
        }
    });
    s
}

// ---- OBS-3: the message of Safari's page dialogs --------------------------------------------

/// The message of a page's dialog is `StaticText id=SFDialogViewMessageText`, which has no
/// label and no value: the words are in the text view inside it. They are listed as the text
/// they are (a text, not a field to type into), once, above the dialog's buttons.
#[test]
fn obs3_safari_dialog_messages_are_listed() {
    for (name, message) in [
        (JS_CONFIRM, "Probe confirm text"),
        (JS_PROMPT, "Probe prompt text"),
        (
            BASIC_AUTH,
            "Sign in to 127.0.0.1 Your password will be sent unencrypted.",
        ),
    ] {
        for system in BOTH_SYSTEMS {
            let name = format!("{system}/{name}");
            let c = compact(&capture(&name));
            let listing = compact_text(&c);
            let found: Vec<_> = c.elements.iter().filter(|e| e.label == message).collect();
            assert_eq!(found.len(), 1, "{name}: {message:?} in\n{listing}");
            assert_eq!(found[0].role, Role::StaticText, "{name}\n{listing}");
            assert!(
                found[0].index < by_label(&c, "Cancel").index,
                "{name}\n{listing}"
            );
            // Nothing of it twice, and the text view around the words is no field to type into.
            assert!(
                c.elements.iter().all(|e| e.role != Role::TextView),
                "{name}\n{listing}"
            );
        }
    }
}

/// The listing changes when the dialog's words change (`diff` sees it), as the digest does.
#[test]
fn obs3_another_message_is_another_screen() {
    for system in BOTH_SYSTEMS {
        let one = capture(&format!("{system}/{JS_CONFIRM}"));
        let two = reworded(&one, "Probe confirm text", "Delete your account?");
        assert_ne!(screen_digest(&one), screen_digest(&two));
        let d = diff(&compact(&one), &compact(&two));
        assert!(d.changed, "{system}: {d:?}");
    }
}

/// A text without words of its own around `inside`, as the dialogs draw it.
fn wrapping_text(inside: Vec<UiNode>) -> UiNode {
    UiNode::new(Role::StaticText, r(20.0, 200.0, 353.0, 60.0)).with_children(inside)
}

fn text_view(value: &str) -> UiNode {
    let mut n = UiNode::new(Role::TextView, r(20.0, 200.0, 353.0, 60.0));
    n.value = Some(value.to_owned());
    n
}

/// Each word of a text is said once, whatever is nested in it, and in a row or a button it is
/// part of the row's or the button's label like any other text.
#[test]
fn obs3_a_text_is_read_with_what_is_inside_it() {
    // Paragraphs without a node that says them together; one of them nested twice.
    let paragraphs = || {
        wrapping_text(vec![
            text("Delete your account?", r(20.0, 200.0, 353.0, 20.0)),
            UiNode::new(Role::Other("Other".into()), r(20.0, 220.0, 353.0, 20.0)).with_children(
                vec![text("This cannot be undone.", r(20.0, 220.0, 353.0, 20.0))
                    .with_children(vec![text("cannot be undone", r(40.0, 220.0, 100.0, 20.0))])],
            ),
        ])
    };
    const BOTH: &str = "Delete your account? This cannot be undone.";
    assert_eq!(labels(&compacted(vec![paragraphs()])), [BOTH]);

    let mut cell = UiNode::new(Role::Cell, r(20.0, 200.0, 353.0, 60.0));
    cell.children = vec![paragraphs()];
    let c = compacted(vec![cell]);
    assert_eq!(labels(&c), [BOTH]);
    assert_eq!(c.elements[0].role, Role::Cell);

    // The text view inside the text is no control of the row: the row keeps its words.
    let mut cell = UiNode::new(Role::Cell, r(20.0, 200.0, 353.0, 60.0));
    cell.children = vec![wrapping_text(vec![text_view("Your order\nhas shipped")])];
    let c = compacted(vec![cell]);
    assert_eq!(labels(&c), ["Your order has shipped"]);
    assert_eq!(c.elements[0].role, Role::Cell);

    let mut button = UiNode::new(Role::Button, r(20.0, 200.0, 353.0, 60.0));
    button.children = vec![wrapping_text(vec![text_view("Delete account")])];
    let c = compacted(vec![button]);
    assert_eq!(labels(&c), ["Delete account"]);
    assert_eq!(c.elements[0].role, Role::Button);

    // Its own words come first, and are not said twice.
    let mut own = wrapping_text(vec![text_view("Read our terms"), text_view("and privacy")]);
    own.label = Some("Read our terms".to_owned());
    assert_eq!(
        labels(&compacted(vec![own])),
        ["Read our terms and privacy"]
    );
}

/// What is never shown stays out of it: a secure value, a hidden part, a part drawn nowhere,
/// the position of a scroll bar. A text too long to be searched says its words again rather
/// than losing any.
#[test]
fn obs3_a_text_holds_no_secret_and_loses_nothing() {
    let mut secret = text_view("hunter2");
    secret.secure = true;
    let mut hidden = text_view("off the page");
    hidden.visible = false;
    let mut nowhere = text_view("drawn nowhere");
    nowhere.frame = r(0.0, 0.0, 0.0, 0.0);
    let mut bar = node(
        Role::Other("Other".into()),
        "Vertical scroll bar, 1 page",
        r(360.0, 200.0, 13.0, 60.0),
    );
    bar.value = Some("0%".to_owned());
    let c = compacted(vec![wrapping_text(vec![
        text_view("Sign in"),
        secret,
        hidden,
        nowhere,
        bar,
    ])]);
    assert_eq!(labels(&c), ["Sign in"]);

    let long = "word ".repeat(2_000) + "Delete everything";
    let mut whole = text_view(&long);
    whole.children = vec![text("Delete everything", r(20.0, 240.0, 353.0, 20.0))];
    let c = compacted(vec![wrapping_text(vec![whole])]);
    assert_eq!(c.elements.len(), 1);
    assert!(c.elements[0].label.starts_with(long.trim()));
    assert!(c.elements[0].label.ends_with("Delete everything"));
}

// ---- OBS-1, OBS-2, OBS-4: what gives way does not cover -----------------------------------

/// Where a tap on each listed control of `s` lands, or what takes it.
fn taps(s: &Screen) -> Vec<(Element, Result<Point, String>)> {
    let v = compact_view(s);
    let tree = ScreenTree {
        sources: &v.sources,
        parents: &v.parents,
        ends: &v.ends,
        bars: &v.bars,
        nodes: &v.nodes,
        inputs: &v.inputs,
    };
    let name = |c: CoveredBy| match c {
        CoveredBy::Control(i) => v.screen.elements[(i - 1) as usize].label.clone(),
        CoveredBy::Node(i) | CoveredBy::Inner(i) => v
            .nodes
            .iter()
            .find(|n| n.node == i)
            .and_then(|n| n.label.clone())
            .unwrap_or_default(),
        CoveredBy::Bar(b) => b.name().to_owned(),
        CoveredBy::Keyboard => "the keyboard".to_owned(),
    };
    v.screen
        .elements
        .iter()
        .filter(|e| takes_taps(&e.role))
        .map(|e| {
            let spot = tap_spot(e, &v.screen, Some(&tree), None);
            (e.clone(), spot.map_err(|c| name(c.by)))
        })
        .collect()
}

/// [`taps`] of the first control called `label`.
fn tap(s: &Screen, label: &str) -> Result<Point, String> {
    let all = taps(s);
    let found = all.iter().find(|(e, _)| e.label == label);
    let (_, spot) = found.unwrap_or_else(|| panic!("no control {label:?} in {all:?}"));
    spot.clone()
}

/// `s` with `f` applied to every node `pick` finds; at least one.
fn changed(s: &Screen, pick: impl Fn(&UiNode) -> bool, f: impl Fn(&mut UiNode)) -> Screen {
    let mut s = s.clone();
    let mut found = 0;
    edit(&mut s.root, &mut |n| {
        if pick(n) {
            f(n);
            found += 1;
        }
    });
    assert!(found > 0, "nothing to change");
    s
}

fn has_id(n: &UiNode, id: &str) -> bool {
    n.identifier.as_deref() == Some(id)
}

/// A compact date picker that is open: a calendar, and after it, in the same container, the
/// full-screen control that closes it (`Button "dismiss popup" id=PopoverDismissRegion`).
const DATE_PICKER: &str = "ios26_probes3/p4d-controls-10-compact-date-open-tree";
const REGION: &str = "PopoverDismissRegion";

/// Every day can be chosen, in its middle; the control around the calendar closes it from
/// beside it.
#[test]
fn obs1_every_day_of_the_date_picker_can_be_tapped() {
    let s = capture(DATE_PICKER);
    let calendar = r(83.0, 238.7, 320.0, 332.0);
    let taps = taps(&s);
    let days = taps.iter().filter(|(e, _)| e.label.contains(", January "));
    assert_eq!(days.count(), 31);
    for (e, spot) in &taps {
        let p = spot
            .clone()
            .unwrap_or_else(|by| panic!("{}: {by}", e.label));
        if e.label == "dismiss popup" {
            assert!(!calendar.contains(p), "{p:?}");
        } else {
            assert_eq!(p, e.frame.center(), "{}", e.label);
        }
    }
}

/// The region gives way to its popover and to nothing else, and only a region that is one:
/// an identifier is any app's to set, and a web page's (HTML's `id`).
#[test]
fn obs1_what_the_popover_hides_stays_covered() {
    let s = capture(DATE_PICKER);
    let day = "Friday, January 1";
    assert!(tap(&s, day).is_ok());
    let holds_region = |n: &UiNode| n.children.iter().any(|c| has_id(c, REGION));
    let form = || button("Delete account", 20.0, 700.0, 400.0, 44.0);

    // The form the picker was opened from, in the window behind it.
    let behind = changed(
        &s,
        |n| n.role == Role::Window,
        |n| n.children.insert(0, form()),
    );
    assert_eq!(tap(&behind, "Delete account"), Err("dismiss popup".into()));
    assert!(tap(&behind, day).is_ok());

    // More than the popover beside the region: which of them it lies behind is not known.
    let beside = changed(&s, holds_region, |n| n.children.insert(0, form()));
    assert_eq!(tap(&beside, "Delete account"), Err("dismiss popup".into()));
    assert_eq!(tap(&beside, day), Err("dismiss popup".into()));

    // Not as large as the screen, or with something in it.
    let low = changed(&s, |n| has_id(n, REGION), |n| n.frame.height = 900.0);
    assert_eq!(tap(&low, day), Err("dismiss popup".into()));
    let full = changed(&s, |n| has_id(n, REGION), |n| n.children.push(form()));
    assert_eq!(tap(&full, day), Err("dismiss popup".into()));

    // Inside a web page.
    let page = changed(
        &s,
        |n| n.role == Role::Window,
        |n| {
            let inside = std::mem::take(&mut n.children);
            n.children = vec![UiNode::new(Role::WebView, n.frame).with_children(inside)];
        },
    );
    assert_eq!(tap(&page, day), Err("dismiss popup".into()));
}

/// The system's photo picker, as the host app's tree and as the runner shows it.
const PHOTO_PICKERS: [&str; 2] = [
    "ios26_probes3/p2-pickers-01-photo-picker-tree",
    "ios26_probes3/p2-pickers-04-photo-picker-runner-tree",
];

/// A labelled group from above the picker's bar to the screen's bottom holds the photos, and
/// its notice is in the tree twice: every button is tapped in its middle all the same.
#[test]
fn obs2_the_photo_pickers_buttons_can_be_tapped() {
    for name in PHOTO_PICKERS {
        let s = capture(name);
        let all = taps(&s);
        for label in ["Cancel", "Photos", "Collections", "Close", "Learn More…"] {
            assert!(all.iter().any(|(e, _)| e.label == label), "{name}: {label}");
        }
        for (e, spot) in &all {
            assert_eq!(spot, &Ok(e.frame.center()), "{name}: {}", e.label);
        }
    }
}

/// The group of the picker's photos: what holds its scroll view, and is no bar's.
fn photo_group(n: &UiNode) -> bool {
    n.label.as_deref() == Some("Photos") && n.frame.height > 800.0
}

/// Only the page's own group lies under the bar. A box that holds no page, a popover, and a
/// group beside the bar's container (a sheet over the app) lie over it.
#[test]
fn obs2_what_lies_over_the_bar_still_covers_it() {
    for name in PHOTO_PICKERS {
        let s = capture(name);
        let photos = || Err("Photos".to_owned());
        let popover = changed(&s, photo_group, |n| n.role = Role::Other("Popover".into()));
        assert_eq!(tap(&popover, "Cancel"), photos(), "{name}");

        let in_popover = changed(
            &s,
            |n| n.children.iter().any(photo_group),
            |n| n.role = Role::Other("Popover".into()),
        );
        assert_eq!(tap(&in_popover, "Cancel"), photos(), "{name}");

        let empty = changed(&s, photo_group, |n| n.children.clear());
        assert_eq!(tap(&empty, "Cancel"), photos(), "{name}");

        // The same group again, over everything the bar's container holds.
        let holds_bar = |n: &UiNode| n.children.iter().any(|c| c.role == Role::NavigationBar);
        let over = changed(
            &s,
            |n| n.children.iter().any(holds_bar),
            |n| {
                let mut group = None;
                for c in &mut n.children {
                    edit(c, &mut |c| {
                        if photo_group(c) {
                            group = Some(c.clone());
                        }
                    });
                }
                n.children.push(group.unwrap());
            },
        );
        assert_eq!(tap(&over, "Cancel"), photos(), "{name}");
    }
}

/// A second copy is the first one again only where the two agree: a button that only the
/// second one has, or a second one that says something else, lies over the first.
#[test]
fn obs2_a_group_that_says_something_else_is_no_copy() {
    for name in PHOTO_PICKERS {
        let s = capture(name);
        let notice = |n: &UiNode| {
            n.label
                .as_deref()
                .is_some_and(|l| l.starts_with("Private Access to Photos"))
        };
        let nth = std::cell::Cell::new(0);
        let second = |n: &UiNode| notice(n) && nth.replace(nth.get() + 1) % 2 == 1;
        let more = changed(&s, second, |n| {
            n.children.push(button(
                "Allow Access to All Photos",
                380.0,
                154.0,
                60.0,
                38.0,
            ));
        });
        assert_eq!(
            tap(&more, "Close"),
            Err("Allow Access to All Photos".into()),
            "{name}"
        );
        nth.set(0);
        let other = changed(&s, second, |n| n.label = Some("Share all photos?".into()));
        assert_eq!(
            tap(&other, "Close"),
            Err("Share all photos?".into()),
            "{name}"
        );
    }
}

/// Safari's page of links and buttons, in its web view.
const PAGE: &str = "ios26_probes3/p6a-safari-page-01-page-tree";

/// iOS's scroll indicator is a strip 30 points wide along the page's edge (`{{407, 62},
/// {30, 832}}`), listed whether it is drawn or not. It takes no tap from the page.
#[test]
fn obs4_a_small_button_at_the_edge_of_a_page_is_tapped_in_its_middle() {
    let s = capture(PAGE);
    for (label, f) in [
        ("More options", r(404.0, 560.0, 24.0, 24.0)),
        // Under the horizontal one, along the bottom.
        ("Imprint", r(200.0, 928.0, 60.0, 16.0)),
    ] {
        let with = changed(
            &s,
            |n| n.label.as_deref() == Some("Probe3 web"),
            |n| n.children.push(node(Role::Button, label, f)),
        );
        assert_eq!(tap(&with, label), Ok(f.center()), "{label}");
    }
}

/// The indicator of another scroll view, one drawn over the page, covers what the page has
/// there: that view does.
#[test]
fn obs4_the_indicator_of_a_list_over_the_page_covers_the_page() {
    let mut bar = node(
        Role::Other("Other".into()),
        "Vertical scroll bar, 2 pages",
        r(340.0, 300.0, 30.0, 200.0),
    );
    bar.value = Some("0%".to_owned());
    let list = |bar: UiNode| {
        UiNode::new(Role::ScrollView, r(100.0, 300.0, 270.0, 200.0)).with_children(vec![bar])
    };
    let under = button("Delete chat", 344.0, 380.0, 22.0, 22.0);
    let page = UiNode::new(Role::ScrollView, IPHONE_SIZE.to_rect()).with_children(vec![under]);
    let s = app_screen(vec![page, list(bar)]);
    assert_eq!(
        tap(&s, "Delete chat"),
        Err("Vertical scroll bar, 2 pages".into())
    );
}

// ---- Controls inside a listed element (rest of OBS-1, OBS-20, OBS-21) ------------------------

/// What the listing says of each control: its label and its value.
fn controls(s: &Screen) -> Vec<(Role, String, String)> {
    let c = compact(s);
    let all = c.elements.into_iter().filter(|e| takes_taps(&e.role));
    all.map(|e| (e.role, e.label, e.value.unwrap_or_default()))
        .collect()
}

/// The number of controls listed as `role` "`label`".
fn count(s: &Screen, role: &Role, label: &str) -> usize {
    let all = controls(s);
    all.iter()
        .filter(|(r, l, _)| r == role && l == label)
        .count()
}

/// The calendar's bar is a button "Month" that holds the ones that turn it. They were not
/// listed, so only a day of the month on show could be chosen.
#[test]
fn obs1_the_calendar_can_be_turned_to_another_month() {
    let s = capture(DATE_PICKER);
    for (label, x, width) in [
        ("Month", 83.0, 320.0),
        ("Show year picker", 99.0, 131.7),
        ("Previous Month", 314.3, 43.3),
        ("Next Month", 357.7, 43.3),
    ] {
        assert_eq!(count(&s, &Role::Button, label), 1, "{label}");
        let p = tap(&s, label).unwrap_or_else(|by| panic!("{label}: {by}"));
        assert!((p.x - (x + width / 2.0)).abs() < 1.0, "{label}: {p:?}");
        assert!((p.y - 273.5).abs() < 1.0, "{label}: {p:?}");
    }
}

/// A stepper is a button with its name that holds the two that change it.
#[test]
fn a_steppers_buttons_can_be_tapped() {
    let s = capture("ios26_probes/controls");
    for (label, x) in [
        ("Probe count 3, Decrement", 329.5),
        ("Probe count 3, Increment", 376.5),
    ] {
        let p = tap(&s, label).unwrap_or_else(|by| panic!("{label}: {by}"));
        assert_eq!((p.x, p.y.round()), (x, 824.0), "{label}");
    }
}

/// Safari's bar in landscape: the address is a button filled by a text field of the same
/// name, with two buttons in it; each tab is a button with a title and, on the one that is
/// open, a button to close it.
#[test]
fn obs20_the_address_in_landscape_can_be_tapped() {
    let s = capture("ios26_probes3/p7-landscape-04-landscape-after-tree");
    let p = tap(&s, "Address").expect("the address");
    assert!(p.x > 340.0 && p.x < 620.0, "beside its two buttons: {p:?}");
    let all = controls(&s);
    let fields = all.iter().filter(|(r, _, _)| *r == Role::TextField);
    let fields: Vec<_> = fields.map(|(_, l, _)| l.as_str()).collect();
    assert_eq!(fields, ["Probe mirror"], "the page's field and no title");
    for label in ["Page Menu", "Reload Page", "Close"] {
        assert_eq!(count(&s, &Role::Button, label), 1, "{label} in {all:?}");
    }
    let tabs = all.iter().filter(|(_, l, _)| l.is_empty());
    let tabs: Vec<_> = tabs.map(|(_, _, v)| v.as_str()).collect();
    assert_eq!(
        tabs,
        [
            "",
            "Start Page",
            "Received",
            "Probe3 web",
            "Received",
            "127.0.0.1",
            "Probe3 web"
        ]
    );
}

/// Only a field that fills the button around it is that button's title. Any other one is a
/// field of its own: listed, and it keeps the button's taps off itself.
#[test]
fn obs20_a_field_beside_other_things_in_a_button_is_no_title() {
    let area = r(20.0, 200.0, 353.0, 100.0);
    let wrapped = |field: Rect| {
        let mut input = UiNode::new(Role::TextField, field);
        input.placeholder = Some("Card number".into());
        app_screen(vec![
            node(Role::Button, "Payment", area).with_children(vec![input])
        ])
    };
    let title = wrapped(area);
    assert_eq!(controls(&title).len(), 1);
    assert_eq!(tap(&title, "Payment"), Ok(area.center()));

    let field = r(60.0, 220.0, 280.0, 60.0);
    let form = wrapped(field);
    let labels: Vec<_> = controls(&form).into_iter().map(|c| c.1).collect();
    assert_eq!(labels, ["Payment", "Card number"]);
    assert_eq!(tap(&form, "Card number"), Ok(field.center()));
    let beside = tap(&form, "Payment").expect("room beside the field");
    assert!(area.contains(beside) && !field.contains(beside));
}

/// iOS reports the "Dictate" of Settings' search field twice, at the same place.
#[test]
fn obs2_a_control_a_search_field_reports_twice_can_be_tapped() {
    let s = fixture("settings_root");
    assert_eq!(count(&s, &Role::Button, "Dictate"), 1);
    let p = tap(&s, "Dictate").expect("nothing over it");
    assert_eq!((p.x.round(), p.y), (382.0, 904.0));
    // The second one elsewhere, under another name, is something else over the first.
    let mut first = true;
    let mut other = s.clone();
    edit(&mut other.root, &mut |n| {
        if n.label.as_deref() == Some("Dictate") && !std::mem::take(&mut first) {
            n.label = Some("Clear".into());
        }
    });
    assert_eq!(tap(&other, "Dictate"), Err("Clear".into()));
}

/// The wrapper around a control and the control are one.
#[test]
fn a_control_the_tree_reports_twice_is_listed_once() {
    let s = capture("ios26_probes/controls");
    assert_eq!(count(&s, &Role::Switch, "Probe switch"), 1);
    let switches = controls(&s);
    let switches = switches.iter().filter(|(r, _, _)| *r == Role::Switch);
    for (_, label, _) in switches {
        assert!(!label.is_empty());
    }
    // Under another role it is a second one only when it says more: a row's switch says
    // whether it is on.
    let row = |inner: UiNode| {
        app_screen(vec![node(
            Role::Button,
            "Wi-Fi",
            r(0.0, 100.0, 393.0, 50.0),
        )
        .with_children(vec![inner])])
    };
    let link = row(node(Role::Link, "Wi-Fi", r(0.0, 100.0, 393.0, 50.0)));
    assert_eq!(controls(&link).len(), 1);
    let mut switch = node(Role::Switch, "Wi-Fi", r(330.0, 110.0, 51.0, 31.0));
    switch.value = Some("1".into());
    let on = row(switch);
    assert_eq!(
        controls(&on),
        [
            (Role::Button, "Wi-Fi".into(), String::new()),
            (Role::Switch, "Wi-Fi".into(), "1".into())
        ]
    );
    assert_eq!(tap(&on, "Wi-Fi"), Ok(Point::new(196.5, 125.0)));
}

/// What holds a control need not be one.
#[test]
fn obs21_controls_inside_a_picture_or_a_sentence_are_listed() {
    let area = r(20.0, 200.0, 353.0, 100.0);
    let banner = node(Role::Image, "Banner", area)
        .with_children(vec![button("Close ad", 330.0, 205.0, 30.0, 30.0)]);
    let sentence = text(
        "By continuing you accept the Terms",
        r(20.0, 400.0, 300.0, 20.0),
    )
    .with_children(vec![node(Role::Link, "Terms", r(200.0, 400.0, 40.0, 20.0))]);
    let in_row = node(Role::Cell, "", r(0.0, 500.0, 393.0, 60.0)).with_children(vec![text(
        "Read the Terms",
        r(20.0, 510.0, 120.0, 20.0),
    )
    .with_children(vec![node(Role::Link, "Terms", r(90.0, 510.0, 40.0, 20.0))])]);
    let c = compact(&app_screen(vec![banner, sentence, in_row]));
    let listed: Vec<_> = c.elements.iter().map(|e| (&e.role, &*e.label)).collect();
    assert_eq!(
        listed,
        [
            (&Role::Image, "Banner"),
            (&Role::Button, "Close ad"),
            (&Role::StaticText, "By continuing you accept the Terms"),
            (&Role::Link, "Terms"),
            (&Role::Cell, "Read the Terms"),
            (&Role::Link, "Terms"),
        ]
    );
}

/// A control inside another one says what it is by what it shows: a label, a value, a
/// picture. One that shows nothing is not listed; it still keeps taps meant for the card off
/// itself. (iOS puts a hidden-away `DeleteButton` on every app icon.)
#[test]
fn a_control_without_words_inside_a_card_is_not_listed() {
    let area = r(20.0, 200.0, 353.0, 100.0);
    let title = || text("Wool socks", r(30.0, 210.0, 90.0, 20.0));
    let card = |inner: UiNode| {
        app_screen(vec![
            node(Role::Button, "Wool socks", area).with_children(vec![title(), inner])
        ])
    };
    let at = r(300.0, 220.0, 60.0, 60.0);
    let labels = |s: &Screen| {
        let c = compact(s);
        c.elements.into_iter().map(|e| e.label).collect::<Vec<_>>()
    };
    let named = card(node(Role::Button, "Buy now $25.00", at));
    assert_eq!(labels(&named), ["Wool socks", "Buy now $25.00"]);
    let symbol =
        card(UiNode::new(Role::Button, at).with_children(vec![node(Role::Image, "trash", at)]));
    assert_eq!(labels(&symbol), ["Wool socks", "trash"]);

    let middle = r(170.0, 230.0, 50.0, 50.0);
    let mut silent = UiNode::new(Role::Button, middle);
    silent.identifier = Some("DeleteButton".into());
    let silent = card(silent);
    assert_eq!(labels(&silent), ["Wool socks"]);
    let beside = tap(&silent, "Wool socks").expect("room beside it");
    assert!(area.contains(beside) && !middle.contains(beside));
}
