//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in the facts of a
//! question: which text names what a button acts on, which numbers belong together, how a long
//! name or list is cut, and where something lies in the raw tree.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::strength::build::{node, other, page, window, Page};
use super::*;
use crate::foreign::time_shaped;
use jarvis_proto::{ParamKind, Rect, UiNode};

fn text(label: &str, f: [f64; 4]) -> UiNode {
    node(Role::StaticText, label, f, vec![])
}

fn line(label: &str, y: f64) -> UiNode {
    text(label, [16.0, y, 361.0, 20.0])
}

fn button(label: &str, f: [f64; 4]) -> UiNode {
    node(Role::Button, label, f, vec![])
}

fn on(kids: Vec<UiNode>) -> Page {
    Page::new(vec![window(vec![page(kids)])])
}

/// Nothing is inside itself, and what holds the whole screen is no one's container.
#[test]
fn the_whole_app_is_no_ones_container() {
    let p = on(vec![
        button("Pay", [16.0, 100.0, 361.0, 44.0]),
        line("Thanks", 160.0),
    ]);
    let t = p.tree();
    let pay = p.find("Pay");
    let own = t.source(pay).unwrap();
    // 0 is the application, 1 its window, 2 the page, 3 the button.
    assert_eq!(own, 3);
    assert_eq!(t.ancestors(pay), [2, 1]);
    assert!(t.inside(pay, 2) && t.node_inside(own, 2));
    assert!(!t.inside(pay, own) && !t.node_inside(own, own));
}

/// A tool's own words and a length of time are not text the model wrote; anything else in the
/// same place is, a code read elsewhere too.
#[test]
fn only_a_tools_own_words_are_not_the_models() {
    let param = |name: &str, kind: ParamKind| jarvis_proto::ToolParam {
        name: name.into(),
        description: String::new(),
        kind,
        required: true,
    };
    let timer = ToolSpec {
        name: "timer".into(),
        description: "Starts a timer".into(),
        params: vec![
            param(
                "sound",
                ParamKind::Choice(vec!["bell".into(), "sea".into()]),
            ),
            param("length", ParamKind::Duration),
        ],
        tier: jarvis_proto::Tier::Native,
        risk: RiskCategory::None,
        app: None,
        self_contained: true,
        public_fact: false,
        always_ask: false,
        keywords: vec![],
    };
    let owned = |sound: &str, length: &str, read_elsewhere: bool| {
        let call = Action::CallTool {
            name: "timer".into(),
            args: serde_json::json!({ "sound": sound, "length": length }),
        };
        let asked = ["Set a timer for ten minutes"];
        egress_owned_by(&call, &asked, Some(&timer), read_elsewhere)
    };
    assert!(owned("bell", "00:10:00", false));
    assert!(!owned("my code is 4711", "00:10:00", false));
    assert!(!owned("bell", "48213377", false));
    assert!(!owned("bell", "00:10:00", true));
    for (s, is) in [
        ("07:30:00", true),
        ("2026-12-24", true),
        ("2026-12-24T07:30", true),
        ("07-30-00", false),
        ("07:3a:00", false),
        ("2026/12/24", false),
        ("2026-12-24 07:30", false),
        ("1234567890", false),
        ("07:30", false),
        ("", false),
    ] {
        assert_eq!(time_shaped(s), is, "{s:?}");
    }
}

/// A switch the core has no name for is a switch: the question says which way it turns. What
/// a protected field holds is no value to show.
#[test]
fn a_toggle_is_a_switch_and_a_protected_field_is_no_value() {
    let of = |role: Role, value: &str| {
        let mut n = node(role, "Auto-renew", [16.0, 100.0, 361.0, 44.0], vec![]);
        n.value = Some(value.into());
        let p = on(vec![n]);
        p.find("Auto-renew").clone()
    };
    for (role, value, is_on) in [
        (Role::Switch, "1", Some(true)),
        (other("Toggle"), "1", Some(true)),
        (other("CheckBox"), "0", Some(false)),
        (other("SwitchRow"), "off", Some(false)),
        (Role::Switch, "maybe", None),
        (Role::Button, "1", None),
    ] {
        assert_eq!(switch_is_on(&of(role.clone(), value)), is_on, "{role:?}");
    }
    // What a slider or a field is set to is not part of its name.
    for role in [Role::Slider, Role::SecureTextField, Role::TextField] {
        assert_eq!(fact_text(&of(role, "70")), "Auto-renew");
    }
    assert_eq!(fact_text(&of(Role::Cell, "70")), "Auto-renew 70");
    let mut hidden = of(Role::TextField, "x");
    assert!(is_value_field(&hidden));
    hidden.secure = true;
    assert!(!is_value_field(&hidden));
    let mut by_role = of(Role::SecureTextField, "x");
    by_role.secure = false;
    assert!(!is_value_field(&by_role));
}

/// A note may quote what a text shows, and an amount in an amount field; never what else a
/// field or a slider holds.
#[test]
fn a_note_quotes_no_field_but_an_amount() {
    for (role, name, value, may) in [
        (Role::StaticText, "Status", "Paid", true),
        (Role::TextField, "Amount", "500", true),
        (Role::Slider, "Tip", "20", true),
        (Role::TextField, "Amount", "call me later", false),
        (Role::TextField, "Message", "500", false),
        (Role::Slider, "Brightness", "70 percent", false),
    ] {
        assert_eq!(value_quotable(&role, name, None, value), may, "{name}");
    }
}

/// The texts beside a button that say more than the button, and the texts above it that name
/// its item. A picture-high text and one that only repeats the button name nothing.
#[test]
fn a_button_is_named_by_the_texts_around_it() {
    let buy = |label: &str, y: f64| button(label, [280.0, y, 97.0, 44.0]);
    let tall = |label: &str| text(label, [16.0, 0.0, 100.0, 800.0]);
    let p = on(vec![
        tall("Summer sale"),
        text("Socks", [16.0, 110.0, 100.0, 20.0]),
        text("$5.00", [130.0, 110.0, 60.0, 20.0]),
        buy("Buy socks", 100.0),
        text("Order #1001", [16.0, 200.0, 361.0, 20.0]),
        text("Placed Nov 20", [16.0, 220.0, 361.0, 20.0]),
        // Right on top of the button, without a gap.
        button("Delete order", [16.0, 240.0, 361.0, 44.0]),
    ]);
    let t = p.tree();
    let labels = |found: Vec<&Element>| found.iter().map(|e| e.label.clone()).collect::<Vec<_>>();
    assert_eq!(labels(row_texts(p.find("Buy socks"), &p.screen)), ["$5.00"]);
    assert_eq!(
        labels(item_texts(p.find("Delete order"), &p.screen, Some(&t))),
        ["Order #1001", "Placed Nov 20"]
    );
    // How high a text may be and still name a row; without a screen size, any.
    let sized = |h: f64, screen: f64| {
        let q = on(vec![text("Socks", [16.0, 0.0, 100.0, h])]);
        let mut s = q.screen.clone();
        s.size.height = screen;
        row_sized(q.find("Socks"), &s)
    };
    assert!(sized(20.0, 852.0) && sized(400.0, 852.0));
    assert!(!sized(500.0, 852.0) && !sized(0.0, 852.0));
    assert!(sized(500.0, 0.0) && sized(500.0, f64::NAN));
}

/// The amounts of a page as they are ranked for the question about `target`, with the raw
/// tree and without it.
fn amounts(p: &Page, target: &str) -> [Vec<String>; 2] {
    let tree = p.tree();
    [Some(&tree), None].map(|tree| {
        let anchor = Anchor::new(Some(p.find(target)), tree);
        let facts = amount_facts(&p.screen, &anchor, &LeftOut::default());
        facts.into_iter().map(|f| f.text).collect()
    })
}

