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
use jarvis_observe::{compact, compact_view, diff, render, role_name, screen_digest, CompactView};
use jarvis_proto::fixtures::{node, text};
use jarvis_proto::{
    Action, CompactScreen, Element, Point, Rect, RiskCategory, Role, Screen, UiNode,
};
use jarvis_safety::{
    classify, control_at, point_is_clear, takes_taps, tap_spot, CoveredBy, ScreenTree,
};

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
    let tree = tree_of(&v);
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
        CoveredBy::OutOfView => "out of view".to_owned(),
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

fn tree_of(v: &CompactView) -> ScreenTree<'_> {
    ScreenTree {
        sources: &v.sources,
        parents: &v.parents,
        ends: &v.ends,
        bars: &v.bars,
        nodes: &v.nodes,
        inputs: &v.inputs,
    }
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

/// The words of iOS's indicators are those of the phone's language. They are known by their
/// shape: a strip with a bar 3 points thick along its edge, the number of pages in the label
/// and the position as value.
#[test]
fn obs4_an_indicator_is_known_in_any_language() {
    let german = |s: &Screen| {
        let up = reworded(
            s,
            "Vertical scroll bar, 1 page",
            "Vertikaler Balken, 1 Seite",
        );
        reworded(
            &up,
            "Horizontal scroll bar, 1 page",
            "Horizontaler Balken, 1 Seite",
        )
    };
    let f = r(404.0, 560.0, 24.0, 24.0);
    let s = changed(
        &german(&capture(PAGE)),
        |n| n.label.as_deref() == Some("Probe3 web"),
        |n| n.children.push(node(Role::Button, "Mehr", f)),
    );
    assert_eq!(tap(&s, "Mehr"), Ok(f.center()));
    // "More below" and "more above" come from it too.
    let long = fixture("long_list_scrolled");
    let there = reworded(
        &long,
        "Vertical scroll bar, 6 pages",
        "Vertikaler Balken, 6 Seiten",
    );
    assert_ne!(screen_digest(&long), screen_digest(&there));
    assert_eq!(compact(&long).cues, compact(&there).cues);
    assert!(compact(&there).cues.more_below && compact(&there).cues.more_above);
}

/// Sets the value and the bar's frame of each indicator with `label`.
fn at(s: &Screen, label: &str, value: &str, bar: Option<Rect>) -> Screen {
    let found = std::cell::Cell::new(0);
    let is = |n: &UiNode| n.label.as_deref() == Some(label);
    let s = changed(s, is, |n| {
        found.set(found.get() + 1);
        n.value = Some(value.to_owned());
        if let Some(f) = bar {
            n.children[0].frame = f;
        }
    });
    assert!(found.get() > 0, "{label}");
    s
}

/// An approval holds as long as nothing the owner sees changes. The position of a list is
/// left out of what it is checked against, in the number format of any region.
#[test]
fn obs13_the_position_of_a_list_voids_no_approval_in_any_region() {
    let label = "Vertical scroll bar, 1 page";
    let s = capture("ios26_probes3/p10-german-01-symbols-tree");
    let digest = screen_digest(&s);
    for value in [
        "0\u{a0}%",
        "1\u{a0}%",
        "2 %",
        "%3",
        "4\u{202f}%",
        "\u{665}\u{66a}",
        "100%",
    ] {
        let moved = at(&s, label, value, None);
        assert_eq!(screen_digest(&moved), digest, "{value:?}");
    }
    for value in ["$1", "1", "%", "1000%", "1% off", "-1%", "1%2%"] {
        let other = at(&s, label, value, None);
        assert_ne!(screen_digest(&other), digest, "{value:?}");
    }
}

/// Nor does the bar in the indicator, which iOS moves about while nothing scrolls: captured
/// at `0%` of Spotlight's results, once 712 points long at the top (`spotlight_search_key`),
/// once 178 at the bottom (`spotlight_settings`).
#[test]
fn obs13_the_bar_of_an_indicator_voids_no_approval() {
    let label = "Vertical scroll bar, 2 pages";
    let s = capture("ios26_probes/spotlight_settings");
    let bar = |f: Rect| at(&s, label, "0%", Some(f));
    let there = bar(r(434.0, 58.7, 3.0, 712.3));
    assert_eq!(screen_digest(&s), screen_digest(&there));
    assert_eq!(compact(&s), compact(&there));
    // Anything else in there is looked at: another node, words, a thicker one.
    let one = changed(
        &s,
        |n| n.label.as_deref() == Some(label),
        |n| {
            n.children[0].label = Some("Pay $5".into());
        },
    );
    let two = changed(
        &one,
        |n| n.label.as_deref() == Some("Pay $5"),
        |n| {
            n.label = Some("Pay $500".into());
        },
    );
    assert_ne!(screen_digest(&s), screen_digest(&one));
    assert_ne!(screen_digest(&one), screen_digest(&two));
    let thick = bar(r(407.0, 58.7, 30.0, 712.3));
    let moved = bar(r(407.0, 68.7, 30.0, 702.3));
    assert_ne!(screen_digest(&thick), screen_digest(&moved));
}

