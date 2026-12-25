//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md): sideways drags
//! across the rows of a list. A long swipe on a row deletes it (Mail, Messages), so a drag
//! is cut to less than half of the row, refused where the row is too narrow for a short
//! drag, and refused in the direction a row was already pulled in: its buttons show, and a
//! second swipe presses the last of them.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod strength;

use jarvis_proto::{Direction, Point, Rect, Role, UiNode};
use jarvis_safety::gestures::{Gesture, GestureError};
use strength::{node, other, page, window, Page};

/// What becomes of a drag: how far it goes (whole points), or why it is refused.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Goes(u32),
    ButtonsShow,
    TooNarrow,
}
use Drag::{ButtonsShow, Goes, TooNarrow};

/// A list and what it holds. As the tree is read: of a cell that reaches past the screen
/// only the part on it is drawn, and its whole frame is known beside it.
fn list(role: Role, f: [f64; 4], kids: Vec<UiNode>) -> Page {
    let mut p = Page::new(vec![window(vec![page(vec![node(role, "", f, kids)])])]);
    for n in &mut p.nodes {
        let f = n.frame;
        let (left, right) = (f.x.max(0.0), f.max_x().min(393.0));
        if n.role == Role::Cell && (left > f.x || right < f.max_x()) {
            n.whole = Some(f);
            n.frame = Rect::new(left, f.y, (right - left).max(0.0), f.height);
        }
    }
    p
}

/// A cell with a line of text.
fn row(name: &str, f: [f64; 4]) -> UiNode {
    let text = [f[0] + 8.0, f[1] + 8.0, f[2] - 16.0, 20.0];
    node(
        Role::Cell,
        "",
        f,
        vec![node(Role::StaticText, name, text, vec![])],
    )
}

/// The strip behind a pulled row with its buttons (name, left side, width).
fn strip(f: [f64; 4], buttons: &[(&str, f64, f64)]) -> UiNode {
    let buttons = buttons
        .iter()
        .map(|(name, x, w)| node(Role::Button, name, [*x, f[1], *w, f[3]], vec![]))
        .collect();
    node(
        other("Other"),
        "",
        f,
        vec![node(other("Other"), "", f, buttons)],
    )
}

fn button(name: &str, f: [f64; 4]) -> UiNode {
    node(Role::Button, name, f, vec![])
}

/// A drag to the left and one to the right, at the height `y` between `from` and `to`.
fn drags(p: &Page, y: f64, (from, to): (f64, f64)) -> (Drag, Drag) {
    let t = p.tree();
    let go = |finger, a: f64, b: f64| {
        let g = Gesture {
            from: Point::new(a, y),
            to: Point::new(b, y),
            duration_ms: 200,
        };
        let planned = jarvis_safety::planned_path(g, finger, &p.screen, Some(&t));
        // Asked once for the whole screen, no row that stands against a drag is missed.
        if jarvis_safety::rows_let_drags_pass(&p.screen, Some(&t)) {
            assert!(planned.is_ok(), "{planned:?}");
        }
        match planned {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Ok(g) => Goes((g.to.x - g.from.x).abs() as u32),
            Err(GestureError::RowActionsShowing) => ButtonsShow,
            Err(GestureError::RowTooNarrow) => TooNarrow,
            Err(e) => panic!("{e:?}"),
        }
    };
    (
        go(Direction::Left, to, from),
        go(Direction::Right, from, to),
    )
}

/// Across nearly the whole screen.
const WIDE: (f64, f64) = (5.0, 385.0);
/// The part of the screen under a list.
const LIST: [f64; 4] = [0.0, 100.0, 393.0, 700.0];
/// Less than half of a row as wide as the screen.
const HALF: Drag = Goes(176);