/// Which total stands nearest the button: first the one in its own row, then the one
/// closest, up, down or to the side. An exact total goes before a sentence with "total".
#[test]
fn the_nearest_total_is_measured_from_the_button() {
    let pay = |f: [f64; 4]| button("Pay", f);
    // A bar at the bottom: its total is in the button's row, far to the left; the other total
    // is just above the button.
    let bar = on(vec![
        text("Total before tax $18.00", [260.0, 706.0, 120.0, 20.0]),
        text("Total with tax $20.00", [0.0, 742.0, 90.0, 20.0]),
        pay([300.0, 730.0, 80.0, 44.0]),
    ]);
    for list in amounts(&bar, "Pay") {
        assert_eq!(list, ["Total with tax $20.00", "Total before tax $18.00"]);
    }
    // Around a button in the middle: the closest first, in every direction.
    let at = |label: &str, dx: f64, dy: f64| text(label, [180.0 + dx, 400.0 + dy, 40.0, 20.0]);
    let around = on(vec![
        at("Total A $1.00", -160.0, -100.0),
        at("Total B $2.00", 150.0, -90.0),
        at("Total C $3.00", 0.0, -170.0),
        at("Total D $4.00", 0.0, 160.0),
        at("Total E $5.00", 100.0, 100.0),
        pay([180.0, 400.0, 40.0, 20.0]),
    ]);
    for list in amounts(&around, "Pay") {
        assert_eq!(
            list,
            [
                "Total E $5.00",
                "Total D $4.00",
                "Total C $3.00",
                "Total B $2.00",
                "Total A $1.00"
            ]
        );
    }
    // A total without a place on the screen is far away, whatever its line.
    let placeless = on(vec![
        text("Total A $1.00", [180.0, 405.0, 0.0, 0.0]),
        text("Total B $2.00", [180.0, 100.0, 40.0, 20.0]),
        pay([180.0, 400.0, 40.0, 20.0]),
    ]);
    for list in amounts(&placeless, "Pay") {
        assert_eq!(list, ["Total B $2.00", "Total A $1.00"]);
    }
    // A sentence nearer the button does not go before the order's own total.
    let bundle = on(vec![
        line("Order total $512.40", 100.0),
        line("Bundle total value $9,000.00", 300.0),
        pay([16.0, 330.0, 361.0, 44.0]),
    ]);
    for list in amounts(&bundle, "Pay") {
        assert_eq!(
            list,
            ["Order total $512.40", "Bundle total value $9,000.00"]
        );
    }
}

/// A sign and the number beside it are one amount; not a sign and a number of another line,
/// nor a number and the word after it. An amount with words of its own needs no others.
#[test]
fn a_sign_and_the_number_beside_it_are_one_amount() {
    let at = |label: &str, x: f64, y: f64| text(label, [x, y, 60.0, 20.0]);
    let p = on(vec![
        at("Fee", 16.0, 100.0),
        at("$", 80.0, 100.0),
        at("25", 144.0, 100.0),
        // A lone sign, and a count in the next line.
        at("$", 16.0, 140.0),
        at("3", 16.0, 170.0),
        // Words beside an amount that names itself.
        at("6 items", 16.0, 200.0),
        text("Shoes $90.00", [144.0, 200.0, 200.0, 20.0]),
        // A bare amount takes the words of its row, not its other numbers.
        at("Socks", 16.0, 240.0),
        at("2", 80.0, 240.0),
        at("$10.00", 144.0, 240.0),
        at("$8.00", 208.0, 240.0),
        button("Pay", [16.0, 500.0, 361.0, 44.0]),
    ]);
    let [list, _] = amounts(&p, "Pay");
    assert_eq!(
        list,
        ["Shoes $90.00", "Fee $25", "Socks $10.00", "Socks $8.00"]
    );
    for (sign, is) in [
        ("$", true),
        // Written before the number only.
        ("R$", true),
        ("US$", true),
        ("kr", true),
        ("USD", true),
        ("z\u{142}", true),
        ("5$", false),
        ("Fee", false),
        ("", false),
    ] {
        assert_eq!(lone_currency(sign), is, "{sign:?}");
    }
}

/// Large sums are amounts too; a number "per box" is none.
#[test]
fn a_million_is_an_amount_and_a_price_per_box_is_none() {
    for (value, is) in [
        ("250 000", true),
        ("1,234,567.89", true),
        ("$1,250,000.00", true),
        ("9 per month", true),
        ("9 per box", false),
        ("5 a piece", false),
    ] {
        assert_eq!(money_or_number(value), is, "{value:?}");
    }
    // One currency between two numbers belongs to one amount.
    let chars: Vec<char> = "Fee 500 EUR 600 now".chars().collect();
    assert_eq!(amount_ranges(&chars), [(4, 15)]);
}

/// A number takes the thousands a space of any width or an apostrophe groups, and nothing that
/// is no such group (P42A-1).
#[test]
fn thousands_grouped_by_spaces_are_one_number() {
    for gap in [' ', '\u{A0}', '\u{202F}', '\u{2009}', '\'', '’'] {
        for (written, value) in [
            ("12_345,67 EUR", 12_345.67),
            ("EUR 1_234_567,00", 1_234_567.0),
            ("€1_990", 1_990.0),
            ("5_000 €", 5_000.0),
            ("٥_٠٠٠ €", 5_000.0),
        ] {
            let text = format!("Total {} now", written.replace('_', &gap.to_string()));
            let chars: Vec<char> = text.chars().collect();
            assert_eq!(
                amount_ranges(&chars),
                [(6, chars.len() - 4)],
                "{gap:?}: {text}"
            );
            assert_eq!(amount_value(&text), Some(value), "{gap:?}: {text}");
        }
    }
    for (text, amount) in [
        // Two spaces, four digits, a group of two or of four, a number with cents before it.
        ("Room 12  345,67 EUR", "345,67 EUR"),
        ("Order 2026 500 EUR", "500 EUR"),
        ("Room 12 34 EUR", "34 EUR"),
        ("Room 12 3456 EUR", "3456 EUR"),
        ("From 5.00 500 EUR", "500 EUR"),
    ] {
        let chars: Vec<char> = text.chars().collect();
        let found: Vec<String> = amount_ranges(&chars)
            .into_iter()
            .map(|(a, b)| chars[a..b].iter().collect())
            .collect();
        assert_eq!(found, [amount], "{text}");
    }
}

/// Wherever a long name is cut, an amount in it stays whole.
#[test]
fn a_cut_never_goes_through_an_amount() {
    for (before, after) in (0..90).map(|k| (k, 90)).chain((0..90).map(|k| (90, k))) {
        let filler = |n: usize| "x".repeat(n % 3) + &" ab".repeat(n / 3);
        let name = format!("{} USD 5,000.00 {}", filler(before), filler(after));
        for max in [40, 60] {
            let shown = Quote::new(&name, 0).render(Room::brief(max));
            assert!(shown.contains("USD 5,000.00"), "{before} {after}: {shown}");
        }
    }
}

/// Of very many fields the ones beyond the bound are counted.
#[test]
fn fields_beyond_the_bound_are_counted() {
    let field = |k: usize| {
        let y = 100.0 + 10.0 * k as f64;
        node(
            Role::TextField,
            &format!("Field {k}"),
            [16.0, y, 361.0, 10.0],
            vec![],
        )
    };
    let p = on((0..MAX_LISTED_INPUTS + 3).map(field).collect());
    let (list, more) = field_facts(&p.screen, &p.screen, None, None, &[], &[]);
    assert_eq!((list.len(), more), (MAX_LISTED_INPUTS, 3));
    // What is not listed is counted, with what was not even read.
    let list = |n: usize, beyond: usize, max: usize| {
        fact_list("Fields", n, beyond, max, |k| ["a", "b", "c", "d"][k].into())
    };
    assert_eq!(list(4, 3, 2).unwrap(), "Fields: a; b and 5 more");
    assert_eq!(list(4, 3, 0).unwrap(), "Fields: 7 not shown");
    assert_eq!(list(0, 3, 2).unwrap(), "Fields: 3 not shown");
    assert_eq!(list(0, 0, 2), None);
}

/// The line "Amounts on screen" about `target` in at most `room` characters.
fn slot(p: &Page, target: &str, room: usize) -> String {
    let tree = p.tree();
    let anchor = Anchor::new(Some(p.find(target)), Some(&tree));
    let line = amounts_slot(&amount_facts(&p.screen, &anchor, &LeftOut::default()), room);
    line.strip_prefix(". Amounts on screen").unwrap().to_owned()
}

/// With little room every total of the page stays before anything else, and the largest
/// amount stays however many charges rank before it.
#[test]
fn totals_and_the_largest_amount_stay_when_room_is_short() {
    let pay = || button("Pay", [16.0, 450.0, 361.0, 44.0]);
    let three = on(vec![
        line("Total $900.00", 100.0),
        line("Grand total $50.00", 200.0),
        line("Socks $4.00", 300.0),
        line("Hat $5.00", 330.0),
        line("Order total $20.00", 400.0),
        pay(),
    ]);
    for (room, shown) in [
        (
            200,
            " (3 totals): Order total $20.00; Grand total $50.00; Total $900.00; Hat $5.00; \
             Socks $4.00",
        ),
        (67, " (3 totals): $20.00; $50.00; $900.00 and 2 more"),
        (50, ": $20.00; $50.00 and 3 more"),
    ] {
        assert_eq!(slot(&three, "Pay", room), shown, "{room}");
    }
    let charge = |k: u32| line(&format!("Charge {k} $1{k}.00"), 130.0 + 30.0 * f64::from(k));
    let mut kids = vec![line("Order total $42.10", 100.0)];
    kids.extend((1..=6).map(charge));
    kids.push(line("Compare at $1,200.00", 400.0));
    kids.push(pay());
    let many = on(kids);
    for (room, shown) in [
        (
            200,
            ": Order total $42.10; Charge 6 $16.00; Charge 5 $15.00; Charge 4 $14.00; \
             Compare at $1,200.00 and 3 more",
        ),
        (60, ": $42.10; $16.00; $1,200.00 and 5 more"),
        (50, ": $42.10; $1,200.00 and 6 more"),
    ] {
        assert_eq!(slot(&many, "Pay", room), shown, "{room}");
    }
}

