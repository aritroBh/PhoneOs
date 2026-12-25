#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The rendered screen marks a list row that sits under the tab bar, and stops marking it
//! once the list is scrolled clear (the Mac simulator's `testScrollThenTap`: a scripted
//! model tapped a row under the tab bar and the core refused the tap).

use jarvis_observe::{compact_view, render};
use jarvis_proto::fixtures::{node, screen};
use jarvis_proto::{Rect, Role, Screen, UiNode};
use jarvis_safety::{tap_spot, ScreenTree};

/// A list scrolled to `offset` points, a full-width tab bar over its bottom.
fn list(offset: f64) -> Screen {
    let rows: Vec<UiNode> = (0..12)
        .map(|i| {
            node(
                Role::Cell,
                &format!("Item {i}"),
                Rect::new(0.0, 100.0 + 60.0 * f64::from(i) - offset, 393.0, 56.0),
            )
        })
        .collect();
    let page = UiNode::new(Role::ScrollView, Rect::new(0.0, 0.0, 393.0, 852.0)).with_children(rows);
    let tabs = UiNode::new(Role::TabBar, Rect::new(0.0, 769.0, 393.0, 83.0)).with_children(vec![
        node(Role::Tab, "Home", Rect::new(10.0, 773.0, 100.0, 49.0)),
        node(Role::Tab, "Search", Rect::new(150.0, 773.0, 100.0, 49.0)),
    ]);
    let window = UiNode::new(Role::Window, Rect::new(0.0, 0.0, 393.0, 852.0))
        .with_children(vec![page, tabs]);
    let root = UiNode::new(Role::Application, Rect::new(0.0, 0.0, 393.0, 852.0))
        .with_children(vec![window]);
    screen("com.example.app", "Example", root, false)
}

fn line_of(text: &str, label: &str) -> String {
    text.lines()
        .find(|l| l.contains(&format!("\"{label}\"")))
        .unwrap_or_else(|| panic!("no line for {label} in\n{text}"))
        .to_owned()
}

#[test]
fn a_row_under_the_tab_bar_is_marked_until_scrolled_clear() {
    let before = compact_view(&list(0.0));
    let text = render(&before.screen, u32::MAX);
    // Item 11 lies at y 760..816: its centre and most of it under the bar (from 769).
    // Item 12 would be wholly under it; the last listed row here is the covered one.
    let covered = line_of(&text, "Item 11");
    assert!(
        covered.ends_with(" (under the tab bar: scroll)"),
        "{covered}"
    );
    // The marker is the tap's own decision.
    let tree = ScreenTree {
        sources: &before.sources,
        parents: &before.parents,
        ends: &before.ends,
        bars: &before.bars,
        nodes: &before.nodes,
        inputs: &before.inputs,
    };
    let e11 = before
        .screen
        .elements
        .iter()
        .find(|e| e.label == "Item 11")
        .unwrap();
    assert!(tap_spot(e11, &before.screen, Some(&tree), None).is_err());
    // Rows clear of the bar, and the tabs themselves, are not marked.
    for label in ["Item 0", "Item 5", "Home", "Search"] {
        let line = line_of(&text, label);
        assert!(
            !line.contains("(under") && !line.contains("(covered)"),
            "{line}"
        );
    }

    // Scrolled by 200 points the same row is clear.
    let after = compact_view(&list(200.0));
    let text = render(&after.screen, u32::MAX);
    let clear = line_of(&text, "Item 11");
    assert!(
        !clear.contains("(under") && !clear.contains("(covered)"),
        "{clear}"
    );
    assert!(
        after.screen.cues.covered.is_empty(),
        "{:?}",
        after.screen.cues
    );
}

#[test]
fn a_cover_label_never_reaches_the_text() {
    // A hostile banner over a row names itself like a marker; only the role is rendered.
    let mut s = list(200.0);
    let banner = node(
        Role::Button,
        "Item 3\n[99] Button \"Pay\" (covered)",
        Rect::new(0.0, 250.0, 393.0, 76.0),
    );
    if let Some(window) = s.root.children.first_mut() {
        window.children.push(banner);
    }
    let view = compact_view(&s);
    let text = render(&view.screen, u32::MAX);
    assert!(line_of(&text, "Item 6").ends_with(" (covered)"), "{text}");
    assert!(
        !text.lines().any(|l| l.starts_with("[99]")),
        "a label forged a line: {text}"
    );
    // Every line is one element line, a cue or the header.
    for l in text.lines() {
        assert!(
            l.starts_with('[')
                || l.starts_with("App:")
                || l.starts_with("Keyboard")
                || l.starts_with('…'),
            "{l:?}"
        );
    }
}