/// Three mails, rows as wide as the screen; `bob` is the second one with what shows behind.
/// The name in the first one stands in a narrow box of its own.
fn mails(role: Role, bob: Vec<UiNode>) -> Page {
    let name = node(Role::StaticText, "Anna", [16.0, 110.0, 90.0, 30.0], vec![]);
    let boxed = node(other("Other"), "", [16.0, 108.0, 90.0, 36.0], vec![name]);
    let anna = node(Role::Cell, "", [0.0, 100.0, 393.0, 53.0], vec![boxed]);
    let mut kids = vec![anna];
    kids.push(row("Carol", [0.0, 206.0, 393.0, 53.0]));
    kids.extend(bob);
    list(role, LIST, kids)
}

/// A mail pulled to the left shows Flag and Delete, one pulled to the right shows Read. It
/// is not pulled further; it may be pushed back; the mails above and below are not
/// concerned.
#[test]
fn a_row_that_shows_its_buttons_is_not_pulled_further() {
    let at_rest = [0.0, 153.0, 393.0, 53.0];
    let trailing = [("Flag", 186.0, 100.0), ("Delete", 287.0, 106.0)];
    let leading = [("Read", 4.0, 100.0)];
    // The cell moves and its buttons lie in a strip where it was, or (an older kind of
    // table) the cell stays and the buttons lie on it.
    let moved = |x: f64, buttons: &[(&str, f64, f64)]| {
        let cell = row("Bob", [x, 153.0, 393.0, 53.0]);
        mails(Role::CollectionView, vec![cell, strip(at_rest, buttons)])
    };
    let stays = |buttons: &[(&str, f64, f64)]| {
        let mut bob = vec![row("Bob", at_rest)];
        let on_it = buttons
            .iter()
            .map(|(name, x, w)| button(name, [*x, 157.0, *w, 44.0]));
        bob.extend(on_it);
        mails(Role::Table, bob)
    };
    let before = (5.0, 184.0);
    for p in [moved(-207.0, &trailing), stays(&trailing)] {
        assert_eq!(drags(&p, 126.0, WIDE), (HALF, HALF), "the mail above");
        assert_eq!(drags(&p, 232.0, WIDE), (HALF, HALF), "the mail below");
        assert_eq!(drags(&p, 180.0, before).0, ButtonsShow);
    }
    // Back: less than half of what is still seen of the row, 186 of 393 points.
    let back = drags(&moved(-207.0, &trailing), 180.0, before).1;
    assert_eq!(back, Goes(83));
    assert_eq!(drags(&stays(&trailing), 180.0, before).1, HALF);
    let behind = (110.0, 385.0);
    let pulled = drags(&moved(104.0, &leading), 180.0, behind);
    assert_eq!(pulled, (Goes(130), ButtonsShow));
    assert_eq!(drags(&stays(&leading), 180.0, behind), (HALF, ButtonsShow));
    // Nothing is cut below the rows.
    let p = stays(&trailing);
    assert_eq!(drags(&p, 600.0, WIDE), (Goes(380), Goes(380)));
    // Buttons on both sides, or in the middle: neither way.
    let both = [("Read", 0.0, 100.0), ("Delete", 293.0, 100.0)];
    assert_eq!(
        drags(&stays(&both), 180.0, WIDE),
        (ButtonsShow, ButtonsShow)
    );
}