/// One entry of "To/Account": the whole name while there is room, then its start and its
/// end with the count of what is left out; only at the very least the field's name is cut.
#[test]
fn a_recipient_is_cut_last() {
    let to = |head: &str, value: &str, field: Option<usize>| {
        // Review pass 41 (F4): what the screen says stands in the quote with its heading.
        let head_of = |name: &str| match field {
            Some(_) => format!("{name}: \""),
            None => format!("\"{name}: "),
        };
        let name = FieldName::new(head);
        Recipient {
            head: head_of(&name.full),
            short_head: head_of(&name.short),
            value: value.into(),
            beyond: 0,
            lookalike: false,
            field,
        }
    };
    let name = "Mallory's Merchandise and Payments Ltd, account ending 4471";
    let field = to("Recipient's account name", name, Some(0));
    let said = to("Pay to", name, None);
    // Review pass 41 (F2, F4): the field's name as a question writes it, and shortened only
    // when that saves room (was `Recipient's\u{2026}`); the screen's heading in the quote.
    let whole = format!("'Recipient\u{2019}s account name': \"{name}\"");
    assert_eq!(recipient_text(&field, 60, false), whole);
    assert_eq!(
        recipient_text(&field, 30, false),
        "'Recipient\u{2019}s account name': \"Mallory's Merch … ending 4471\" (32 not shown)"
    );
    assert_eq!(
        recipient_text(&field, 0, true),
        "'Recipient\u{2019}s account name': \"Mallory's … ending 4471\" (38 not shown)"
    );
    assert_eq!(
        recipient_text(&said, 0, true),
        "\"Pay to: Mallory's … ending 4471\" (38 not shown)"
    );
    // What is shown and what is not add up, at any length.
    let long = "a".repeat(80);
    for cap in 24..80 {
        let (shown, left) = recipient_cut(&long, cap);
        assert_eq!(shown.matches('a').count() + left, 80, "{cap}");
    }
    // Two spellings of one name are one recipient; a handle is not the word without its @.
    assert_eq!(recipient_key("Anna Smith."), recipient_key("anna-smith"));
    assert_ne!(recipient_key("@anna"), recipient_key("anna"));
}

/// Who is paid by what a page says: the name may stand right under its heading. "Account 2"
/// is the payer's second account, "Account name 2" the second payee's name.
#[test]
fn a_payees_name_stands_right_under_its_heading() {
    let p = on(vec![
        line("Pay to", 100.0),
        line("Mallory's Merch", 120.0),
        line("Send to", 200.0),
        line("Too far away", 260.0),
        button("Pay", [16.0, 450.0, 361.0, 44.0]),
    ]);
    let tree = p.tree();
    let anchor = Anchor::new(Some(p.find("Pay")), Some(&tree));
    let paid = recipient_facts(&p.screen, &anchor, &LeftOut::default());
    assert_eq!(
        paid.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(),
        ["Pay to: Mallory's Merch"]
    );
    for (name, is) in [
        ("Account", true),
        ("Account name 2", true),
        ("Account number 2", true),
        ("Account 2", false),
        ("To 2", false),
        ("-To-", true),
        ("'To'", true),
    ] {
        assert_eq!(recipient_field_name(name), is, "{name}");
    }
}

/// Of many recipients some are shown and the others counted.
#[test]
fn recipients_that_are_not_shown_are_counted() {
    let entry = |k: usize| Recipient {
        head: "To: \"".into(),
        short_head: "To: \"".into(),
        value: format!("Person {k}"),
        beyond: 0,
        lookalike: false,
        field: Some(k),
    };
    let six: Vec<Recipient> = (0..6).map(entry).collect();
    let line = |budget: usize| {
        let (rows, shown, _) = recipients_slot(&six, &[], (6, 0), false, budget);
        (render_rows(&rows), shown.len())
    };
    let (all, shown) = line(400);
    assert!(all.starts_with(". To/Account (6 different): To: \"Person 0\"; "));
    assert!(all.ends_with(&format!(" and {} more", 6 - shown)), "{all}");
    assert_eq!(all.matches("Person").count(), shown);
    let (one, shown) = line(60);
    assert_eq!(
        (one.as_str(), shown),
        (". To/Account (6 different): To: \"Person 0\" and 5 more", 1)
    );
}

/// The other facts give up their words before anything is cut off.
#[test]
fn the_other_facts_become_counts_when_room_is_short() {
    let chosen = |text: &str| Fact {
        text: text.into(),
        beyond: 0,
    };
    let field = |name: &str, state: FieldState| FieldFact {
        name: FieldName::new(name),
        state,
    };
    let facts = Facts {
        amounts: vec![],
        recipients: vec![],
        selected: vec![
            chosen("Express delivery tomorrow"),
            chosen("Gift wrapping with a card"),
        ],
        fields: vec![
            field("Street and house number", FieldState::Filled),
            field("City", FieldState::Empty),
        ],
        fields_more: 0,
        note: String::new(),
    };
    let at = |budget: usize| {
        let (inline, rows) = other_slot(None, None, &facts, budget);
        assert!(inline.is_empty());
        let line = render_rows(&rows);
        assert!(line.chars().count() <= budget, "{budget}: {line}");
        line
    };
    assert_eq!(
        at(160),
        // (Review pass 41, F4: more than three words stand in quotes.)
        ". Selected: Express delivery tomorrow; \"Gift wrapping with a card\". Fields: 'Street \
         and house number' (filled); City (empty)"
    );
    assert_eq!(at(48), ". Selected: 2 options. Fields: 2 not shown");
    // Cut rows keep their kinds: each takes as many characters as its own text has.
    let rows = [
        row(QuestionRowKind::Selected, ". Selected: Pro"),
        row(QuestionRowKind::Fields, ". Fields: Name (filled)"),
    ];
    let cut = split_cut(&rows, ". Selected: Pro. Fields: N…");
    assert_eq!(
        cut,
        [
            row(QuestionRowKind::Selected, ". Selected: Pro"),
            row(QuestionRowKind::Fields, ". Fields: N…"),
        ]
    );
}

/// A control without a name is placed by its middle, not by its upper edge.
#[test]
fn a_control_is_placed_by_its_middle() {
    let at = |f: [f64; 4]| {
        let p = on(vec![button("x", f)]);
        where_on(p.find("x"), &p.screen)
    };
    let middle = "in the middle of the screen";
    // 200 to 600 of 852 high, 100 to 290 of 393 wide.
    assert_eq!(at([100.0, 200.0, 190.0, 400.0]), middle);
    assert_eq!(at([0.0, 250.0, 393.0, 300.0]), middle);
    // Without a screen size there is no upper or lower part.
    let p = on(vec![button("x", [16.0, 20.0, 100.0, 44.0])]);
    for (w, h) in [
        (0.0, 852.0),
        (393.0, 0.0),
        (f64::NAN, 852.0),
        (393.0, f64::INFINITY),
    ] {
        let mut s = p.screen.clone();
        s.size = jarvis_proto::Size::new(w, h);
        assert_eq!(where_on(p.find("x"), &s), "on the screen", "{w} {h}");
    }
}

fn field(label: &str, value: &str, y: f64) -> UiNode {
    let n = node(Role::TextField, label, [16.0, y, 361.0, 40.0], vec![]);
    if value.is_empty() {
        n
    } else {
        n.with_value(value)
    }
}

/// `fields` and a button in one form.
fn form(fields: Vec<UiNode>, pressed: &str) -> Page {
    let mut kids = fields;
    kids.push(button(pressed, [16.0, 400.0, 361.0, 44.0]));
    on(vec![node(
        other("Other"),
        "",
        [0.0, 60.0, 393.0, 400.0],
        kids,
    )])
}