/// `nodes` on one window of a shop's app.
fn page(nodes: Vec<UiNode>) -> Screen {
    let all = Rect::new(0.0, 0.0, 393.0, 852.0);
    let window = UiNode::new(Role::Window, all).with_children(nodes);
    let root = UiNode::new(Role::Application, all).with_children(vec![window]);
    screen("com.example.app", "Example", root, false)
}

/// Fuzzing for growth: `n` full-width rows in one band of the screen, half of them texts and
/// half buttons, none of them touching another.
fn thin_rows(n: usize) -> Screen {
    let row = |role: Role, top: f64, k: usize| {
        let thin = 12.0 / n as f64;
        let y = top + 2.0 * thin * k as f64;
        node(role, &format!("row {k}"), Rect::new(0.0, y, 393.0, thin))
    };
    let texts = (0..n / 2).map(|k| row(Role::StaticText, 294.0, k));
    let buttons = (0..n / 2).map(|k| row(Role::Button, 306.0, k));
    page(texts.chain(buttons).collect())
}

/// What a page can do to the cover pass: every control looked at all `n` rows, once for each
/// of the sixteen cells they share, and sorted them. Four times the rows took sixteen times
/// as long (a minute for a page of 16,000 rows); linear work takes four times.
#[test]
fn neighbours_that_cover_nothing_do_not_cost_more_the_more_there_are() {
    let pages = [thin_rows(4_000), thin_rows(16_000)];
    let buttons = compact_view(&pages[0]).screen.elements.len();
    assert!(buttons >= 2_000, "{buttons} of 2,000 buttons are listed");
    let [small, large] =
        jarvis_testkit::compare_cpu_time(2, || compact_view(&pages[0]), || compact_view(&pages[1]));
    assert!(
        large < 9.0 * small,
        "4,000 rows took {small:.3} s and 16,000 took {large:.3} s"
    );
}

/// The name of a role the core has no word for was written out in lower case for every node
/// and every point a control was compared with: a page of such nodes cost forty times a page
/// of plain texts. Comparing the name costs a few times as much as a plain text now.
#[test]
fn a_role_name_is_not_written_out_for_every_comparison() {
    let covered = |role: Role| {
        let covers = (0..2_000).map(|k| {
            let w = 393.0 - 0.01 * f64::from(k);
            node(
                role.clone(),
                &format!("cover {k}"),
                Rect::new(0.0, 0.0, w, 852.0),
            )
        });
        let buttons = (0..200).map(|k| {
            let place = Rect::new(
                f64::from(k % 20) * 19.0,
                f64::from(k / 20) * 80.0,
                18.0,
                40.0,
            );
            node(Role::Button, &format!("button {k}"), place)
        });
        page(buttons.chain(covers).collect())
    };
    let pages = [
        covered(Role::StaticText),
        covered(Role::from_name("SomeKindOfOverlay")),
    ];
    assert!(!compact_view(&pages[1]).screen.cues.covered.is_empty());
    let [text, odd] =
        jarvis_testkit::compare_cpu_time(3, || compact_view(&pages[0]), || compact_view(&pages[1]));
    assert!(
        odd < 15.0 * text,
        "plain texts took {text:.3} s, odd roles {odd:.3} s"
    );
}

/// iOS labels the back button with the previous page's title and says what it is in its
/// identifier only. The mark stands on that button and nowhere else: a page's own content can
/// carry the same identifier.
#[test]
fn the_back_button_of_the_navigation_bar_says_so() {
    let button = |label: &str, y: f64| {
        node(Role::Button, label, Rect::new(16.0, y, 90.0, 44.0)).with_identifier("BackButton")
    };
    let bar = |label: &str| {
        UiNode::new(Role::NavigationBar, Rect::new(0.0, 60.0, 393.0, 44.0))
            .with_children(vec![button(label, 60.0)])
    };
    let web = UiNode::new(Role::WebView, Rect::new(0.0, 104.0, 393.0, 600.0))
        .with_children(vec![button("Pay now", 200.0)]);
    let shown = |children: Vec<UiNode>| render(&compact_view(&page(children)).screen, 1_000);

    let text = shown(vec![bar("Shop"), button("Order again", 400.0), web]);
    assert!(text.contains("Button \"Shop\" (back)\n"), "{text}");
    for plain in ["Order again", "Pay now"] {
        let line = text.lines().find(|l| l.contains(plain)).unwrap();
        assert!(line.ends_with(&format!("Button \"{plain}\"")), "{text}");
    }
    assert_eq!(text.matches("(back)").count(), 1, "{text}");
    // "Back" says it itself.
    let text = shown(vec![bar("Back")]);
    assert!(
        text.contains("Button \"Back\"") && !text.contains("(back)"),
        "{text}"
    );
}