/// A row pulled out of its list is known by where it is, also while its buttons are not in
/// the tree yet, and whatever stands beside, above or below it.
#[test]
fn a_row_out_of_its_list_is_pulled_whatever_is_around_it() {
    let bob = |x: f64, w: f64| row("Bob", [x, 160.0, w, 52.0]);
    let around = |cells: &[[f64; 4]], bob: UiNode| {
        let mut kids: Vec<UiNode> = cells.iter().map(|f| row("Row", *f)).collect();
        kids.push(bob);
        list(Role::CollectionView, LIST, kids)
    };
    let one_column = [[0.0, 100.0, 393.0, 52.0], [0.0, 220.0, 393.0, 52.0]];
    let p = around(&one_column, bob(-107.0, 393.0));
    assert_eq!(drags(&p, 186.0, WIDE), (ButtonsShow, Goes(128)));
    let p = around(&one_column, bob(116.0, 393.0));
    assert_eq!(drags(&p, 186.0, WIDE), (Goes(124), ButtonsShow));
    // Three points out is how rows are rounded, not a pull.
    let p = around(&one_column, bob(-3.0, 396.0));
    assert_eq!(drags(&p, 186.0, WIDE), (HALF, HALF));

    // Two columns: the other column's row is a whole pull away from it.
    let left = [[0.0, 100.0, 190.0, 52.0], [203.0, 160.0, 190.0, 52.0]];
    let right = [[0.0, 160.0, 190.0, 52.0], [203.0, 220.0, 190.0, 52.0]];
    let p = around(&left, bob(-60.0, 190.0));
    assert_eq!(drags(&p, 186.0, (150.0, 385.0)).0, ButtonsShow);
    let p = around(&right, bob(260.0, 190.0));
    assert_eq!(drags(&p, 186.0, (5.0, 200.0)).1, ButtonsShow);

    // A chat: the next message, on the other side, begins just where the pulled one ends
    // and reaches a little into its height.
    let chat = [[0.0, 100.0, 250.0, 52.0], [150.0, 207.0, 243.0, 52.0]];
    let p = around(&chat, bob(-107.0, 250.0));
    assert_eq!(drags(&p, 186.0, (5.0, 140.0)).0, ButtonsShow);
}

/// Another list beside a pulled row does not make its cells a carousel.
#[test]
fn the_rows_of_another_list_do_not_explain_a_pulled_row() {
    let half = |x: f64, w: f64, cells: Vec<UiNode>| {
        node(Role::CollectionView, "", [x, 100.0, w, 700.0], cells)
    };
    let folders = half(0.0, 250.0, vec![row("Work", [-107.0, 160.0, 250.0, 52.0])]);
    let mails = half(150.0, 243.0, vec![row("Bob", [150.0, 160.0, 243.0, 52.0])]);
    let p = list(Role::ScrollView, LIST, vec![folders, mails]);
    assert_eq!(drags(&p, 186.0, (5.0, 140.0)).0, ButtonsShow);
}

/// The buttons an older table lays on a row are read together, row by row.
#[test]
fn the_buttons_on_a_row_are_read_together() {
    let table = |cells: &[[f64; 4]], buttons: &[[f64; 4]]| {
        let mut kids: Vec<UiNode> = cells.iter().map(|f| row("Row", *f)).collect();
        kids.extend(buttons.iter().map(|f| button("Button", *f)));
        list(Role::Table, LIST, kids)
    };
    // Three buttons as high as the row reach past its middle; they end at its right side.
    let whole = [0.0, 153.0, 393.0, 53.0];
    let three = [153.0, 233.0, 313.0].map(|x| [x, 153.0, 80.0, 53.0]);
    let p = table(&[whole], &three);
    assert_eq!(drags(&p, 180.0, (5.0, 150.0)), (ButtonsShow, Goes(145)));
    // One row beside the other: each shows its own.
    let two = [[0.0, 153.0, 190.0, 53.0], [203.0, 153.0, 190.0, 53.0]];
    let p = table(
        &two,
        &[[8.0, 157.0, 64.0, 44.0], [321.0, 157.0, 64.0, 44.0]],
    );
    assert_eq!(drags(&p, 180.0, (80.0, 185.0)), (ButtonsShow, ButtonsShow));
    let inset = [20.0, 153.0, 330.0, 53.0];
    // Three on the left nearly fill it.
    let three = [24.0, 124.0, 224.0].map(|x| [x, 157.0, 95.0, 44.0]);
    let p = table(&[inset], &three);
    assert_eq!(drags(&p, 180.0, (321.0, 349.0)).1, ButtonsShow);
    // A button that lies mostly beside the row is none of its buttons.
    let p = table(&[inset], &[[340.0, 157.0, 44.0, 44.0]]);
    assert_eq!(drags(&p, 180.0, (5.0, 330.0)), (Goes(148), Goes(148)));
}