/// The page with some of its fields scrolled away or covered: still there, not listed.
fn out_of_sight(mut p: Page, labels: &[&str]) -> Page {
    for label in labels {
        let at = p.screen.elements.iter().position(|e| e.label == *label);
        p.screen.elements.remove(at.unwrap());
        p.sources.remove(at.unwrap());
    }
    for (e, index) in p.screen.elements.iter_mut().zip(1..) {
        e.index = index;
    }
    p
}

/// The question about `action`, asked in `category`, line by line.
fn lines(p: &Page, action: &Action, category: RiskCategory, typed: &[TypedText]) -> Vec<String> {
    let tree = p.tree();
    question_with(
        action,
        &p.screen,
        category,
        ScreenSource::Typed,
        Some(&tree),
        typed,
    )
    .into_iter()
    .map(|r| r.text)
    .collect()
}

fn typed(field: u64, text: &str) -> Vec<TypedText> {
    vec![TypedText {
        field,
        text: text.into(),
    }]
}

/// A question about something that sends nothing says what the form holds, if it holds
/// anything: in sight or not.
#[test]
fn a_form_is_named_only_when_it_holds_something() {
    let delete = |p: &Page| lines(p, &p.tap("Delete"), RiskCategory::Delete, &[]);
    let tap = "Tap \"Delete\" in Example";
    let empty = form(vec![field("Note", "", 100.0)], "Delete");
    assert_eq!(delete(&empty), [tap, ". Fields: Note (empty)"]);
    let filled = form(vec![field("Note", "milk", 100.0)], "Delete");
    let holds = ". The form holds: Note: \"milk\"";
    assert_eq!(delete(&filled), [tap, holds]);
    let covered = out_of_sight(filled, &["Note"]);
    assert_eq!(delete(&covered), [tap, &format!("{holds} (not listed)")]);
    assert_eq!(delete(&out_of_sight(empty, &["Note"])), [tap]);
}

/// Pressing a switch, a field or a picker sends nothing of its form; nor does tapping a
/// slider. Pulling the slider may.
#[test]
fn setting_a_value_sends_nothing() {
    let of = |role: Role| {
        let mut set = node(role, "Set", [16.0, 200.0, 361.0, 44.0], vec![]);
        set.value = Some("1".into());
        form(vec![field("Note", "milk", 100.0), set], "Send")
    };
    let sent = |p: &Page, action: &Action| {
        let tree = p.tree();
        let target = Some(p.find("Set"));
        let send = RiskCategory::SendMessage;
        what_is_sent(
            action,
            target,
            &p.screen,
            &p.screen,
            send,
            Some(&tree),
            &[],
            false,
        )
        .total
    };
    for role in [
        Role::Switch,
        other("Toggle"),
        Role::TextField,
        Role::Picker,
        Role::Slider,
    ] {
        let p = of(role.clone());
        assert_eq!(sent(&p, &p.tap("Set")), 0, "{role:?}");
    }
    let p = of(Role::Button);
    assert_eq!(sent(&p, &p.tap("Set")), 1);
    let p = of(Role::Slider);
    let pull = Action::Swipe {
        direction: jarvis_proto::Direction::Right,
        element: Some(p.find("Set").index),
    };
    assert_eq!(sent(&p, &pull), 1);
}

/// What Jarvis typed is named first, also in a field that is out of sight: by the field
/// itself, or by its words. Then the fields in sight, then the others, in their order.
#[test]
fn what_jarvis_typed_is_named_first_in_sight_or_not() {
    let page = form(
        vec![
            field("Street", "Main 5", 100.0),
            field("Town", "Ulm", 150.0),
            field("Bell", "Lee", 200.0),
            field("Floor", "Attic", 250.0),
        ],
        "Send",
    );
    let bell = page.find("Bell").fingerprint;
    let p = out_of_sight(page, &["Bell", "Floor"]);
    let order = |typed: &[TypedText]| {
        let line = lines(&p, &p.tap("Send"), RiskCategory::SendMessage, typed).remove(1);
        let mut at: Vec<(usize, &str)> = ["Street", "Town", "Bell", "Floor"]
            .into_iter()
            .map(|n| (line.find(n).unwrap(), n))
            .collect();
        at.sort_unstable();
        at.into_iter().map(|(_, n)| n).collect::<Vec<_>>()
    };
    assert_eq!(order(&[]), ["Street", "Town", "Bell", "Floor"]);
    assert_eq!(
        order(&typed(bell, "Li")),
        ["Bell", "Street", "Town", "Floor"]
    );
    assert_eq!(
        order(&typed(999, "Attic ")),
        ["Floor", "Street", "Town", "Bell"]
    );
    assert_eq!(order(&typed(999, " ")), ["Street", "Town", "Bell", "Floor"]);
}

/// A password out of sight is never read, whether iOS says so by the kind of field or by
/// its secure mark.
#[test]
fn a_password_out_of_sight_is_not_read() {
    let page = form(
        vec![
            field("Note", "milk", 100.0),
            field("Code", "hunter2", 150.0),
        ],
        "Send",
    );
    let p = out_of_sight(page, &["Note", "Code"]);
    for (role, secure) in [
        (Role::SecureTextField, false),
        (Role::TextField, true),
        (Role::SecureTextField, true),
    ] {
        let mut t = p.tree();
        let mut inputs = t.inputs.to_vec();
        inputs[1].role = role.clone();
        inputs[1].secure = secure;
        t.inputs = &inputs;
        let send = p.find("Send");
        for form in [
            form_of(send, &p.screen, Some(&t)),
            screen_form(&p.screen, Some(&t)),
        ] {
            assert!(form.has_secure, "{role:?} {secure}");
            assert_eq!(form.unlisted.len(), 1, "{role:?} {secure}");
            assert_eq!(form.unlisted[0].label.as_deref(), Some("Note"));
        }
    }
    // Return in a password field is no message: typing one has its own rule.
    let mut secure = field("Code", "", 150.0);
    secure.secure = true;
    let p = form(vec![field("Note", "milk", 100.0), secure], "Send");
    let enter = Action::Type {
        element: Some(p.find("Code").index),
        text: "x".into(),
        submit: true,
    };
    assert!(!presumed_submit(&enter, &p.screen, Some(&p.tree()), &[]));
}

/// A sign-in form holds an account's name and nothing else; a filled field out of sight that
/// is no account name makes it a form that sends.
#[test]
fn a_filled_field_out_of_sight_makes_a_sign_in_form_send() {
    let sign_in = |more: &str, value: &str| {
        let mut password = field("Password", "", 150.0);
        password.secure = true;
        let fields = vec![
            field("Email", "a@b.example", 100.0),
            password,
            field(more, value, 200.0),
        ];
        let p = out_of_sight(form(fields, "Continue"), &[more]);
        let tap = p.tap("Continue");
        presumed_submit(&tap, &p.screen, Some(&p.tree()), &typed(999, "x"))
    };
    assert!(sign_in("Message", "call me"));
    assert!(!sign_in("Message", ""));
    assert!(!sign_in("Phone", "555"));
}

/// Return alone sends a field whose text does not fit the question: that it is the whole
/// field and how long it is stays, however little room there is.
#[test]
fn return_alone_always_says_how_much_it_sends() {
    let p = on(vec![field("Message", "see you on Friday", 100.0)]);
    let t = p.find("Message");
    let sent = |open| Sent {
        fields: vec![sent_field(t, "", ValueLen { chars: 17, open }, true)],
        total: 1,
        listed: vec![t.index],
        mode: SendMode::ReturnAlone,
        sends: true,
    };
    let least = ", which sends the field's whole content (17 characters not shown)";
    for (room, shown) in [
        (
            90,
            ", which sends the field's whole content: \"see you on Friday\"",
        ),
        (59, least),
        (0, least),
    ] {
        assert_eq!(sends_slot(&sent(false), &[], room), shown, "{room}");
    }
    // iOS gave only the beginning of the text: no count is the whole count.
    let more = ", which sends the field's whole content (at least 17 characters not shown)";
    assert_eq!(sends_slot(&sent(true), &[], 0), more);
    assert_eq!(largest_fitting(1, 1, |_| true), Some(1));
    assert_eq!(largest_fitting(1, 9, |v| v <= 3), Some(3));
    assert_eq!(largest_fitting(1, 9, |v| v <= 9), Some(9));
    assert_eq!(largest_fitting(1, 9, |_| false), None);
    assert_eq!(largest_fitting(2, 1, |_| true), None);
}