/// What shows a percentage of its own is content: a download, a charge.
#[test]
fn obs13_a_progress_bar_is_no_indicator() {
    let progress = |value: &str, role: &str, label: &str| {
        let fill = UiNode::new(Role::Other("Other".into()), r(20.0, 221.0, 90.0, 3.0));
        let mut n = node(Role::Other(role.into()), label, r(20.0, 200.0, 300.0, 24.0))
            .with_children(vec![fill]);
        n.value = Some(value.to_owned());
        app_screen(vec![n])
    };
    for (role, label) in [
        ("Other", "Downloading"),
        ("Other", "File 3 of 10"),
        ("ProgressIndicator", "File 3"),
    ] {
        let (a, b) = (progress("50%", role, label), progress("51%", role, label));
        assert_ne!(screen_digest(&a), screen_digest(&b), "{role} {label}");
        assert!(diff(&compact(&a), &compact(&b)).changed, "{role} {label}");
        assert_eq!(listed(&a), [format!("Other {label} = 50%")]);
    }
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

// ---- OBS-8, OBS-18, OBS-22: the words of rows and groups -------------------------------------

/// Everything `s` lists: the role, the words, and the value after an equals sign.
fn listed(s: &Screen) -> Vec<String> {
    let c = compact(s);
    let line = |e: Element| {
        let value = e.value.map(|v| format!(" = {v}")).unwrap_or_default();
        format!("{} {}{value}", role_name(&e.role), e.label)
    };
    c.elements.into_iter().map(line).collect()
}

fn group(words: &str, frame: Rect, inside: Vec<UiNode>) -> UiNode {
    node(Role::Other("Other".into()), words, frame).with_children(inside)
}

fn row(y: f64, inside: Vec<UiNode>) -> UiNode {
    UiNode::new(Role::Cell, r(0.0, y, 393.0, 80.0)).with_children(inside)
}

/// A row without a label, a text or a picture disappeared with everything in it.
#[test]
fn obs8_a_row_is_listed_with_what_is_in_it() {
    // iOS combines a row's content into one element (`.accessibilityElement(children:
    // .ignore)` with a label).
    let steps = || group("Steps, 8,432", r(16.0, 110.0, 300.0, 40.0), Vec::new());
    assert_eq!(
        listed(&app_screen(vec![row(100.0, vec![steps()])])),
        ["Cell Steps, 8,432"]
    );
    let mut named = row(100.0, vec![steps()]);
    named.identifier = Some("row.steps".into());
    assert_eq!(listed(&app_screen(vec![named])), ["Cell Steps, 8,432"]);
    // Beside a text, it says more.
    let sleep = label("Sleep", 16.0, 110.0);
    let night = group("7 hr 12 min", r(200.0, 110.0, 100.0, 20.0), Vec::new());
    assert_eq!(
        listed(&app_screen(vec![row(100.0, vec![sleep, night])])),
        ["Cell Sleep, 7 hr 12 min"]
    );
    // The identifier names a row that shows nothing to read, and only that.
    let mut empty = row(100.0, Vec::new());
    empty.identifier = Some("row.sleep".into());
    assert_eq!(listed(&app_screen(vec![empty])), ["Cell row.sleep"]);
    let mut outer = row(
        100.0,
        vec![node(Role::Cell, "Rain", r(0.0, 100.0, 200.0, 80.0))],
    );
    outer.identifier = Some("row.weather".into());
    assert_eq!(listed(&app_screen(vec![outer])), ["Cell Rain"]);
}

/// Two orders, each a labelled row with the same button: the button's line names its order.
#[test]
fn obs19_the_words_of_a_labelled_row_name_its_button() {
    let order = |words: &str, y: f64| {
        let mut n = row(y, vec![button("Buy again", 270.0, y + 18.0, 100.0, 44.0)]);
        n.label = Some(words.to_owned());
        n
    };
    let c = compact(&app_screen(vec![
        order("Desk lamp, delivered", 100.0),
        order("Two kettles, on the way", 180.0),
    ]));
    let named: Vec<&str> = (c.elements.iter())
        .filter(|e| e.label == "Buy again")
        .filter_map(|e| c.get(c.cues.row_name_of(e.index)?))
        .map(|e| e.label.as_str())
        .collect();
    assert_eq!(named, ["Desk lamp, delivered", "Two kettles, on the way"]);
}

/// The cards of a shelf (a table row that holds a horizontal list): each is listed, and a
/// tap on one lands on it. They were not listed at all, or as one element whose middle is
/// whichever card stands there.
#[test]
fn obs18_a_shelf_of_cards_is_a_card_each() {
    let titles = ["Blue", "Kind of Blue", "Thriller"];
    let at = |i: usize| r(16.0 + 120.0 * i as f64, 120.0, 110.0, 50.0);
    let shelf = |card: &dyn Fn(&str, Rect) -> UiNode| {
        let cards = titles.iter().enumerate().map(|(i, t)| card(t, at(i)));
        UiNode::new(Role::CollectionView, r(0.0, 115.0, 393.0, 60.0)).with_children(cards.collect())
    };
    let labelled = shelf(&|t, f| node(Role::Cell, t, f));
    let shown = shelf(&|t, f| {
        UiNode::new(Role::Cell, f).with_children(vec![text(t, r(f.x + 5.0, 130.0, 90.0, 20.0))])
    });
    let cards = titles.map(|t| format!("Cell {t}"));
    for shelf in [labelled, shown] {
        assert_eq!(
            listed(&app_screen(vec![row(100.0, vec![shelf.clone()])])),
            cards
        );
        let heading = label("Recently played", 16.0, 95.0);
        let s = app_screen(vec![row(90.0, vec![heading, shelf])]);
        let all = listed(&s);
        assert_eq!(all[0], "StaticText Recently played");
        assert_eq!(all[1..], cards);
        for (i, t) in titles.iter().enumerate() {
            assert_eq!(tap(&s, t), Ok(at(i).center()), "{t}");
        }
    }
}

/// A group's own words are listed when nothing in it says them: an amount beside a picture, a
/// question around its buttons.
#[test]
fn obs22_the_words_of_a_group_are_listed() {
    let area = r(20.0, 200.0, 353.0, 100.0);
    let picture = || UiNode::new(Role::Image, r(30.0, 210.0, 40.0, 40.0));
    let total = group("Total $49.99, 3 items", area, vec![picture()]);
    assert_eq!(
        listed(&app_screen(vec![total])),
        ["Other Total $49.99, 3 items"]
    );
    let ok = || button("OK", 300.0, 250.0, 60.0, 40.0);
    let asks = group("Delete your account?", area, vec![ok()]);
    assert_eq!(
        listed(&app_screen(vec![asks])),
        ["Other Delete your account?", "Button OK"]
    );
    // An alert whose title is in no text: a text on it.
    let alert = node(Role::Alert, "Delete your account?", area).with_children(vec![ok()]);
    assert_eq!(
        listed(&app_screen(vec![alert])),
        ["StaticText Delete your account?", "Button OK"]
    );
    // What is in it says it, whole or in the parts iOS joined: nothing twice.
    let parts = || vec![label("Total", 30.0, 210.0), label("$49.99", 200.0, 210.0)];
    for words in ["Total, $49.99", "total,  $49.99", "Total"] {
        let said = group(words, area, parts());
        assert_eq!(
            listed(&app_screen(vec![said])),
            ["StaticText Total", "StaticText $49.99"],
            "{words}"
        );
    }
    // The group says more than all in it: it is one thing.
    let more = "Total, $49.99, due today";
    let more = group(more, area, parts());
    assert_eq!(
        listed(&app_screen(vec![more])),
        ["Other Total, $49.99, due today"]
    );
    // Two around each other say it once.
    let twice = group(
        "Total $49.99",
        area,
        vec![group("Total $49.99", area, vec![picture()])],
    );
    assert_eq!(listed(&app_screen(vec![twice])), ["Other Total $49.99"]);
}

/// The photo picker's notice has its text on the group around its two buttons.
#[test]
fn obs22_the_photo_pickers_notice_is_listed() {
    let s = capture("ios26_probes3/p2-pickers-01-photo-picker-tree");
    let all = listed(&s);
    let notice = "Other Private Access to Photos, Your photo library is shown here, but ";
    let found: Vec<_> = all.iter().filter(|l| l.starts_with(notice)).collect();
    assert_eq!(found.len(), 1, "{all:#?}");
}

/// A web page's drop-down holds an empty hidden node on iOS 27, and its date input a text
/// with the date: the first one disappeared, the second one lost its name.
#[test]
fn a_pages_drop_down_and_date_input_are_listed_alike_on_both_systems() {
    for system in BOTH_SYSTEMS {
        let s = capture(&format!("{system}/p6a-safari-page-01-page-tree"));
        let all = listed(&s);
        for line in [
            "Other Probe select = Beta",
            "Other Probe date = Nov 25, 2026",
        ] {
            let n = all.iter().filter(|l| *l == line).count();
            assert_eq!(n, 1, "{system}: {line} in {all:#?}");
        }
        assert!(!all.iter().any(|l| l == "StaticText Nov 25, 2026"));
    }
}

/// A group that holds a control, shown or not, is never folded into its words: the control
/// is listed as soon as it is shown, and keeps its identity.
#[test]
fn obs22_a_group_never_hides_what_it_holds() {
    let area = r(20.0, 200.0, 353.0, 100.0);
    let field = |y: f64| node(Role::TextField, "Name", r(30.0, y, 200.0, 40.0));
    let form = |y: f64| app_screen(vec![group("Contact form", area, vec![field(y)])]);
    assert_eq!(
        listed(&form(230.0)),
        ["Other Contact form", "TextField Name"]
    );
    assert_eq!(listed(&form(2000.0)), ["Other Contact form"]);
    let print = |s: &Screen| compact_view(s).inputs[0].fingerprint;
    assert!(print(&form(230.0)).is_some());
    assert_eq!(print(&form(230.0)), print(&form(2000.0)));
}

// ---- OBS-9, OBS-11, OBS-12: pickers and states -----------------------------------------------

/// The captured screens with a wheel picker for a time.
const WHEELS: [&str; 2] = [
    "ios26_probes3/p4d-controls-09-controls-values-tree",
    "ios26_probes3/p4d-controls-12-controls-selection-tree",
];

/// iOS reports the wheels taller than their picker: they stood before the label over it, and
/// with two pickers on a form each label read as the next one's heading.
#[test]
fn obs11_a_pickers_label_comes_before_its_wheels() {
    for name in WHEELS {
        let s = capture(name);
        let c = compact(&s);
        let label = by_label(&c, "Probe wheel time").index;
        let wheels: Vec<_> = c
            .elements
            .iter()
            .filter(|e| e.role == Role::Picker)
            .collect();
        assert_eq!(wheels.len(), 3, "{name}");
        for (i, w) in wheels.iter().enumerate() {
            assert_eq!(w.index, label + 1 + i as u32, "{name}");
            assert_eq!(w.frame.height.round(), 216.0, "{name}");
        }
    }
}

/// Nor do the wheels cover what stands right under the picker.
#[test]
fn obs11_a_button_right_under_a_picker_can_be_tapped() {
    let s = capture(WHEELS[0]);
    let f = r(110.0, 660.0, 180.0, 26.0);
    let is_row = |n: &UiNode| {
        n.role == Role::Cell && (n.children.iter()).any(|c| contains(c, "Probe wheel time"))
    };
    let with = changed(&s, is_row, |n| {
        n.children.push(node(Role::Button, "Set time", f))
    });
    assert_eq!(tap(&with, "Set time"), Ok(f.center()));
    // On the picker itself they do.
    let on = r(110.0, 560.0, 180.0, 26.0);
    let with = changed(&s, is_row, |n| {
        n.children.push(node(Role::Button, "Now", on))
    });
    assert_eq!(
        tap(&with, "Now"),
        Err(String::new()),
        "by a wheel without a name"
    );
}

fn contains(n: &UiNode, label: &str) -> bool {
    n.label.as_deref() == Some(label) || n.children.iter().any(|c| contains(c, label))
}

/// A wheel has no name of its own: two pickers at "Two" looked the same.
#[test]
fn obs12_a_wheel_has_its_pickers_name() {
    let s = capture("ios26_probes/controls");
    let wheels = |s: &Screen| -> Vec<String> {
        let all = listed(s).into_iter();
        all.filter(|l| l.contains("robe choice") || l.starts_with("Picker"))
            .collect()
    };
    // The three wheels of the date keep their silence: which is which, their values say.
    assert_eq!(
        wheels(&s),
        [
            "Picker Probe choice = Two",
            "Picker  = January",
            "Picker  = 15",
            "Picker  = 2027"
        ]
    );
    // Without a label, what the app calls it.
    let bare = changed(
        &s,
        |n| n.label.as_deref() == Some("Probe choice"),
        |n| n.label = None,
    );
    assert_eq!(wheels(&bare)[0], "Picker probe.controls.picker = Two");
}

/// Spotlight's rows that switch a setting have their state on a node inside.
#[test]
fn obs9_a_row_has_the_state_that_is_shown_in_it() {
    let s = capture("ios26_probes/spotlight_settings_134");
    let all = listed(&s);
    for row in ["Cell Silent Mode = 0", "Cell Always On Display = 1"] {
        assert!(all.iter().any(|l| l == row), "{row} in {all:#?}");
    }
    let on = changed(
        &s,
        |n| n.label.as_deref() == Some("Silent Mode") && n.value.is_some(),
        |n| n.value = Some("1".into()),
    );
    assert_ne!(screen_digest(&s), screen_digest(&on));
    assert!(diff(&compact(&s), &compact(&on)).changed);
}

/// A text's value is part of it where it says something else than its label.
#[test]
fn obs9_a_text_is_listed_with_its_value() {
    let balance = |value: &str| {
        let mut t = label("Balance", 16.0, 110.0);
        t.value = Some(value.to_owned());
        t
    };
    let alone = |value: &str| app_screen(vec![balance(value)]);
    assert_eq!(listed(&alone("$42.00")), ["StaticText Balance $42.00"]);
    assert_eq!(listed(&alone("balance")), ["StaticText Balance"]);
    assert!(diff(&compact(&alone("$42.00")), &compact(&alone("$41.00"))).changed);
    let in_row = app_screen(vec![row(100.0, vec![balance("$42.00")])]);
    assert_eq!(listed(&in_row), ["Cell Balance $42.00"]);
    // Not a secret one.
    let mut secret = balance("4417");
    secret.secure = true;
    assert_eq!(listed(&app_screen(vec![secret])), ["StaticText Balance"]);
}

// ---- OBS-5: a text that says what a control beside it says -----------------------------------

/// SwiftUI's shape of a stack, in the app's web view screen: a text and buttons in one node.
const STACK: &str = "ios26_probes3/p6c-webview-01-webview-tree";

/// The display over a calculator's keys, and the choice above the languages to choose from,
/// were not listed, and a key that worked read as "nothing changed on screen".
#[test]
fn obs5_a_text_beside_a_button_with_the_same_words_is_listed() {
    let stack = |shown: &str, keys: &[&str]| {
        let s = capture(STACK);
        let is = |n: &UiNode| {
            n.children
                .iter()
                .any(|c| c.label.as_deref() == Some("Host chrome"))
        };
        changed(&s, is, |n| {
            n.children = vec![text(shown, r(20.0, 70.0, 400.0, 30.0))];
            for (i, k) in keys.iter().enumerate() {
                n.children
                    .push(button(k, 20.0 + 60.0 * i as f64, 110.0, 50.0, 40.0));
            }
        })
    };
    for (keys, before, after) in [
        (["0", "5", "7"], "0", "5"),
        (["English", "German", "French"], "English", "German"),
    ] {
        let (a, b) = (stack(before, &keys), stack(after, &keys));
        for (s, shown) in [(&a, before), (&b, after)] {
            let text = format!("StaticText {shown}");
            assert_eq!(
                listed(s).iter().filter(|l| **l == text).count(),
                1,
                "{shown}"
            );
        }
        assert!(
            diff(&compact(&a), &compact(&b)).changed,
            "{before} -> {after}"
        );
    }
}

/// The title of a button, reported beside it at the same place, is said once; so is that of
/// a switch, wherever it stands.
#[test]
fn obs5_a_title_is_said_once() {
    let title = |role: Role, f: Rect| {
        listed(&app_screen(vec![UiNode::new(
            Role::Other("Other".into()),
            r(16.0, 100.0, 361.0, 44.0),
        )
        .with_children(vec![
            text("Wi-Fi", r(20.0, 110.0, 60.0, 20.0)),
            node(role, "Wi-Fi", f),
        ])]))
        .len()
    };
    let (row, aside) = (r(16.0, 100.0, 361.0, 44.0), r(300.0, 108.0, 63.0, 28.0));
    assert_eq!(title(Role::Button, row), 1);
    assert_eq!(title(Role::Button, aside), 2);
    assert_eq!(title(Role::Switch, row), 1);
    assert_eq!(title(Role::Switch, aside), 1);
    assert_eq!(title(Role::TextField, aside), 1);
}

/// Where `clear` taps the field that holds the text `value`: near its end.
fn clear(s: &Screen, value: &str) -> Result<Point, String> {
    let view = compact_view(s);
    let field = (view.screen.elements.iter())
        .find(|e| e.role.is_text_input() && e.value.as_deref() == Some(value))
        .expect("the field");
    let end = Point::new(field.frame.max_x() - 8.0, field.frame.center().y);
    let tree = ScreenTree {
        sources: &view.sources,
        parents: &view.parents,
        ends: &view.ends,
        bars: &view.bars,
        nodes: &view.nodes,
        inputs: &view.inputs,
    };
    tap_spot(field, &view.screen, Some(&tree), Some(end)).map_err(|c| format!("{:?}", c.by))
}

/// OBS-6: Spotlight's field floats over its results. The search in it could not be cleared,
/// nor "Clear text" be tapped, as soon as a result had scrolled under them.
#[test]
fn obs6_spotlights_field_can_be_cleared() {
    for (capture_name, words) in [
        ("ios26_probes/spotlight_example_com", "example.com"),
        ("ios26_probes/spotlight_example_com_134", "example.com"),
        ("ios26_probes/spotlight_search_key", "Settings"),
        ("ios26_probes/spotlight_settings_134", "Settings"),
        ("ios27/fact-spotlight-rows-04", "example.com"),
    ] {
        let s = capture(capture_name);
        let at = clear(&s, words).unwrap_or_else(|by| panic!("{capture_name}: {by}"));
        assert!(at.x > 400.0 && at.y > 582.0, "{capture_name}: {at:?}");
        assert!(tap(&s, "Clear text").is_ok(), "{capture_name}");
    }
}

/// OBS-6 (second reader): while Safari loads a page, the page's own empty text view was in
/// the way of 12 of Safari's 13 controls, "Back" and "Close" among them.
#[test]
fn obs6_safaris_own_buttons_can_be_tapped_while_a_page_loads() {
    let s = capture("safari_form/02");
    for label in ["close", "Back", "Close", "More", "Customize Start Page"] {
        assert!(tap(&s, label).is_ok(), "{label}: {:?}", tap(&s, label));
    }
}

/// The real long list with a round button "Compose" that floats over it, listed after the
/// list, and `f` applied to the container of the two (the button is the last child).
fn floating_compose(f: impl Fn(&mut UiNode)) -> Screen {
    let mut s = fixture("long_list_scrolled");
    let mut around = &mut s.root;
    while !(around.children.iter()).any(|c| c.role == Role::CollectionView) {
        around = (around.children.iter_mut())
            .find(|c| holds(c, &Role::CollectionView))
            .expect("the list");
    }
    let round = Rect::new(364.0, 797.0, 56.0, 56.0);
    around.children.push(node(Role::Button, "Compose", round));
    f(around);
    s
}

/// Whether `n` holds a node of `role`.
fn holds(n: &UiNode, role: &Role) -> bool {
    n.children.iter().any(|c| c.role == *role || holds(c, role))
}

/// OBS-6: a button that floats over a list is tapped in its middle, wherever the list
/// stands: it was refused, because of the row that had scrolled under it. The row itself is
/// tapped beside the button.
#[test]
fn obs6_a_button_that_floats_over_a_list_can_be_tapped() {
    let s = floating_compose(|_| {});
    let middle = Point::new(392.0, 825.0);
    assert_eq!(tap(&s, "Compose"), Ok(middle));
    let under: Vec<_> = (taps(&s).into_iter())
        .filter(|(e, _)| e.frame.contains(middle) && e.label != "Compose")
        .collect();
    assert!(!under.is_empty(), "no row lies under the button");
    for (row, spot) in under {
        let at = spot.unwrap_or_else(|by| panic!("{}: {by}", row.label));
        let button = Rect::new(364.0, 797.0, 56.0, 56.0);
        assert!(!button.contains(at), "{} at {at:?}", row.label);
    }
}

/// What may lie over such a button still covers it: a list the tree has after it, one inside
/// a menu, one that is no page (suggestions that opened over a form), and in a web page any,
/// because a page orders its layers as it likes.
#[test]
fn obs6_what_may_lie_over_a_floating_button_covers_it() {
    let refused = |s: &Screen, what: &str| {
        let by = tap(s, "Compose").expect_err(what);
        assert!(by.starts_with("Item "), "{what}: {by}");
    };
    let list_last = floating_compose(|n| n.children.rotate_right(1));
    refused(&list_last, "the list comes after the button");
    let in_menu = floating_compose(|n| {
        let list = n.children.remove(0);
        let menu = UiNode::new(Role::Other("Menu".into()), list.frame).with_children(vec![list]);
        n.children.insert(0, menu);
    });
    refused(&in_menu, "the list is in a menu");
    let short = floating_compose(|n| {
        n.children[0].frame = Rect::new(0.0, 500.0, 440.0, 456.0);
    });
    refused(&short, "the list is no page");
    let web = floating_compose(|n| n.role = Role::WebView);
    refused(&web, "list and button are in a web page");
    // And what is drawn over the button after it, as over any control.
    let menu = floating_compose(|n| {
        let over = Rect::new(300.0, 780.0, 140.0, 90.0);
        n.children.push(
            UiNode::new(Role::Other("Menu".into()), over).with_children(vec![node(
                Role::Button,
                "Delete",
                over,
            )]),
        );
    });
    assert_eq!(tap(&menu, "Compose"), Err("Delete".to_owned()));
}

/// iOS 27 keeps a navigation bar's large title in the tree when the page has scrolled and
/// the small one is drawn instead. It reaches over the back button, which was refused.
#[test]
fn the_large_title_of_a_bar_does_not_cover_its_back_button() {
    for name in [
        "ios27/p6c-webview-05-form-keyboard",
        "ios27/p6c-webview-06-after-return",
    ] {
        let s = capture(name);
        assert_eq!(
            tap(&s, "Fact probes 3"),
            Ok(Point::new(42.0, 84.0)),
            "{name}"
        );
        // A text on the button that is no part of the bar's own titles covers it.
        let banner = changed(
            &s,
            |n| n.role == Role::NavigationBar,
            |n| {
                let over = Rect::new(10.0, 62.0, 200.0, 54.0);
                n.children.push(
                    UiNode::new(Role::Other("Other".into()), over)
                        .with_children(vec![text("No connection", over)]),
                );
            },
        );
        assert_eq!(
            tap(&banner, "Fact probes 3"),
            Err("No connection".to_owned()),
            "{name}"
        );
    }
}

// ---- OBS-7, OBS-17: what a scroll view does not show ----------------------------------------

/// The screens with a table of 320 points and a collection view under it.
const SHORT_LISTS: [&str; 2] = [
    "ios26_probes3/p13h-uikit-01-table-trailing-rest-tree",
    "ios27/p13h-uikit-01-table-trailing-rest",
];
/// Where they lie: the table's row 7 shows 2 points of its 53, row 8 nothing.
const TABLE: Rect = Rect::new(0.0, 148.3, 440.0, 320.0);
const COLLECTION: Rect = Rect::new(0.0, 476.3, 440.0, 320.0);

/// OBS-7: a row is tapped where its list shows it, or not at all. The tap for "Table row 7"
/// went 24 points below the end of the table, onto whatever lies there.
#[test]
fn obs7_a_row_is_tapped_inside_its_list() {
    for name in SHORT_LISTS {
        let s = capture(name);
        let mut rows = 0;
        for (e, spot) in taps(&s) {
            let list = match e.label.split(" row ").next() {
                Some("Table") => TABLE,
                Some("Collection") => COLLECTION,
                _ => continue,
            };
            rows += 1;
            match spot {
                Ok(at) => assert!(list.contains(at), "{name}: {} at {at:?}", e.label),
                Err(by) => assert_eq!(by, "out of view", "{name}: {}", e.label),
            }
        }
        assert_eq!(rows, 14, "{name}");
        for (row, spot) in [
            ("Table row 6", Ok(Point::new(220.0, 439.8))),
            ("Table row 7", Err("out of view".to_owned())),
            ("Table row 8", Err("out of view".to_owned())),
            ("Collection row 1", Ok(Point::new(220.0, 537.3))),
            // Half of it shows.
            ("Collection row 6", Ok(Point::new(220.0, 783.8))),
        ] {
            let got = tap(&s, row).map(|p| Point::new(p.x, (p.y * 10.0).round() / 10.0));
            assert_eq!(got, spot, "{name}: {row}");
        }
        let text = render(&compact(&s), u32::MAX);
        for row in ["Table row 7", "Table row 8"] {
            let line = format!("Cell \"{row}\" (under the edge of its list: scroll)");
            assert!(text.contains(&line), "{name}: {text}");
        }
    }
}

/// OBS-7: with a second table under the first, the tap named "Table row 7" landed on the
/// second one's first row, and that is what the owner saw happen.
#[test]
fn obs7_a_list_below_another_gets_its_own_taps() {
    let s = changed(
        &capture(SHORT_LISTS[0]),
        |n| n.children.iter().any(|c| has_id(c, "uikit.table")),
        |n| {
            let mut second = n.children[0].clone();
            edit(&mut second, &mut |n| {
                n.frame.y += TABLE.height;
                if let Some(l) = &mut n.label {
                    *l = l.replace("Table row", "Second row");
                }
            });
            n.children.push(second);
        },
    );
    assert_eq!(tap(&s, "Table row 7"), Err("out of view".to_owned()));
    let at = tap(&s, "Second row 1").unwrap();
    assert!(!TABLE.contains(at) && at.y < TABLE.max_y() + 53.0, "{at:?}");
}

/// An app can draw a row beyond the edge of its list, where the tree says that it does not
/// show. A model that sees the picture and taps there is asked for what the row does, and not
/// only for what the button under it does, whether the list shows a part of the row or
/// nothing.
#[test]
fn obs7_a_point_beyond_the_list_is_judged_by_the_row_too() {
    for name in SHORT_LISTS {
        // Each point is below the end of the row's list and still on the row.
        for (row, below) in [("Table row 7", 500.0), ("Collection row 6", 815.0)] {
            let help = Rect::new(20.0, below - 10.0, 400.0, 20.0);
            let s = changed(
                &capture(name),
                |n| n.label.as_deref() == Some(row),
                |n| n.label = Some("Delete account".into()),
            );
            let s = changed(
                &s,
                |n| n.children.iter().any(|c| has_id(c, "uikit.table")),
                |n| n.children.push(node(Role::Button, "Help", help)),
            );
            let y = below / s.size.height;
            let point = classify(&Action::TapPoint { x: 0.5, y }, &compact(&s), None);
            assert_eq!(point, RiskCategory::Delete, "{name}: {row}");
        }
    }
}

/// OBS-7: what is out of view keeps its words. The gate reads them in the listing: a price
/// below the fold of a page that ends above the "Continue" button is one it asks for.
#[test]
fn obs7_a_text_below_the_fold_is_still_read_by_the_gate() {
    // The page ends at 580; its second text lies under the button's area.
    let page = r(0.0, 62.0, IPHONE_SIZE.width, 518.0);
    let offer = |then: &str| {
        compact(&app_screen(vec![
            UiNode::new(Role::ScrollView, page).with_children(vec![
                label("Try it for a week", 20.0, 90.0),
                label(then, 20.0, 590.0),
            ]),
            button("Continue", 20.0, 640.0, 300.0, 50.0),
        ]))
    };
    let risk = |c: &CompactScreen| {
        let element = by_label(c, "Continue").index;
        classify(&Action::Tap { element }, c, None)
    };
    let c = offer("Then $49.99 per week");
    let shown = render(&c, u32::MAX);
    assert!(
        shown.contains("StaticText \"Then $49.99 per week\" (under the edge of its list: scroll)"),
        "{shown}"
    );
    assert_eq!(risk(&c), RiskCategory::Payment);
    assert_eq!(risk(&offer("Then the next step")), RiskCategory::None);
}

/// OBS-17: rows scrolled out of their list cover nothing beside it: a button under the table
/// was refused because of row 7, and the first row of the next list because of row 8. In a
/// web view too: iOS 27 has the page's groups in the tree above its web view, over the app's
/// own button.
#[test]
fn obs17_what_a_list_does_not_show_covers_nothing() {
    for name in SHORT_LISTS {
        // As an app does that makes its rows accessible: the words are the row's own.
        let labelled = changed(
            &capture(name),
            |n| n.role == Role::Cell,
            |n| n.label = Some(format!("Row at {}", n.frame.y)),
        );
        let under = Rect::new(20.0, 474.0, 400.0, 34.0);
        let s = changed(
            &labelled,
            |n| n.children.iter().any(|c| has_id(c, "uikit.table")),
            |n| n.children.insert(0, node(Role::Button, "Continue", under)),
        );
        assert_eq!(tap(&s, "Continue"), Ok(under.center()), "{name}");
        assert!(tap(&s, "Row at 511.3").is_ok(), "{name}");
        // Row 6, which shows, still covers what lies under it.
        let above = Rect::new(20.0, 415.0, 400.0, 18.0);
        let s = changed(
            &labelled,
            |n| n.children.iter().any(|c| has_id(c, "uikit.table")),
            |n| n.children.insert(0, node(Role::Button, "Continue", above)),
        );
        assert_eq!(
            tap(&s, "Continue"),
            Err("Row at 413.3".to_owned()),
            "{name}"
        );
    }
    let s = capture("ios27/p6c-webview-05-form-keyboard");
    let button = Rect::new(319.0, 116.0, 105.0, 20.0);
    let at = tap(&s, "Host button 0").unwrap();
    assert!(button.contains(at), "{at:?}");
}

/// A menu that opened from a row, or a sheet the tree has inside a list, is drawn over the
/// list and beyond its edges: it is no part of what the list shows, and covers as before.
#[test]
fn obs17_a_menu_in_a_list_reaches_beyond_it() {
    let over = Rect::new(20.0, 440.0, 400.0, 120.0);
    let s = changed(
        &capture(SHORT_LISTS[0]),
        |n| has_id(n, "uikit.table"),
        |n| {
            n.children.push(
                UiNode::new(Role::Other("Menu".into()), over).with_children(vec![node(
                    Role::Button,
                    "Delete",
                    over,
                )]),
            );
        },
    );
    assert_eq!(tap(&s, "Delete"), Ok(over.center()));
    assert_eq!(tap(&s, "Collection row 1"), Err("Delete".to_owned()));
}

// ---- Relatives of OBS-22 and OBS-6: a tap on a group, a point on what floats -------------------

/// The photo picker is a group "Photos" around its photos, and its middle is a photo: a tap on
/// the group chose that photo. The tap lands beside everything listed in it, while a drag may
/// start anywhere, since it moves the group. A group that is filled by one thing is refused and
/// names it: an open context menu's "Preview", which is the card that was held.
#[test]
fn a_tap_on_a_group_is_no_tap_on_what_is_in_it() {
    let s = capture("ios26_probes3/p2-pickers-01-photo-picker-tree");
    let v = compact_view(&s);
    let tree = tree_of(&v);
    let group = by_label(&v.screen, "Photos");
    assert_eq!(group.role, Role::Other("Other".into()));
    let photo_at = |p: Point| {
        let mut photos = v.screen.elements.iter().filter(|e| e.role == Role::Image);
        photos.any(|e| e.frame.contains(p))
    };
    let middle = group.frame.center();
    assert!(photo_at(middle));
    let at = tap_spot(group, &v.screen, Some(&tree), None).unwrap();
    assert!(!photo_at(at), "{at:?}");
    assert!(point_is_clear(middle, group, &v.screen, Some(&tree)).is_ok());

    for name in ["ios26_probes/context_menu", "ios27/fact-c-menus-03"] {
        let s = capture(name);
        let v = compact_view(&s);
        let group = by_label(&v.screen, "Preview");
        let card = by_label(&v.screen, "Hold for the context menu");
        let refused = tap_spot(group, &v.screen, Some(&tree_of(&v)), None).unwrap_err();
        assert_eq!(refused.by, CoveredBy::Control(card.index), "{name}");
        assert!(tap_spot(card, &v.screen, Some(&tree_of(&v)), None).is_ok());
    }
}

/// A row that runs behind Spotlight's field: a point on the field is the field's, wherever the
/// row behind it is the smaller of the two; a tap on the picture of the screen was refused
/// there. Beside the field the row has its own points, and where two controls lie over each
/// other as far as the tree says, neither has them.
#[test]
fn a_point_on_what_floats_over_a_row_is_not_the_rows() {
    let s = capture("ios26_probes/spotlight_settings_134");
    let at = |s: &Screen, x: f64, y: f64| {
        let v = compact_view(s);
        let found = control_at(Point::new(x, y), &v.screen, Some(&tree_of(&v)));
        found
            .map(|e| e.map(|e| e.label.clone()))
            .map_err(|_| "refused")
    };
    let row = "Always On Display";
    let v = compact_view(&s);
    let field = (v.screen.elements.iter()).find(|e| e.role == Role::TextField);
    let (field, behind) = (field.unwrap(), by_label(&v.screen, row));
    assert_eq!(field.label, "Settings");
    assert!(behind.frame.area() < field.frame.area());
    // In the middle, and on the words in it, which are nodes of their own.
    for x in [220.0, 60.0] {
        assert_eq!(at(&s, x, 610.0), Ok(Some("Settings".to_owned())), "{x}");
    }
    assert_eq!(at(&s, 404.0, 606.0), Ok(Some("Clear text".to_owned())));
    assert_eq!(at(&s, 4.0, 610.0), Ok(Some(row.to_owned())));

    // The same field listed before the page: the page may lie over it.
    let before = changed(
        &s,
        |n| {
            n.children.len() > 1
                && holds(n, &Role::CollectionView)
                && n.children
                    .last()
                    .is_some_and(|c| holds(c, &Role::TextField))
        },
        |n| n.children.rotate_right(1),
    );
    assert_eq!(at(&before, 220.0, 610.0), Err("refused"));
}

// ---- REAL-1: a row that holds a button (docs/reviews/2026-12-24/real-tasks.md) --------------

/// The listed control that a touch at `p` lands on.
fn lands_on(v: &CompactView, p: Point) -> Option<String> {
    let found = control_at(p, &v.screen, Some(&tree_of(v)));
    found.ok().flatten().map(|e| e.label.clone())
}

/// Contacts' list, some seconds apart: in the second each row holds a button with the photo.
/// The rows stay, each with its button after it, and nothing they say is said twice. A tap on
/// a row is on the row, one on the photo on the photo.
#[test]
fn real1_a_row_stays_a_row_when_its_photo_has_loaded() {
    let rows = |c: &CompactView| -> Vec<String> {
        let cells = c.screen.elements.iter().filter(|e| e.role == Role::Cell);
        cells.map(|e| e.label.to_lowercase()).collect()
    };
    let bare = compact_view(&capture("ios27_tasks/contacts-list-at-first"));
    let v = compact_view(&capture("ios27_tasks/contacts-list"));
    let shown = compact_text(&v.screen);
    assert_eq!(rows(&v), rows(&bare), "{shown}");
    assert!(rows(&v).contains(&"kate bell, creative consulting".to_owned()));
    let picker = compact_view(&capture("ios26_probes3/p2-pickers-05-contact-picker-tree"));
    for (v, people) in [(&v, 8), (&picker, 6)] {
        let c = &v.screen;
        let photos: Vec<&Element> = (c.elements.iter())
            .filter(|e| e.label.starts_with("Contact photo for "))
            .collect();
        assert_eq!(photos.len(), people);
        for photo in photos {
            let row = c.get(photo.index - 1).unwrap();
            let name = photo.label.strip_prefix("Contact photo for ").unwrap();
            assert_eq!(row.role, Role::Cell, "{}", compact_text(c));
            assert!(row.label.starts_with(name), "{row:?} {photo:?}");
            let said = |e: &&Element| e.role == Role::StaticText && row.label.contains(&e.label);
            assert_eq!(c.elements.iter().find(said), None);
            let Ok(at) = tap_spot(row, c, Some(&tree_of(v)), None) else {
                assert_eq!(name, "Hank M. Zakroff", "under the toolbar");
                continue;
            };
            assert!(!photo.frame.contains(at));
            assert_eq!(lands_on(v, at).as_ref(), Some(&row.label));
            let there = photo.frame.center();
            assert_eq!(lands_on(v, there).as_ref(), Some(&photo.label));
        }
    }
}

/// Settings' rows are a cell around a button that says the same: one line, the button. A row
/// around another button is listed, with its own state.
#[test]
fn real1_a_button_that_is_the_row_is_listed_alone() {
    let s = capture("ios27_tasks/settings-language-region");
    let all = listed(&s);
    let lines = |words: &str| -> Vec<&String> {
        let says = |l: &&String| l.contains(words);
        all.iter().filter(says).collect()
    };
    assert_eq!(lines("Region, "), ["Button Region, United States"]);
    // The cell writes it "1, 234, 567.89".
    assert_eq!(
        lines("Number Format"),
        ["Button Number Format, 1,234,567.89"]
    );
    assert_eq!(
        lines("English"),
        ["Cell English = iPhone Language", "Button Reorder English"]
    );
    assert_eq!(lines("iPhone Language").len(), 1, "{all:#?}");
}

/// Which rows with a control stay rows, and what is listed of them.
#[test]
fn real1_what_is_listed_of_a_row_with_a_control() {
    let order = "Order 1042, delivered";
    const ROW: &str = "Cell Order 1042, delivered";
    let says = |words: &str, inside: Vec<UiNode>| {
        let mut n = row(100.0, inside);
        n.label = Some(words.to_owned());
        listed(&app_screen(vec![n]))
    };
    let texts = || {
        vec![
            label("Order 1042", 16.0, 110.0),
            label("delivered", 16.0, 140.0),
        ]
    };
    let with = |more: UiNode| {
        let mut all = texts();
        all.push(more);
        all
    };
    let end = r(320.0, 118.0, 44.0, 44.0);
    let again = || node(Role::Button, "Buy again", end);
    // The row, then the button under its own name. What is written in the row and what it
    // does not say itself stays: here a price, which the gate reads.
    assert_eq!(says(order, with(again())), [ROW, "Button Buy again"]);
    let mut priced = with(again());
    priced.push(label("$49.99", 200.0, 110.0));
    assert_eq!(
        says(order, priced),
        [ROW, "StaticText $49.99", "Button Buy again"]
    );
    // So does the state of something that the row names.
    let mut state = group("delivered", r(16.0, 140.0, 80.0, 20.0), Vec::new());
    state.value = Some("yesterday".into());
    assert_eq!(
        says("Order 1042, delivered", vec![state, again()]),
        [ROW, "Button Buy again", "Other delivered = yesterday"]
    );
    // A button without a name does not take the row's: a tap on "Order 1042" was one on it.
    assert_eq!(
        says(order, with(UiNode::new(Role::Button, end))),
        [ROW, "Button "]
    );
    // One that is drawn nowhere (iOS keeps some at no size) is none of the row's.
    let nowhere = node(Role::Button, order, r(0.0, 0.0, 0.0, 0.0)).visible(false);
    assert_eq!(says(order, with(nowhere)), [ROW]);

    // The control is the row where it says the same, by its label or by what is in it, and
    // where it lies over all of the row: no point of the row is another one.
    let inside = |b: UiNode| b.with_children(texts());
    for button in [
        node(Role::Button, order, r(16.0, 110.0, 300.0, 60.0)),
        inside(UiNode::new(Role::Button, r(16.0, 110.0, 300.0, 60.0))),
        node(Role::Button, "Order 1042 / Delivered", end),
    ] {
        assert_eq!(says(order, vec![button]).len(), 1);
    }
    let over = node(Role::Button, "Track it", r(0.0, 100.0, 393.0, 78.0));
    assert_eq!(
        says(order, vec![over]),
        ["StaticText Order 1042, delivered", "Button Track it"]
    );
    // And where it shows a state or takes a text: the row's words are its name.
    let mut switch = UiNode::new(Role::Switch, end);
    switch.value = Some("1".into());
    assert_eq!(says("Roaming", vec![switch]), ["Switch Roaming = 1"]);
    let field = UiNode::new(Role::TextField, r(120.0, 118.0, 240.0, 44.0));
    assert_eq!(says("Name", vec![field]), ["TextField Name"]);
    // A row of rows is none: each is listed.
    let card = |t: &str, x: f64| node(Role::Cell, t, r(x, 105.0, 90.0, 70.0));
    let icon = |x: f64| node(Role::Button, "Open", r(x + 20.0, 110.0, 40.0, 40.0));
    let cards = vec![
        card("News", 10.0).with_children(vec![icon(10.0)]),
        card("Maps", 110.0).with_children(vec![icon(110.0)]),
    ];
    assert_eq!(
        says("News, Maps", cards),
        ["Cell News", "Button Open", "Cell Maps", "Button Open"]
    );
    // Without a label a row is its texts and its button, as before.
    assert_eq!(
        listed(&app_screen(vec![row(100.0, with(again()))])),
        [
            "StaticText Order 1042",
            "Button Buy again",
            "StaticText delivered"
        ]
    );
}

/// In a list of reminders each row starts with the same button: the row names it.
#[test]
fn real1_a_row_names_its_button() {
    let reminder = |words: &str, y: f64| {
        let done = button("Mark as completed", 10.0, y + 18.0, 44.0, 44.0);
        let mut n = row(y, vec![done, label(words, 70.0, y + 30.0)]);
        n.label = Some(words.to_owned());
        n
    };
    let c = compact(&app_screen(vec![
        reminder("Pay rent", 100.0),
        reminder("Call Anna", 180.0),
    ]));
    let line = render(&c, 1000);
    assert!(
        line.contains("Button \"Mark as completed\" for \"Pay rent\""),
        "{line}"
    );
    assert!(line.contains("for \"Call Anna\""), "{line}");
    assert_eq!(c.elements.len(), 4, "{line}");
}

// ---- REAL-2: what lies under a bar, and what lies over it -----------------------------------

/// A contact's card on iOS 27.2, as it opens, a moment later, and scrolled.
const CARDS: [&str; 3] = [
    "ios27_tasks/contact-card-at-first",
    "ios27_tasks/contact-card",
    "ios27_tasks/contact-card-scrolled",
];

/// The navigation bar stands first in the tree, then the page, with the words "RB" (the
/// contact's monogram) as large as the screen: they lie under the bar, as everything on the
/// page does. A tap on "RB" is one beside the card's rows, which lie over it.
#[test]
fn real2_a_contact_can_be_left_and_edited() {
    for name in CARDS {
        let s = capture(name);
        let v = compact_view(&s);
        let shown = compact_text(&v.screen);
        for label in ["Back", "Edit"] {
            let e = by_label(&v.screen, label);
            assert_eq!(tap(&s, label), Ok(e.frame.center()), "{name}: {label}");
            assert_eq!(v.screen.cues.cover_of(e.index), None, "{name}\n{shown}");
        }
        let behind = by_label(&v.screen, "RB");
        assert_eq!(behind.frame, r(0.0, 0.0, 440.0, 956.0), "{name}");
        let at = tap_spot(behind, &v.screen, Some(&tree_of(&v)), None).unwrap();
        let over = |e: &&Element| e.index != behind.index && e.frame.contains(at);
        assert_eq!(v.screen.elements.iter().find(over), None, "{name}: {at:?}");
    }
}

/// The container that UIKit puts a navigation bar and the view of its page into.
fn navigation(n: &UiNode) -> bool {
    n.children.iter().any(|c| c.role == Role::NavigationBar)
}

/// `s` with `view` drawn over everything that the container of the bar holds: as the last view
/// in it, or beside it.
fn covered_by(s: &Screen, view: &UiNode, beside: bool) -> Screen {
    fn put(n: &mut UiNode, view: &UiNode, beside: bool) -> bool {
        let here = if beside {
            n.children.iter().any(navigation)
        } else {
            navigation(n)
        };
        if here {
            n.children.push(view.clone());
        }
        here || n.children.iter_mut().any(|c| put(c, view, beside))
    }
    let mut s = s.clone();
    assert!(put(&mut s.root, view, beside));
    s
}

/// What an app or iOS shows over a page with a bar, each over the bar's "Back" and "Edit": the
/// tap is refused, whether the view is the last one in the bar's own container (a HUD added to
/// the navigation controller's view) or lies beside that container (a sheet, a cover).
#[test]
fn real2_what_lies_over_a_page_covers_its_bar() {
    let full = r(0.0, 0.0, 440.0, 956.0);
    let plain = |f: Rect, inside: Vec<UiNode>| group("", f, inside);
    let scrolling = |f: Rect, inside: Vec<UiNode>| {
        plain(
            f,
            vec![UiNode::new(Role::ScrollView, f).with_children(inside)],
        )
    };
    // Where the sheet of a new message lies on iOS 27.2. Its views have no roles of their own.
    let sheet = r(0.0, 62.0, 440.0, 894.0);
    let title = || text("Choose a photo", r(0.0, 62.0, 440.0, 54.0));
    let row = || node(Role::Button, "All photos", r(0.0, 62.0, 440.0, 60.0));
    // A cover with a bar and a page of its own.
    let bar = UiNode::new(Role::NavigationBar, r(0.0, 62.0, 440.0, 54.0)).with_children(vec![
        node(Role::Button, "Close", r(20.0, 62.0, 44.0, 44.0)),
        node(Role::Button, "Done", r(361.0, 66.0, 54.0, 36.0)),
    ]);
    let own_page = scrolling(full, vec![text("Step 1", r(20.0, 140.0, 400.0, 40.0))]);
    let views: Vec<(&str, UiNode)> = vec![
        ("a sheet with a title", plain(sheet, vec![title()])),
        ("a sheet that scrolls", scrolling(sheet, vec![title()])),
        ("a sheet with a list", scrolling(sheet, vec![row()])),
        ("a cover with a bar", plain(full, vec![bar, own_page])),
        ("a cover that scrolls", scrolling(full, vec![row()])),
        ("a view that dims the app", group("Loading", full, vec![])),
        (
            "one inside another view",
            plain(full, vec![group("Loading", full, vec![])]),
        ),
        (
            "a button that closes a menu",
            node(Role::Button, "Close menu", full),
        ),
        (
            "a banner",
            group("New message from Anna", r(8.0, 59.0, 424.0, 66.0), vec![]),
        ),
        (
            "a menu",
            UiNode::new(Role::Other("Menu".into()), full).with_children(vec![row()]),
        ),
    ];
    for name in CARDS {
        let s = capture(name);
        for (what, view) in &views {
            for beside in [false, true] {
                let over = covered_by(&s, view, beside);
                for label in ["Back", "Edit"] {
                    let got = tap(&over, label);
                    assert!(got.is_err(), "{name}, {what} ({beside}): {label} {got:?}");
                }
            }
        }
        // An alert: only what is in it is listed.
        let alert = node(Role::Alert, "Delete?", r(60.0, 380.0, 320.0, 180.0))
            .with_children(vec![node(Role::Button, "OK", r(76.0, 500.0, 288.0, 48.0))]);
        let asked = compact(&covered_by(&s, &alert, true));
        assert_eq!(labels(&asked), ["Delete?", "OK"], "{name}");
        // The place where a notification banner lies (the runner's stand-in, an app's child).
        let mut banner = s.clone();
        let mut place = UiNode::new(Role::Button, r(8.0, 59.0, 424.0, 66.0)).hittable(false);
        place.enabled = false;
        banner.root.children.push(place);
        assert!(tap(&banner, "Back").is_err(), "{name}");
        // A window over the app's.
        let mut window = s.clone();
        let over = UiNode::new(Role::Window, full).with_children(vec![views[1].1.clone()]);
        window.root.children.push(over);
        assert!(tap(&window, "Back").is_err(), "{name}");
    }
}

/// Which views of the page itself give way to its bar: what is as large as the page and says
/// something, or scrolls. A button over all of the page, something smaller that reaches under
/// the bar, and anything in a popover keep the point: nothing shows that they are the page.
#[test]
fn real2_only_the_page_lies_under_its_bar() {
    let s = capture(CARDS[1]);
    let monogram = |n: &UiNode| n.label.as_deref() == Some("RB");
    let back = |f: &dyn Fn(&mut UiNode)| tap(&changed(&s, monogram, f), "Back");
    let free = tap(&s, "Back");
    assert!(free.is_ok());
    assert_eq!(back(&|n| n.role = Role::Image), free);
    assert_eq!(back(&|n| n.frame = r(0.0, 40.0, 440.0, 900.0)), free);
    let rb = || Err("RB".to_owned());
    assert_eq!(back(&|n| n.role = Role::Button), rb());
    assert_eq!(back(&|n| n.role = Role::Other("Popover".into())), rb());
    assert_eq!(back(&|n| n.frame = r(0.0, 0.0, 440.0, 800.0)), rb());
    assert_eq!(back(&|n| n.frame = r(0.0, 0.0, 380.0, 956.0)), rb());
    // As large, but most of it elsewhere.
    assert_eq!(back(&|n| n.frame = r(0.0, -300.0, 440.0, 956.0)), rb());
    let in_popover = changed(
        &s,
        |n| n.children.iter().any(monogram),
        |n| n.role = Role::Other("Popover".into()),
    );
    assert_eq!(tap(&in_popover, "Back"), rb());

    // Without a page that scrolls nothing says that the view after the bar is its page.
    let still = changed(
        &s,
        |n| n.role == Role::CollectionView,
        |n| n.role = Role::Other("Other".into()),
    );
    assert_eq!(tap(&still, "Back"), rb());
    // What is drawn before the bar is what the bar lies over, and with something drawn between
    // the bar and the page, the page is any other view: also when a view of no size holds that,
    // and when it shows nothing (a background looks like a page that is still empty). A view
    // that is drawn nowhere is none.
    let small = || text("3 of 9", r(200.0, 130.0, 60.0, 20.0));
    let plain = |f: Rect| UiNode::new(Role::Other("Other".into()), f);
    let nowhere = || plain(r(0.0, 0.0, 0.0, 0.0)).visible(false);
    let background = || plain(r(0.0, 0.0, 440.0, 956.0));
    let scroller = || UiNode::new(Role::ScrollView, r(0.0, 0.0, 440.0, 956.0));
    for at in [0, 1] {
        let with = |view: UiNode| {
            let s = changed(&s, navigation, |n| n.children.insert(at, view.clone()));
            tap(&s, "Back")
        };
        assert_eq!(with(small()), rb(), "{at}");
        assert_eq!(with(nowhere().with_children(vec![small()])), rb(), "{at}");
        assert_eq!(with(background()), rb(), "{at}");
        assert_eq!(with(scroller()), rb(), "{at}");
        assert_eq!(with(nowhere()), free, "{at}");
    }
}

/// A page can be one text to write in (a note): it takes taps, and lies under the bars at both
/// edges all the same. The tool bar comes after the page, as iOS 27 lists it.
#[test]
fn real2_a_page_that_is_a_text_lies_under_its_bars() {
    let note = |frame: Rect| {
        let mut n = UiNode::new(Role::TextView, frame);
        n.value = Some("Dentist on Tuesday at 10:30.".into());
        n
    };
    let with = |frame: Rect| {
        let mut s = changed(
            &capture(CARDS[1]),
            |n| n.role == Role::CollectionView,
            |n| *n = note(frame),
        );
        let mut done = 0;
        edit(&mut s.root, &mut |n| {
            // The last of the tool bars, over the whole screen.
            if navigation(n) {
                let tools = n.children.last_mut().unwrap();
                assert_eq!(tools.role, Role::Toolbar);
                let glass = r(364.0, 880.0, 48.0, 48.0);
                tools.children = vec![group(
                    "",
                    glass,
                    vec![node(Role::Button, "New note", r(369.0, 885.0, 38.0, 38.0))],
                )];
                done += 1;
            }
        });
        assert_eq!(done, 1);
        s
    };
    let page = with(r(0.0, 0.0, 440.0, 956.0));
    for label in ["Back", "Edit", "New note"] {
        let v = compact_view(&page);
        let middle = by_label(&v.screen, label).frame.center();
        assert_eq!(tap(&page, label), Ok(middle), "{label}");
    }
    // The text itself is tapped where no bar takes the touch.
    let v = compact_view(&page);
    let text = v.screen.elements.iter().find(|e| e.role == Role::TextView);
    assert!(tap_spot(text.unwrap(), &v.screen, Some(&tree_of(&v)), None).is_ok());
    // One that reaches under the bar and is no page covers it.
    let small = with(r(0.0, 60.0, 440.0, 90.0));
    assert!(tap(&small, "Edit").is_err());
}

// ---- REAL-9: what is only drawn --------------------------------------------------------------

/// The arrow at the end of a row is a disabled `Button "chevron"` in Settings, and the widgets
/// of the home screen are disabled buttons without a word to the model. Neither is listed, and
/// nothing else changes: not another line, not the place of a tap.
#[test]
fn real9_rows_without_meaning_are_not_listed() {
    let home = |name: &str| jarvis_safety::home_view(&fixture(name)).unwrap();
    for (s, drawn) in [
        (capture("ios27_tasks/settings-language-region"), 7),
        (fixture("settings_general"), 8),
        (fixture("settings_about"), 2),
        (home("springboard_home"), 2),
    ] {
        let bare = |n: &UiNode| {
            let arrow = n.label.as_deref() == Some("chevron");
            n.role == Role::Button && !n.enabled && (n.label.is_none() || arrow)
        };
        // Enabled, each is listed: there may be something to tap.
        let enabled = changed(&s, bare, |n| n.enabled = true);
        let line = |(e, spot): (Element, Result<Point, String>)| (e.role, e.label, spot);
        let mut with: Vec<_> = taps(&enabled).into_iter().map(line).collect();
        let all = with.len();
        with.retain(|(_, words, _)| !words.is_empty() && words != "chevron");
        assert_eq!(all - with.len(), drawn);
        assert_eq!(taps(&s).into_iter().map(line).collect::<Vec<_>>(), with);
    }
}

/// What such a button lies over stays covered: an icon under a widget cannot be tapped.
#[test]
fn real9_what_is_only_drawn_still_covers() {
    let home = fixture("springboard_home");
    let mut widget = Rect::default();
    edit(&mut home.root.clone(), &mut |n| {
        if n.value.as_deref() == Some("Widget") {
            widget = n.frame;
        }
    });
    assert!(tap(&jarvis_safety::home_view(&home).unwrap(), "Safari").is_ok());
    let under = changed(
        &home,
        |n| n.role != Role::Application && n.label.as_deref() == Some("Safari"),
        |n| n.frame = widget,
    );
    let under = jarvis_safety::home_view(&under).unwrap();
    assert!(tap(&under, "Safari").is_err());
}

/// Only what is disabled, a button, and says nothing or an arrow's name. Its row is one
/// without a button, and is not called after the arrow.
#[test]
fn real9_a_button_that_says_something_is_listed() {
    let at = r(330.0, 118.0, 44.0, 44.0);
    let button = |words: &str, inside: Vec<UiNode>| {
        let mut b = node(Role::Button, words, at).with_children(inside);
        b.enabled = false;
        b
    };
    let image = |words: &str| node(Role::Image, words, at);
    let shown = |b: UiNode| listed(&app_screen(vec![b]));
    for arrow in [
        button("", vec![]),
        button("chevron", vec![]),
        button("Chevron.Right", vec![]),
        button("chevron.forward", vec![]),
        button("disclosure indicator", vec![]),
        button("", vec![image("chevron")]),
        button("chevron", vec![image("chevron.right")]),
    ] {
        assert!(shown(arrow.clone()).is_empty(), "{arrow:?}");
        let mut enabled = arrow.clone();
        enabled.enabled = true;
        assert_eq!(shown(enabled).len(), 1, "{arrow:?}");
        let words = label("Keyboards", 16.0, 120.0);
        let row = app_screen(vec![row(100.0, vec![words, arrow])]);
        assert_eq!(listed(&row), ["Cell Keyboards"]);
    }
    // "send" is what an app calls its button for itself: grey until something is written.
    let mut send = button("", vec![]);
    send.identifier = Some("send".into());
    let mut count = button("", vec![]);
    count.value = Some("3".into());
    let mut tab = button("", vec![]);
    tab.role = Role::Tab;
    for says in [
        button("Send", vec![]),
        button("", vec![image("Trash")]),
        button("chevron", vec![label("Next", 330.0, 120.0)]),
        button("chevron.down", vec![]),
        send,
        count,
        tab,
    ] {
        assert_eq!(shown(says.clone()).len(), 1, "{says:?}");
    }
}