/// Two columns in one list: a row pulled inside the list's own width is known by the strip
/// where it was.
#[test]
fn a_pulled_row_of_two_columns_is_known_by_its_strip() {
    let columns = |second: Vec<UiNode>| {
        let mut kids = vec![];
        for y in [100.0, 220.0] {
            kids.push(row("Left", [0.0, y, 190.0, 52.0]));
            kids.push(row("Right", [203.0, y, 190.0, 52.0]));
        }
        kids.extend(second);
        list(Role::CollectionView, LIST, kids)
    };
    let (left, right) = ([0.0, 160.0, 190.0, 52.0], [203.0, 160.0, 190.0, 52.0]);
    let pulled = columns(vec![
        row("Left", left),
        row("Right", [96.0, 160.0, 190.0, 52.0]),
        strip(right, &[("Delete", 290.0, 103.0)]),
    ]);
    assert_eq!(drags(&pulled, 186.0, WIDE), (ButtonsShow, Goes(85)));
    let pulled = columns(vec![
        row("Left", [116.0, 160.0, 190.0, 52.0]),
        row("Right", right),
        strip(left, &[("Read", 8.0, 100.0)]),
    ]);
    assert_eq!(drags(&pulled, 186.0, WIDE), (Goes(85), ButtonsShow));
    let both = columns(vec![
        row("Left", [60.0, 160.0, 190.0, 52.0]),
        row("Right", [150.0, 160.0, 190.0, 52.0]),
        strip(left, &[("Read", 0.0, 60.0)]),
        strip(right, &[("Delete", 330.0, 63.0)]),
    ]);
    assert_eq!(drags(&both, 186.0, WIDE), (ButtonsShow, ButtonsShow));
    let at_rest = columns(vec![row("Left", left), row("Right", right)]);
    assert_eq!(drags(&at_rest, 186.0, WIDE), (Goes(85), Goes(85)));
}

/// A list of a single line, and narrow rows pulled right out of their strip.
#[test]
fn a_strip_belongs_to_the_row_it_was_under() {
    let of = |kids: Vec<UiNode>| list(Role::CollectionView, LIST, kids);
    // The strip lies partly under the row.
    let p = of(vec![
        row("Left", [0.0, 160.0, 190.0, 52.0]),
        row("Right", [96.0, 160.0, 190.0, 52.0]),
        strip([203.0, 164.0, 190.0, 44.0], &[("Delete", 290.0, 103.0)]),
    ]);
    assert_eq!(drags(&p, 186.0, WIDE).0, ButtonsShow);
    // Nearly the whole row was pulled away: the strip is as large as the row.
    let p = of(vec![
        row("Bob", [60.0, 160.0, 150.0, 52.0]),
        strip([200.0, 160.0, 150.0, 52.0], &[("Delete", 260.0, 90.0)]),
    ]);
    assert_eq!(drags(&p, 186.0, (65.0, 205.0)).0, ButtonsShow);
    // Only the bare part is drawn as a strip; the rows above and below show where the row
    // belongs.
    let shifted = |x: f64, strip: UiNode| {
        of(vec![
            row("Anna", [200.0, 100.0, 150.0, 52.0]),
            row("Bob", [x, 160.0, 150.0, 52.0]),
            row("Carol", [200.0, 220.0, 150.0, 52.0]),
            strip,
        ])
    };
    let bare = strip([243.0, 160.0, 107.0, 52.0], &[("Delete", 260.0, 90.0)]);
    let p = shifted(93.0, bare);
    assert_eq!(drags(&p, 186.0, (100.0, 240.0)).0, ButtonsShow);
    // A box further away in the same line is something else, and so is one beside a row
    // that is where the others are.
    for (x, name) in [(300.0, "See all"), (0.0, "New")] {
        let far = strip([x, 160.0, 40.0, 40.0], &[(name, x + 2.0, 36.0)]);
        let there = drags(&shifted(93.0, far), 186.0, (100.0, 240.0));
        assert_eq!(there, (Goes(80), Goes(80)), "{name}");
    }
    let beside = strip([350.0, 160.0, 40.0, 40.0], &[("More", 352.0, 36.0)]);
    let p = shifted(200.0, beside);
    assert_eq!(drags(&p, 186.0, (205.0, 345.0)), (Goes(80), Goes(80)));
}