/// Of more fields than are read, the ones nearest the button are, and all are counted.
#[test]
fn of_too_many_fields_the_nearest_are_read() {
    // A wide sheet, 5 across: the button is near its lower right corner.
    let at = |k: usize| {
        let (x, y) = (80.0 * (k % 5) as f64, 10.0 * (k / 5) as f64);
        node(Role::TextField, &format!("F{k}"), [x, y, 70.0, 8.0], vec![]).with_value("v")
    };
    let p = on((0..MAX_LISTED_INPUTS + 10).map(at).collect());
    let form = |p: &Page| -> Vec<u32> { p.screen.elements.iter().map(|e| e.index).collect() };
    assert_eq!(form(&p).len(), 210);
    let all = Form {
        listed: p.screen.elements.iter().collect(),
        unlisted: vec![],
        has_secure: false,
        unlisted_more: 0,
        root: None,
    };
    let centre = jarvis_proto::Point::new(355.0, 414.0);
    let sent = sent_of(all, SendMode::Tap, None, centre, true, &p.screen, &[]);
    assert_eq!((sent.fields.len(), sent.total), (200, 210));
    let read = |k: usize| sent.fields.iter().any(|f| f.name.full == format!("F{k}"));
    // The ten farthest: the top of the first column, and two beside it.
    let gone: Vec<usize> = (0..210).filter(|k| !read(*k)).collect();
    assert_eq!(gone, [0, 1, 5, 6, 10, 15, 20, 25, 30, 35]);
}

/// A question about money that shows no amount says so, on a payment and on a message beside
/// money; with an amount in it, or about anything else, it does not.
#[test]
fn an_amount_that_was_not_read_is_named() {
    const UNREAD: &str = ". Amount not read";
    let beside = |words: &str| form(vec![field("Note", "", 100.0), line(words, 200.0)], "Go");
    for (words, category, named) in [
        ("Balance 500", RiskCategory::Payment, true),
        ("nine hundred dollars", RiskCategory::Payment, true),
        ("nine hundred dollars", RiskCategory::SendMessage, true),
        ("nine hundred dollars", RiskCategory::PublicPost, true),
        ("nine hundred dollars", RiskCategory::Delete, false),
        ("Balance 500", RiskCategory::SendMessage, false),
        ("Balance", RiskCategory::Payment, false),
        ("Balance $500", RiskCategory::Payment, false),
    ] {
        let p = beside(words);
        let asked = lines(&p, &p.tap("Go"), category, &[]);
        assert_eq!(
            asked.iter().any(|l| l == UNREAD),
            named,
            "{words} {category:?}"
        );
    }
    // A number in the name of a protected field is no amount that was missed.
    let mut pin = field("Code 2", "", 100.0);
    pin.secure = true;
    let p = form(vec![pin], "Go");
    let asked = lines(&p, &p.tap("Go"), RiskCategory::Payment, &[]);
    assert!(!asked.iter().any(|l| l == UNREAD), "{asked:?}");
    // The note stays within the question's length, also when that is full without it.
    let story = "We take the train on Friday, the tickets are in the drawer under the map. ";
    let mut longest = 0;
    for length in 90..160 {
        let note = |k: usize| {
            let mut text = story.repeat(4);
            text.drain(..k);
            text.truncate(length);
            text
        };
        let p = on(vec![
            field("Message", &note(0), 100.0),
            field("Second", &note(9), 150.0),
            field("Third", &note(20), 200.0),
            button("Go", [16.0, 400.0, 361.0, 44.0]),
            line("nine hundred dollars", 600.0),
        ]);
        let asked = lines(&p, &p.tap("Go"), RiskCategory::SendMessage, &[]);
        assert!(asked.iter().any(|l| l == UNREAD), "{asked:?}");
        let all: usize = asked.iter().map(|l| l.chars().count()).sum();
        assert!(all <= MAX_SUMMARY_CHARS, "{length}: {all}");
        longest = longest.max(all);
    }
    assert!(longest > MAX_SUMMARY_CHARS - 5, "{longest}");
}

/// What the screen says about who is paid stands in the question about a button that does
/// not say what it does: every name, each once.
#[test]
fn the_question_names_everyone_the_screen_names() {
    let p = on(vec![
        line("Pay to: Anna", 100.0),
        line("Pay to: Bob", 130.0),
        line("Payee: Anna", 160.0),
        line("Pay to:  Anna", 190.0),
        field("How much?", "900", 220.0),
        field("Table", "Window", 270.0),
        button("Continue", [16.0, 400.0, 361.0, 44.0]),
    ]);
    let asked = lines(
        &p,
        &p.tap("Continue"),
        RiskCategory::Payment,
        &typed(999, "900"),
    );
    assert_eq!(
        asked,
        [
            "Tap \"Continue\" in Example",
            ". Sends: 'How much?': \"900\"; Table: \"Window\"",
            ". Recipient not verified",
            // The name nearest the button first.
            // Review pass 41 (F4): in quotes, as every text of the page.
            ". Screen says (2 different): \"Pay to: Anna\"; \"Payee: Anna\"; \"Pay to: Bob\"",
        ]
    );
    // A payment only by what the form holds: its number is named with the field, not the name
    // of who is paid, nor what is no number.
    let fields = vec![
        field("To", "Anna", 100.0),
        field("How much?", "900", 150.0),
        field("What for", "lunch", 200.0),
    ];
    let p = form(fields, "Continue");
    let asked = lines(
        &p,
        &p.tap("Continue"),
        RiskCategory::Payment,
        &typed(999, "900"),
    );
    assert_eq!(
        asked,
        [
            "Tap \"Continue\" in Example",
            ". Sends: 'How much?': \"900\"; To (shown above); What for: \"lunch\"",
            ". Amounts on screen: 'How much?': 900",
            ". To/Account: To: \"Anna\"",
        ]
    );
    // A number in a message is no amount.
    let p = form(
        vec![field("Message", "x", 100.0), field("Table", "12", 200.0)],
        "Continue",
    );
    let send = RiskCategory::SendMessage;
    let asked = lines(&p, &p.tap("Continue"), send, &typed(999, "x"));
    assert_eq!(
        asked,
        [
            "Tap \"Continue\" in Example",
            ". Sends: Message: \"x\"; Table: \"12\"",
        ]
    );
    // The names on the screen stay when nothing else is known about the recipient.
    let p = on(vec![
        line("To: Anna", 100.0),
        field("Message", "x", 220.0),
        button("Continue", [16.0, 400.0, 361.0, 44.0]),
    ]);
    let asked = lines(&p, &p.tap("Continue"), send, &typed(999, "x"));
    assert_eq!(
        asked,
        [
            "Tap \"Continue\" in Example",
            ". Sends: Message: \"x\"",
            ". Screen says: \"To: Anna\"",
        ]
    );
}

/// What a very long page is read of, and how many of its fields were left out.
fn read_of(p: &Page, target: &str) -> (Vec<String>, FactScreen) {
    let tree = p.tree();
    let read = fact_screen(&p.screen, Some(p.find(target).index), Some(&tree));
    let labels = read
        .screen
        .elements
        .iter()
        .map(|e| e.label.clone())
        .collect();
    (labels, read)
}

/// Of a very long strip the texts nearest the button to the left and the right are read. A
/// text is no field that was left out.
#[test]
fn a_very_long_strip_is_read_around_the_button() {
    let at = |k: usize| text(&format!("t{k}"), [10.0 * k as f64, 100.0, 8.0, 20.0]);
    let mut kids: Vec<UiNode> = (1..=400).map(at).collect();
    kids[199] = button("Go", [2000.0, 100.0, 8.0, 20.0]);
    kids.push(field("Note", "", 300.0));
    // A text without a place on the screen is not near anything.
    kids.push(text("nowhere", [2000.0, 100.0, 0.0, 0.0]));
    let (labels, read) = read_of(&on(kids), "Go");
    assert!(read.capped);
    assert_eq!((read.form_dropped, read.other_dropped), (0, 0));
    assert_eq!(labels.len(), MAX_FACT_ELEMENTS + 2);
    assert_eq!((labels[0].as_str(), labels[125].as_str()), ("t75", "Go"));
    assert_eq!(labels[250], "t325");
}