/// What scrolls sideways reaches past its list too, but its neighbours move with it; a
/// button beside the last card or floating over a table is no row's button.
#[test]
fn cards_pages_and_floating_buttons_are_no_pulled_rows() {
    let pages = [-393.0, 0.0, 393.0].map(|x| row("Page", [x, 100.0, 393.0, 600.0]));
    let pager = list(
        Role::CollectionView,
        [0.0, 100.0, 393.0, 600.0],
        pages.into(),
    );
    assert_eq!(drags(&pager, 300.0, WIDE), (HALF, HALF));

    let cards = |last: Option<UiNode>| {
        let mut kids: Vec<UiNode> = [-70.0, 92.0, 254.0]
            .map(|x| row("Card", [x, 110.0, 150.0, 110.0]))
            .into();
        kids.extend(last);
        list(Role::CollectionView, [0.0, 100.0, 393.0, 130.0], kids)
    };
    assert_eq!(drags(&cards(None), 160.0, WIDE), (Goes(80), Goes(80)));
    // "See all" after the last card, in a box of its own: apart, touching the card, two
    // points over it, or as wide as a card but lower.
    for box_ in [
        [264.0, 110.0, 100.0, 110.0],
        [252.0, 110.0, 100.0, 110.0],
        [250.0, 110.0, 100.0, 110.0],
        [250.0, 130.0, 150.0, 60.0],
    ] {
        let kids = vec![
            row("Card", [-60.0, 110.0, 150.0, 110.0]),
            row("Card", [102.0, 110.0, 150.0, 110.0]),
            strip(box_, &[("See all", box_[0] + 6.0, box_[2] - 12.0)]),
        ];
        let footer = list(Role::CollectionView, [0.0, 100.0, 393.0, 130.0], kids);
        let there = drags(&footer, 160.0, (105.0, 245.0));
        assert_eq!(there, (Goes(80), Goes(80)), "{box_:?}");
    }

    // A box higher than any row, with a button at the height of a row.
    let edit = button("Edit", [300.0, 160.0, 80.0, 40.0]);
    let tall = node(other("Other"), "", [0.0, 100.0, 393.0, 400.0], vec![edit]);
    let bob = row("Bob", [0.0, 153.0, 393.0, 53.0]);
    let p = mails(Role::CollectionView, vec![bob, tall]);
    assert_eq!(drags(&p, 180.0, WIDE), (HALF, HALF));

    // A round button over a table at rest: higher than a row, or on two of them.
    let table = |f: [f64; 4]| {
        mails(
            Role::Table,
            vec![row("Bob", [0.0, 153.0, 393.0, 53.0]), button("Compose", f)],
        )
    };
    for f in [[321.0, 150.0, 56.0, 60.0], [321.0, 180.0, 56.0, 50.0]] {
        assert_eq!(drags(&table(f), 190.0, (5.0, 300.0)), (HALF, HALF), "{f:?}");
    }
}

/// Where a grid of small cells is drawn.
const GRID: [f64; 4] = [16.0, 200.0, 361.0, 300.0];

/// Day `weekday` of week `week` of a month: small cells side by side, 50 points apart.
fn day(week: u32, weekday: u32) -> UiNode {
    let (week, weekday) = (f64::from(week), f64::from(weekday));
    row(
        "Day",
        [20.0 + 51.0 * weekday, 210.0 + 50.0 * week, 48.0, 46.0],
    )
}

/// Three weeks, and `more` in the same list.
fn month(more: Vec<UiNode>) -> Page {
    let mut kids: Vec<UiNode> = (0..21).map(|d| day(d / 7, d % 7)).collect();
    kids.extend(more);
    list(Role::CollectionView, GRID, kids)
}