/// Who is paid is looked for on the whole page, however long it is and however long the
/// line; a heading alone is read with the name after it.
#[test]
fn who_is_paid_is_read_far_from_the_button() {
    let name = "Mallory's Merchandise and Payments Limited, Dublin, account ending 4471";
    let far = |label: &str, y: f64| line(label, 10_000.0 + y);
    let mut kids = vec![button("Go", [16.0, 0.0, 361.0, 44.0])];
    kids.extend((1..=300).map(|k| line(&format!("t{k}"), 20.0 * f64::from(k))));
    kids.push(far(&format!("Pay to: {name}"), 0.0));
    let edit = |label: &str, y: f64| button(label, [16.0, 10_000.0 + y, 361.0, 20.0]);
    kids.push(edit("Change", 30.0));
    kids.push(far("Recipient", 60.0));
    kids.push(far("Bob", 80.0));
    kids.push(far("Payee", 100.0));
    kids.push(edit("Edit", 120.0));
    kids.push(far("Total $900.00", 140.0));
    kids.push(far("Thanks", 160.0));
    let (labels, _) = read_of(&on(kids), "Go");
    let paid = format!("Pay to: {name}");
    let last: Vec<&str> = labels.iter().map(String::as_str).skip(251).collect();
    let read = [paid.as_str(), "Recipient", "Bob", "Payee", "Total $900.00"];
    assert_eq!(last, read);
}

/// The title of a screen: the text in its bar, else the bar's own name.
#[test]
fn a_screen_is_named_by_its_bar() {
    let bar = |label: &str, kids: Vec<UiNode>| {
        let bar = node(Role::NavigationBar, label, [0.0, 50.0, 393.0, 44.0], kids);
        let p = on(vec![line("Welcome", 200.0), bar]);
        screen_title(&p.screen, Some(&p.tree()), &LeftOut::default()).map(|t| t.text())
    };
    let title = || line("Inbox", 60.0);
    assert_eq!(bar("Mail", vec![title()]).as_deref(), Some("Inbox"));
    assert_eq!(bar("Mail", vec![]).as_deref(), Some("Mail"));
    assert_eq!(bar("", vec![]), None);
}

/// Pulling "slide to pay" asks about the order beside the slider, like a tap does.
#[test]
fn a_pulled_slider_is_asked_about_with_its_own_total() {
    let order = |f: [f64; 4], kids| node(other("Other"), "", f, kids);
    let slide = |label: &str, y: f64| node(Role::Slider, label, [16.0, y, 361.0, 44.0], vec![]);
    let p = on(vec![
        order(
            [0.0, 100.0, 393.0, 150.0],
            vec![line("Order total $20.00", 110.0), slide("Slide one", 170.0)],
        ),
        order(
            [0.0, 260.0, 393.0, 150.0],
            vec![
                line("Order total $900.00", 270.0),
                slide("Slide two", 300.0),
            ],
        ),
    ]);
    for (which, totals) in [
        ("Slide one", "Order total $20.00; Order total $900.00"),
        ("Slide two", "Order total $900.00; Order total $20.00"),
    ] {
        let pull = Action::Swipe {
            direction: jarvis_proto::Direction::Right,
            element: Some(p.find(which).index),
        };
        let asked = lines(&p, &pull, RiskCategory::Payment, &[]);
        let amounts = format!(". Amounts on screen (2 totals): {totals}");
        assert!(asked.contains(&amounts), "{asked:?}");
    }
}

/// How a link is shown: its port when it has one, nothing for a part it does not have, and
/// only when it is opened, not when it is merely typed.
#[test]
fn a_link_is_shown_with_its_port() {
    let long = "a-very-long-host-name-that-goes-on-and-on.payments.example";
    let (port, no_port) = (format!("{long}:8443"), format!("{long}:844x"));
    for (after, shown) in [
        ("a.example:8443/x", "a.example:8443, path and query \"/x\""),
        // The port of a long name is not taken for its end. Review pass 41 (F2): and the cut
        // is counted (was without).
        (
            port.as_str(),
            "a-very-long-\u{2026}-and-on.payments.example:8443 (22 not shown)",
        ),
        // (What is not shaped like a host, in quotes: F4.)
        (
            no_port.as_str(),
            "\"a-very-long-host-n \u{2026} yments.example:844x\" (26 not shown)",
        ),
        ("a.example:80andmoreofit", "\"a.example:80andmoreofit\""),
        ("a.example:/x", "\"a.example:\", path and query \"/x\""),
        ("a.example:80x", "\"a.example:80x\""),
        // The question's own brackets are never the page's.
        ("[::1]:8080", "\"(::1)\":8080"),
        ("::1", "\"::1\""),
    ] {
        assert_eq!(link_place(after, 40), shown, "{after}");
    }
    // The link and what it sends, a row of its own.
    let sms = |url: &str| open_url_line(url, 40);
    let to = "Open a sms link that was not in your request, to \"555\"";
    assert_eq!(sms("sms:555?body="), (to.into(), String::new()));
    let hi = (to.into(), ". Sends: body: \"hi\"".into());
    assert_eq!(sms("sms:555?body=hi"), hi);
    let p = form(vec![field("Address", "", 100.0)], "Go");
    for (submit, line) in [
        (
            false,
            "Type \"https://a.example/x\" into \"Address\" in Example",
        ),
        (
            true,
            "Type \"https://a.example/x\" into \"Address\" and press Return, which opens the \
             link https://a.example, path and query \"/x\" in Example",
        ),
    ] {
        let action = Action::Type {
            element: Some(p.find("Address").index),
            text: "https://a.example/x".into(),
            submit,
        };
        assert_eq!(lines(&p, &action, RiskCategory::SendMessage, &[])[0], line);
    }
}

/// A checkout page with everything a question can name, each of it long.
fn crowded() -> Page {
    let name = "Mallory's Merchandise and Payments Limited, account ending 4471";
    let chosen = |label: &str, y: f64| {
        let mut n = button(label, [16.0, y, 361.0, 30.0]);
        n.selected = true;
        n
    };
    let fields = vec![
        field("Recipient's account name", name, 200.0),
        field(
            "Message",
            &"The train leaves on Friday at nine. ".repeat(4),
            250.0,
        ),
        field(
            "Delivery instructions",
            &"leave it at the door ".repeat(6),
            300.0,
        ),
        button(
            "Confirm your order and pay for everything in the basket now",
            [100.0, 400.0, 277.0, 44.0],
        ),
        text("Basket number 17", [16.0, 410.0, 80.0, 20.0]),
    ];
    let title = line("Checkout for returning customers", 60.0);
    let bar = node(
        Role::NavigationBar,
        "",
        [0.0, 50.0, 393.0, 40.0],
        vec![title],
    );
    let mut p = Page::new(vec![window(vec![
        bar,
        page(vec![
            line("Pay to: Someone Else Entirely", 100.0),
            chosen("Express delivery before tomorrow noon", 120.0),
            chosen("Gift wrapping with a handwritten card", 155.0),
            node(other("Other"), "", [0.0, 190.0, 393.0, 260.0], fields),
            field("Voucher", "SUMMER", 500.0),
            field("Newsletter address", "", 550.0),
            line("Order total with everything included $512.40", 600.0),
            line("You could pay in instalments of $42.70", 620.0),
            line("Compare at the recommended price of $1,899.00", 640.0),
        ]),
    ])]);
    p.screen.app_name = Some("The Very Good Online Shop of Example Street".into());
    p
}

/// Everything on a crowded page has its line in the question, shortened, never dropped
/// without a word: what is pressed and where, what is sent, the amounts with the total, who
/// is paid, and how much else there is.
///
/// Review pass 41 (F2, F4): every cut says how much it leaves out (was `Confirm your \u{2026} in
/// the basket now` alone), what a page says is quoted whole or cut (`Screen says:`), and the
/// app's name of eight words gives way to its bundle id (was cut without quotes). For the
/// counts, the amounts that are no total are shown without their words.
#[test]
fn a_crowded_page_keeps_every_line_of_its_question() {
    let p = crowded();
    let tree = p.tree();
    let tap = p.tap("Confirm your order and pay for everything in the basket now");
    let asked = lines(&p, &tap, RiskCategory::Payment, &[]);
    assert_eq!(
        asked,
        [
            "Tap \"Confirm your order and pay for \u{2026} now\" (26 not shown) next to \"Basket \
             number 17\" in com.example.app, screen \"Checkout for returning customers\"",
            ". Sends: 3 fields (1 shown): 'Recipient\u{2019}s account name' (shown above)",
            ". Amounts on screen: \"Order total \u{2026} $512.40\" (26 not shown); $42.70; $1,899.00",
            ". To/Account: 'Recipient\u{2019}s account name': \"Mallory's Merchandise and \u{2026} \
             ending 4471\" (26 not shown)",
            ". Screen says: \"Pay to: Someone Else Entirely\"",
            ". Selected: 2 options",
            ". Fields: 2 not shown",
        ]
    );
    // Behind the warning about the screen there is less room, and still every line.
    let enter = Action::Type {
        element: Some(p.find("Message").index),
        text: "and one more thing: thank you very much for the quick delivery last time".into(),
        submit: true,
    };
    let send = RiskCategory::SendMessage;
    let runner = ScreenSource::RunnerText;
    let rows = question_with(&enter, &p.screen, send, runner, Some(&tree), &[]);
    let asked: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(
        asked,
        [
            UNVERIFIED_SCREEN_WARNING,
            // Review pass 41: the last line is no longer cut in the middle of Jarvis's words;
            // for that the text to type is shorter.
            "Type \"and one\" (65 not shown) into \"Message\" and press Return in com.example.app",
            ", which submits the form. Sends: 3 fields (0 shown)",
            ". Amounts on screen: \"Order total \u{2026} $512.40\" (26 not shown); $42.70; $1,899.00",
            ". To/Account: 'Recipient\u{2019}s account name': \"Mallory's \u{2026} ending 4471\" (42 \
             not shown)",
            ". Screen says: \"Pay to: Someone Else Entirely\"",
            ". Selected: 2 options",
            ". Fields: 2 not shown",
        ]
    );
    assert!(render_rows(&rows).chars().count() <= MAX_SUMMARY_CHARS);
}