/// The days of a month, the app icons of a share sheet: small cells side by side need a
/// drag of a size a finger can make, whatever else the list draws there.
#[test]
fn a_grid_of_small_cells_is_dragged_across() {
    let finger = (Goes(80), Goes(80));
    let plain = month(vec![]);
    assert_eq!(drags(&plain, 230.0, WIDE), finger);
    let one_day = month(vec![day(3, 0)]);
    assert_eq!(
        drags(&one_day, 380.0, WIDE),
        finger,
        "the last week has one day; the other weeks show that it is a grid"
    );
    // The same month under a line of app icons in a list of their own.
    let icon = |k: u32| row("App", [16.0 + 70.0 * f64::from(k), 110.0, 60.0, 60.0]);
    let icons = node(
        Role::CollectionView,
        "",
        [16.0, 105.0, 361.0, 70.0],
        (0..5).map(icon).collect(),
    );
    let mut days: Vec<UiNode> = (0..21).map(|d| day(d / 7, d % 7)).collect();
    days.push(day(3, 0));
    let days = node(Role::CollectionView, "", GRID, days);
    let both = list(Role::ScrollView, LIST, vec![icons, days]);
    assert_eq!(drags(&both, 380.0, WIDE), finger, "two lists");
    let shade = |f| node(other("Other"), "", f, vec![]);
    for (what, extra) in [
        ("the scroll bar", shade([371.0, 215.0, 3.0, 60.0])),
        (
            "a shade behind all weeks",
            shade([16.0, 215.0, 361.0, 280.0]),
        ),
        ("a line without height", shade([16.0, 230.0, 361.0, 0.0])),
        ("the next month", row("June", [20.0, 400.0, 350.0, 30.0])),
        ("the ring around today", day(0, 3)),
    ] {
        assert_eq!(drags(&month(vec![extra]), 230.0, WIDE), finger, "{what}");
    }
}

/// A small cell with nothing like it beside it is taken for a narrow row, which even a
/// short drag could delete: no drag.
#[test]
fn a_small_cell_alone_is_not_dragged_across() {
    let refused = (TooNarrow, TooNarrow);
    // Whether a cell with these others in its list refuses a drag that ends at its side.
    let refuses = |frame: [f64; 4], cell: [f64; 4], other: Vec<UiNode>| {
        let mut kids = vec![row("Cell", cell)];
        kids.extend(other);
        let p = list(Role::CollectionView, frame, kids);
        let there = drags(&p, cell[1] + 10.0, (0.0, cell[0] + cell[2]));
        assert!(there == refused || !matches!(there, (TooNarrow, _) | (_, TooNarrow)));
        there == refused
    };
    let small = [20.0, 210.0, 48.0, 46.0];
    assert!(refuses(GRID, small, vec![]));
    assert!(!refuses(GRID, small, vec![day(0, 1)]), "a pair");
    for (what, f) in [
        ("on the same place", [30.0, 210.0, 48.0, 46.0]),
        ("far away", [130.0, 210.0, 48.0, 46.0]),
        ("another width", [71.0, 210.0, 70.0, 46.0]),
        ("another height", [71.0, 210.0, 48.0, 70.0]),
        ("lower down", [71.0, 240.0, 48.0, 46.0]),
        ("a line between", [71.0, 210.0, 1.0, 46.0]),
        ("above the list", [71.0, 160.0, 48.0, 60.0]),
    ] {
        assert!(refuses(GRID, small, vec![row("Other", f)]), "{what}");
    }
    // A narrow list: two cells fill it by halves; a wider one is a row, and one beyond the
    // list's side is not in it.
    let narrow = [16.0, 200.0, 100.0, 300.0];
    let half = [16.0, 210.0, 50.0, 46.0];
    let second = |x: f64, w: f64| vec![row("Other", [x, 210.0, w, 46.0])];
    assert!(!refuses(narrow, half, second(66.0, 50.0)));
    assert!(refuses(narrow, half, second(66.0, 52.0)));
    assert!(refuses(narrow, half, second(100.0, 50.0)));
    // A row three times as wide as it is high is a row, also beside its like.
    let wide = [20.0, 210.0, 130.0, 46.0];
    let long = vec![row("Other", [155.0, 210.0, 140.0, 46.0])];
    assert!(refuses(GRID, wide, long));
    // Two dots are too small to be told from two lines.
    let dot = [20.0, 210.0, 14.0, 14.0];
    let dots = vec![row("Dot", [40.0, 210.0, 14.0, 14.0])];
    assert!(refuses(GRID, dot, dots));
    // A button in a box is no cell of the list.
    let boxed = node(
        other("Other"),
        "",
        [60.0, 205.0, 300.0, 280.0],
        vec![button("Button", [71.0, 210.0, 48.0, 46.0])],
    );
    assert!(refuses(GRID, small, vec![boxed]));
    // A cell is a row whatever it holds: here a picture.
    let photo = node(
        Role::Cell,
        "",
        small,
        vec![node(Role::Image, "", small, vec![])],
    );
    let p = list(Role::CollectionView, GRID, vec![photo]);
    assert_eq!(drags(&p, 230.0, (0.0, 68.0)), refused);
}