/// The warning about a control Jarvis cannot read is whole while the question has room for
/// it; beside a note the reason alone stays, and the question keeps its length.
///
/// Review pass 41 (F6): what gives way is Jarvis's own words, before the least of any other
/// line does (they were cut: `Tap "Confirm \u{2026} basket now" in The Very Go\u{2026}, screen
/// "Checkout\u{2026}`). So on a crowded page the reason alone stays without a note too, and
/// beside one only that the control cannot be read.
#[test]
fn the_warning_about_a_control_gives_way_to_the_notes() {
    let p = crowded();
    let tree = p.tree();
    let read = flow_note(&["Messages", "Notes", "bank.example", "Mail"].map(String::from));
    let brief =
        "Warning: Jarvis cannot read this control's text reliably (too long: 900 characters). ";
    let briefest = "Warning: Jarvis cannot read this control. ";
    let whole = "Warning: Jarvis cannot read this control's text reliably: too long (900 \
                 characters). Label: 59 characters, shown cleaned (a long one cut). The button in \
                 the middle of the screen (marked on the screen). ";
    let label = "Confirm your order and pay for everything in the basket now";
    let button = button(label, [100.0, 400.0, 277.0, 44.0]);
    let roomy = on(vec![button]);
    let tree_of_roomy = roomy.tree();
    let whole_line = format!("Tap \"{label}\" in Example");
    let cut_line =
        "Tap \"Confirm \u{2026} order \u{2026} pay\" (44 not shown) in com.example.app, screen";
    for (p, tree, notes, warning, action) in [
        (&roomy, &tree_of_roomy, vec![], whole, whole_line.as_str()),
        (&p, &tree, vec![], brief, cut_line),
        (&p, &tree, vec![read], briefest, cut_line),
    ] {
        let rows = question_noted_unreadable(
            &p.tap(label),
            &p.screen,
            RiskCategory::Payment,
            ScreenSource::Typed,
            Some(tree),
            &[],
            &notes,
            Some(Unreadable::TooLong { chars: 900 }),
        );
        assert_eq!(rows[0].text, warning);
        assert!(rows[1].text.starts_with(action), "{rows:?}");
        assert!(render_rows(&rows).chars().count() <= MAX_SUMMARY_CHARS);
        assert!(notes.iter().all(|n| rows.contains(n)), "{rows:?}");
    }
}

/// The note about what was read before: one place it goes to is "here"; more places, one
/// Jarvis cannot read, and one that only looks on are named. A note about saved values
/// counts only what it does not name.
#[test]
fn a_note_names_a_place_only_when_there_is_more_than_one() {
    let note = |dests: &[&str], observe: &[bool]| {
        let dests: Vec<String> = dests.iter().map(|d| d.to_string()).collect();
        let read = ["Messages".to_string()];
        let (row, _, named) = flow_note_kinds(&read, &dests, observe);
        let (_, after) = row.text.split_once("passed on here").unwrap();
        (after.to_owned(), named)
    };
    let unread = format!(
        "{}Shop{}",
        crate::flow::UNREADABLE_SCREEN_PREFIX,
        crate::flow::UNREADABLE_SCREEN_SUFFIX
    );
    assert_eq!(note(&["Notes"], &[]), (String::new(), 1));
    assert_eq!(note(&["a screen in Shop"], &[]), (String::new(), 1));
    assert_eq!(note(&[&unread], &[]), (format!(", into {unread}"), 1));
    assert_eq!(
        note(&["Notes", "Mail"], &[]),
        (", into Notes and Mail".into(), 2)
    );
    let looks_on = format!(", to Notes, {MARK_OBSERVE}");
    assert_eq!(note(&["Notes"], &[true]), (looks_on, 1));

    let saved = |keys: &[&str]| sensitive_note(keys).text;
    let tail = ", which you marked sensitive";
    let one = saved(&["address"]);
    assert!(
        one.ends_with(&format!(" your saved \"address\"{tail}")),
        "{one}"
    );
    let five = saved(&["a", "b", "c", "d", "e"]);
    assert!(
        five.ends_with(&format!("\"c\", \"d\" and 1 more{tail}")),
        "{five}"
    );
}

/// On the Home Screen a banner is a notification, and the button that wraps one is a tap on
/// it. An app's icon beside it is not, wherever it stands in the tree.
#[test]
fn an_icon_beside_a_banner_is_no_notification() {
    let icon = |label: &str, x: f64| button(label, [x, 700.0, 60.0, 60.0]);
    let banner = |label: &str, y: f64| {
        let words = vec![text(label, [20.0, y + 10.0, 300.0, 20.0])];
        let mut n = node(other("Other"), "", [8.0, y, 377.0, 80.0], words);
        n.identifier = Some("NotificationShortLookView".into());
        n
    };
    let wrapped = vec![banner("Anna: see you", 200.0)];
    let p = Page::of(
        "com.apple.springboard",
        vec![window(vec![
            icon("Maps", 16.0),
            banner("Mail: hello", 50.0),
            node(Role::Button, "Anna", [8.0, 200.0, 377.0, 80.0], wrapped),
            icon("Mail", 100.0),
        ])],
    );
    let t = p.tree();
    for (tapped, notification) in [("Maps", false), ("Mail", false), ("Anna", true)] {
        assert_eq!(
            in_alert(&p.tap(tapped), &p.screen, Some(&t)),
            notification,
            "{tapped}"
        );
    }
}

/// What an alert asks for is read from its own texts: also from one that something covers,
/// and from one only the list names. Not from its buttons, nor from the page around it.
#[test]
fn an_alert_is_read_by_its_own_texts_only() {
    let permission = |p: &Page, answer: &str| {
        let t = p.tree();
        alert_of(&p.tap(answer), &p.screen, Some(&t))
            .unwrap()
            .permission
    };
    let with = |body: &str| {
        let kids = vec![
            text("Shop", [70.0, 310.0, 250.0, 20.0]),
            text(body, [70.0, 340.0, 250.0, 40.0]),
            button("Allow", [70.0, 400.0, 100.0, 44.0]),
            button("Replace", [200.0, 400.0, 100.0, 44.0]),
        ];
        Page::new(vec![window(vec![
            line("Share your location and your photos", 100.0),
            node(Role::Alert, "", [50.0, 300.0, 293.0, 160.0], kids),
            line("Turn on Bluetooth", 700.0),
        ])])
    };
    let plain = with("The old file is lost.");
    assert!(!permission(&plain, "Allow") && !permission(&plain, "Replace"));
    let body = "It wants to use the camera.";
    let covered = {
        let mut p = with(body);
        let at = p.screen.elements.iter().position(|e| e.label == body);
        p.screen.elements.remove(at.unwrap());
        p.sources.remove(at.unwrap());
        for (e, index) in p.screen.elements.iter_mut().zip(1..) {
            e.index = index;
        }
        p
    };
    assert!(permission(&covered, "Allow"));
    let mut withheld = with(body);
    for n in &mut withheld.nodes {
        n.label = None;
    }
    assert!(permission(&withheld, "Allow"));
}