/// A row drawn higher than the distance to the next row is as high as that distance: a
/// list in three columns does not pass for a grid of cards, in whatever order its rows
/// stand in the tree and whether they are cells or plain boxes with a text.
#[test]
fn a_row_is_as_high_as_the_distance_to_the_next_one() {
    let line = |f: [f64; 4], cell: bool| {
        let mut n = row("Name", f);
        if !cell {
            n.role = other("Other");
        }
        n
    };
    let place = |k: u32, apart: f64| {
        let (column, line) = (f64::from(k / 3), f64::from(k % 3));
        [20.0 + 118.0 * column, 210.0 + apart * line, 110.0, 60.0]
    };
    for cell in [true, false] {
        for order in [[0, 1, 2, 3, 4, 5, 6, 7, 8], [8, 7, 6, 5, 4, 3, 2, 1, 0]] {
            let drag = |apart: f64| {
                let kids = order.map(|k| line(place(k, apart), cell)).into();
                drags(&list(Role::CollectionView, GRID, kids), 220.0, WIDE)
            };
            let what = format!("{cell} {order:?}");
            assert_eq!(drag(64.0), (Goes(80), Goes(80)), "{what}");
            assert_eq!(drag(30.0), (TooNarrow, TooNarrow), "{what}");
        }
    }
    // One column of cards beside one of rows: the rows decide.
    let mut kids = vec![];
    for k in 0..3 {
        let k = f64::from(k);
        kids.push(row("Card", [20.0, 210.0 + 64.0 * k, 110.0, 60.0]));
        kids.push(row("Name", [138.0, 210.0 + 30.0 * k, 110.0, 60.0]));
    }
    let p = list(Role::CollectionView, GRID, kids);
    assert_eq!(drags(&p, 220.0, WIDE), (TooNarrow, TooNarrow));
}

/// The rows of a page are read once for all the drags on it, and that one reading sees more
/// beside a cell than a drag over it does: the neighbour that hangs lower makes it one of a
/// grid, which spares it the refusal. A page with such a cell is asked about for each drag.
#[test]
fn a_page_with_a_grid_is_not_let_pass_as_a_whole() {
    let mut cells = vec![
        row("Left", [20.0, 200.0, 100.0, 100.0]),
        row("Lower", [130.0, 240.0, 100.0, 100.0]),
    ];
    // Between the two in the order of the rows.
    cells.extend([250.0, 285.0, 320.0, 355.0].map(|x| row("Small", [x, 215.0, 30.0, 30.0])));
    let p = list(Role::CollectionView, LIST, cells);
    let across = (30.0, 110.0);
    assert_eq!(drags(&p, 205.0, across), (TooNarrow, TooNarrow));
    assert_eq!(drags(&p, 270.0, across), (Goes(80), Goes(80)));
    assert!(!jarvis_safety::rows_let_drags_pass(
        &p.screen,
        Some(&p.tree())
    ));
}