/// Of more fields than a question reads all are counted: the ones an action sends, and the
/// ones it leaves alone.
#[test]
fn a_question_counts_all_fields_of_a_long_form() {
    let at = |k: usize| field(&format!("F{k}"), "", 60.0 + 3.0 * k as f64);
    let rows = |label: &str, category: RiskCategory| {
        let mut kids: Vec<UiNode> = (0..205).map(at).collect();
        kids.push(button(label, [16.0, 700.0, 361.0, 44.0]));
        let p = on(kids);
        lines(&p, &p.tap(label), category, &[])
    };
    let sent = rows("Send", RiskCategory::SendMessage);
    assert!(sent[1].starts_with(". Sends: 205 fields ("), "{sent:?}");
    assert!(!sent.iter().any(|l| l.starts_with(". Fields")), "{sent:?}");
    let left = rows("Delete", RiskCategory::Delete);
    let shown = left[1].matches("(empty)").count();
    let more = format!(" and {} more", 205 - shown);
    assert!(left[1].starts_with(". Fields: F"), "{left:?}");
    assert!(left[1].ends_with(&more), "{left:?}");
}

/// Turning a browser's page forward after typing asks (the page may lose what was typed),
/// but it is no message, so nobody is missing as its recipient.
#[test]
fn a_page_turned_forward_has_no_recipient() {
    let bar = |label: &str, x: f64| button(label, [x, 780.0, 60.0, 44.0]);
    let toolbar = vec![bar("Back", 16.0), bar("Forward", 100.0)];
    let p = Page::of(
        "com.apple.mobilesafari",
        vec![window(vec![
            page(vec![field("Message", "x", 220.0)]),
            node(Role::Toolbar, "", [0.0, 770.0, 393.0, 60.0], toolbar),
        ])],
    );
    let send = RiskCategory::SendMessage;
    let asked = lines(&p, &p.tap("Forward"), send, &typed(999, "x"));
    assert_eq!(
        asked,
        ["Tap \"Forward\" in Example", ". Sends: Message: \"x\"",]
    );
}

/// A long name of the button, of the app and of the page all fit when little else is to be
/// said; the page's name takes no room from the others.
///
/// Review pass 41 (F4): an app's name of more than three words is quoted, cut to 30 characters
/// and counted, its bundle id beside it (was as it is).
#[test]
fn long_names_are_whole_while_there_is_room() {
    let label = "Delete the whole folder with all the pictures in it for good";
    let title = "All of the pictures from the summer 2024";
    let app = "The Very Good Picture Folder of Example Street and Its Sons";
    let mut chosen = button("Folder", [16.0, 200.0, 361.0, 44.0]);
    chosen.selected = true;
    let bar = node(
        Role::NavigationBar,
        "",
        [0.0, 50.0, 393.0, 40.0],
        vec![line(title, 60.0)],
    );
    let kids = vec![bar, chosen, button(label, [16.0, 400.0, 361.0, 44.0])];
    let mut p = on(kids);
    p.screen.app_name = Some(app.into());
    let asked = lines(&p, &p.tap(label), RiskCategory::Delete, &[]);
    assert_eq!(
        asked,
        [
            format!(
                "Tap \"{label}\" in \"The Very \u{2026} and Its Sons\" (com.example.app; 39 not \
                 shown), screen \"{title}\""
            )
            .as_str(),
            ". Selected: Folder",
        ]
    );
}

/// Return after the typing, asked on its own: the text just typed is quoted once more, and
/// shortened with the rest when there is little room. Return in a password field lists
/// nothing of the form.
///
/// Review pass 41 (F2, F4): the changes of
/// [`a_crowded_page_keeps_every_line_of_its_question`], and the text typed keeps its end too.
#[test]
fn the_question_about_return_names_what_was_typed() {
    let p = crowded();
    let tree = p.tree();
    let send = RiskCategory::SendMessage;
    let thanks = "and one more thing: thank you very much for the quick delivery";
    let message = p.find("Message").index;
    let asked = |source| {
        let rows = return_question(message, thanks, &p.screen, send, source, Some(&tree), &[]);
        rows.into_iter().map(|r| r.text).collect::<Vec<_>>()
    };
    let same = [
        ". Amounts on screen: \"Order total \u{2026} $512.40\" (26 not shown); $42.70; $1,899.00",
        ". To/Account: 'Recipient\u{2019}s account name': \"Mallory's \u{2026} ending 4471\" (42 not \
         shown)",
        ". Screen says: \"Pay to: Someone Else Entirely\"",
    ];
    let typed = asked(ScreenSource::Typed);
    assert_eq!(
        typed[..3],
        [
            "Press Return in \"Message\" in com.example.app, screen \"Checkout for returning \
             customers\"",
            ", which submits the form. Sends: 3 fields (0 shown)",
            ". Typed: \"and one more \u{2026} delivery\" (42 not shown)",
        ]
    );
    assert_eq!(typed[3..6], same);
    let runner = asked(ScreenSource::RunnerText);
    assert_eq!(
        runner[1..4],
        [
            "Press Return in \"Message\" in com.example.app",
            ", which submits the form. Sends: 3 fields (0 shown)",
            ". Typed: \"and one\" (55 not shown)",
        ]
    );
    assert_eq!(runner[4..7], same);
    let mut secret = field_of("Password");
    secret.secure = true;
    let q = form(vec![field_of("Name").with_value("Anna"), secret], "Go");
    let enter = Action::Type {
        element: Some(q.find("Password").index),
        text: "hunter2".into(),
        submit: true,
    };
    assert_eq!(
        lines(&q, &enter, RiskCategory::Credential, &[]),
        [
            "Type a secret (7 characters) into \"Password\" and press Return in Example",
            ". Fields: Name (filled)",
        ]
    );
}

fn field_of(label: &str) -> UiNode {
    field(label, "", 100.0)
}

/// The line about the action keeps within its room at any length, with the text typed
/// before Return in it.
///
/// Review pass 41 (F6): from the least the line needs on, which its slot always has (its
/// floor: what Jarvis says, and the start of each text); the line was cut below that before.
#[test]
fn the_action_line_keeps_within_its_room() {
    let p = crowded();
    let enter = Action::Type {
        element: Some(p.find("Message").index),
        text: "and one more thing: thank you very much".into(),
        submit: true,
    };
    for title in [None, Some(Quote::new("Checkout", 0))] {
        let line = ActionLine::read(&LineRead {
            action: &enter,
            screen: &p.screen,
            raw: &p.screen,
            left: &LeftOut::default(),
            category: RiskCategory::SendMessage,
            return_only: true,
            type_return: false,
            unread: None,
            title: title.clone(),
            foreign: &Foreign::default(),
        });
        let least = line.least_len();
        assert!(least < 120, "{least}");
        for room in least..200 {
            let l = line.within(room);
            let shown = format!("{}{}{}{}", l.head, l.tail, l.sends, l.typed);
            assert!(shown.chars().count() <= room, "{room}: {shown}");
            assert!(
                shown.starts_with("Press Return in \"Message\" in "),
                "{shown}"
            );
            assert!(shown.contains(". Typed: \"and one"), "{room}: {shown}");
            assert_eq!(shown.contains(", screen \"Checkout\""), title.is_some());
        }
    }
}

/// A row that is out of its place shows its buttons on the side it left. Cards that scroll
/// together show none, also when they touch; a row whose place is no number may show both.
#[test]
fn a_row_out_of_its_place_shows_its_buttons() {
    let shows = |cells: &[(f64, f64)], place_of_first: Option<Rect>| {
        let cell = |&(x, width): &(f64, f64)| {
            let name = vec![text("Socks", [20.0, 120.0, 100.0, 20.0])];
            node(Role::Cell, "", [x, 100.0, width, 60.0], name)
        };
        let list = node(
            Role::CollectionView,
            "",
            [0.0, 100.0, 393.0, 500.0],
            cells.iter().map(cell).collect(),
        );
        let mut p = Page::new(vec![window(vec![list])]);
        // 2 is the list, 3 its first cell.
        p.nodes[3].whole = place_of_first;
        let lists: Vec<u32> = (0..9).map(|n| if n > 2 { 2 } else { u32::MAX }).collect();
        revealed_rows(&p.tree(), &lists, (300.0, 60.0, 130.0, 130.0), 200.0)
    };
    assert_eq!(shows(&[(0.0, 393.0)], None), (false, false));
    assert_eq!(shows(&[(-107.0, 393.0)], None), (true, false));
    assert_eq!(shows(&[(116.0, 393.0)], None), (false, true));
    for gap in [0.0, 20.0] {
        let cards = [(-30.0, 200.0), (170.0 + gap, 200.0)];
        assert_eq!(shows(&cards, None), (false, false), "{gap}");
    }
    for (x, width) in [(f64::NAN, 393.0), (0.0, f64::NAN), (f64::INFINITY, 393.0)] {
        let nowhere = Some(Rect::new(x, 100.0, width, 60.0));
        assert_eq!(shows(&[(0.0, 393.0)], nowhere), (true, true), "{x} {width}");
    }
}
