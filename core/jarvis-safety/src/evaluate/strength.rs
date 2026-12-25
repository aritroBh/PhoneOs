//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in what the owner
//! reads before saying yes: what screen text cannot imitate, which numbers are amounts, what
//! stays when a long text is cut, who is named as the recipient.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::*;
use jarvis_proto::UiNode;

#[path = "../../tests/strength/mod.rs"]
pub(super) mod build;
use build::{node, other, page, window, Page};

/// The question's own phrases, spelled out by a page: the words stay readable, but not as
/// Jarvis writes them, whatever spaces, brackets or look-alike letters the page uses.
#[test]
fn a_page_cannot_write_the_questions_own_phrases() {
    for (page_says, shown) in [
        ("Recipient not verified", "Recipient-not-verified"),
        (
            "Recipient\u{a0}not\u{2003}verified yet",
            "Recipient-not-verified yet",
        ),
        (
            "R\u{435}cipient not verified",
            "R\u{435}cipient-not-verified",
        ),
        ("$5 (shown above) for you", "$5 shown-above for you"),
        ("\u{207D}nearest\u{207E}", "nearest"),
        ("(NEAREST)(nearest)", "NEARESTnearest"),
        ("\u{FE59}look-alike letters\u{FE5A}", "look-alike-letters"),
        ("This answers an alert", "This-answers-an-alert"),
        // A letter no table knows, further into the text.
        (
            "Is Recipient not veri\u{10E7}ied?",
            "Is Recipient-not-veri\u{10E7}ied?",
        ),
        // Less than the phrase is ordinary text.
        ("Recipient not found", "Recipient not found"),
        ("the nearest shop (open)", "the nearest shop (open)"),
    ] {
        assert_eq!(neutralise_markers(page_says), shown, "{page_says:?}");
    }
}

/// A heading ends in a colon. A page's word that reads like a heading loses its colon, also
/// before a count in brackets, and so does any word with a foreign letter in it.
#[test]
fn a_page_cannot_write_a_heading() {
    for (page_says, shown) in [
        ("Sends: $5", "Sends $5"),
        ("MySends\u{FF1A} $5", "MySends $5"),
        ("Selected : Pro", "Selected  Pro"),
        (
            "Amounts on screen (3 totals): $1",
            "Amounts on screen (3 totals) $1",
        ),
        ("To/Account ( 2 ) : Bob", "To/Account ( 2 )  Bob"),
        ("\u{3A4}yped: a", "\u{3A4}yped a"),
        // A colon that ran into the next word leaves a space.
        ("\u{13AA}ccount:Bob", "\u{13AA}ccount Bob"),
        ("\u{13AA}ccount :Bob", "\u{13AA}ccount Bob"),
        // One of the last three words is foreign; the fourth is too far away.
        ("\u{561} two three: x", "\u{561} two three x"),
        ("\u{561}  two  three: x", "\u{561}  two  three x"),
        ("\u{561} two three four: x", "\u{561} two three four: x"),
        // Ordinary text keeps its colons.
        ("Time: 5", "Time: 5"),
        ("Note (2): Bob", "Note (2): Bob"),
        ("(2): Bob", "(2): Bob"),
        (": Bob", ": Bob"),
    ] {
        assert_eq!(defang(page_says), shown, "{page_says:?}");
    }
    for (name, quoted) in [
        ("Sends", true),
        ("sends now", true),
        ("What it Sends", true),
        ("MySends", true),
        ("Facts from today", true),
        ("Caf\u{e9}", true),
        ("Cafe\u{301}", true),
        ("Name", false),
        ("Sender", false),
        ("Openings", false),
        ("", false),
    ] {
        assert_eq!(heading_like_name(name), quoted, "{name:?}");
    }
}

/// What a field holds is an amount when it is a number, or money, and nothing else.
#[test]
fn an_amount_is_a_number_and_nothing_else() {
    for (value, number, money) in [
        ("5", true, false),
        ("5,000", true, false),
        ("-50", true, false),
        ("\u{2212}7", true, false),
        ("50 000", true, false),
        ("1 234 567", true, false),
        ("1 234,56", true, false),
        ("12345678", true, false),
        ("9 per month", true, false),
        ("9 a day", true, false),
        ("$5", true, true),
        ("7 kr", true, true),
        ("1.250,50 \u{20AC}", true, true),
        ("40.00 USD / month", true, true),
        ("$9.99/mo", true, true),
        // An account or a card number, a half-written group, another unit, no number.
        ("123456789", false, false),
        ("4111 1111 1111 1111", false, false),
        ("5 0000", false, false),
        ("1234 567", false, false),
        ("1 23", false, false),
        ("1 234,5x", false, false),
        ("1 234x 567", false, false),
        ("9 / box", false, false),
        ("five", false, false),
        ("$", false, false),
        ("", false, false),
    ] {
        assert_eq!(money_or_number(value), number, "{value:?}");
        assert_eq!(money_value(value), money, "{value:?}");
    }
    let is = |f: fn(&str) -> bool, yes: &[&str], no: &[&str]| {
        for s in yes {
            assert!(f(s), "{s:?}");
        }
        for s in no {
            assert!(!f(s), "{s:?}");
        }
    };
    is(
        is_number,
        &["5", "5,000.00", "\u{665}"],
        &["", ",", "5a", "1:2"],
    );
    is(
        is_currency_word,
        &[
            "USD",
            "usd,",
            "(EUR)",
            "euros",
            "$",
            "kr.",
            "\u{62F}.\u{625}",
        ],
        &["x", "$$", ""],
    );
    is(
        lone_currency,
        &["$", "USD", "kr", "z\u{142}", "Rs."],
        &["", "$5", "x", "no", "abcde"],
    );
    is(
        exact_total,
        &["Total $5", "Order total: $512.40", "$5 total", "Pay $5 $6"],
        &["Bundle total value $9,000", "Total", "$5"],
    );
    is(
        has_total_words,
        &["Totals", "Amount due", "Grand", "grand-total"],
        &["Subtotal", "Residue", ""],
    );
}

/// A long name of a button is cut in the middle: its start, its end and the largest amounts
/// stay, in their order; how much is left out is counted, amounts too, so that small ones
/// cannot push the real charge out.
///
/// Review pass 41 (F2): quoted, with the count of what is missing right after the quote (it
/// was cut without a word but for the amounts); a cut that would be no shorter than the whole
/// name is not made.
#[test]
fn a_cut_name_keeps_its_amounts() {
    let all = "Pay $1.00 $2.00 $3.00 $4.00 $5.00 for the five things in your basket and the \
               other five things you may also like today";
    let trial = "Subscribe and save every month, first delivery $12.99 then $24.99 and $24.99 \
                 again, cancel at any time from your account page or by calling us";
    let apart = "Ab $1 one cd $2 two ef $3 three gh $4 four ij $5 five kl $6 six mn $7 seven op \
                 $8 eight qr $9 nine st";
    for (name, room, shown) in [
        ("Pay $5 now", 40, "\"Pay $5 now\""),
        ("Pay $5 now", 10, "\"Pay $5 now\""),
        (
            "Confirm and pay for everything in your basket and for the delivery to your home \
             tomorrow $500",
            40,
            "\"Confirm and \u{2026} tomorrow $500\" (69 not shown)",
        ),
        (
            "Confirm and pay USD 1,000 for everything in your basket, the delivery to your home",
            40,
            "\"Confirm and \u{2026} USD 1,000 \u{2026} to your home\" (50 not shown)",
        ),
        (
            all,
            60,
            "\"Pay $1.00 $2.00 $3.00 $4.00 $5.00 \u{2026} also like today\" (70 not shown)",
        ),
        (
            trial,
            60,
            "\"Subscribe and \u{2026} $12.99 \u{2026} $24.99 \u{2026} by calling us\" (104 not shown)",
        ),
        (
            trial,
            90,
            "\"Subscribe and save every \u{2026} $12.99 \u{2026} $24.99 \u{2026} account page or \
             by calling us\" (77 not shown)",
        ),
        (
            apart,
            30,
            "\"Ab $1 one \u{2026} $6 \u{2026} $7 \u{2026} $8 \u{2026} $9 nine st\" (76 not shown, 4 more \
             amounts among them)",
        ),
        // As long as a cut with its count.
        (
            "Ab $1 cd $2 ef $3 gh $4 ij $5 kl $6 mn $7 op $8 qr $9 st",
            30,
            "\"Ab $1 cd $2 ef $3 gh $4 ij $5 kl $6 mn $7 op $8 qr $9 st\"",
        ),
    ] {
        let q = Quote::new(name, 0).render(Room::brief(room));
        assert_eq!(q, shown, "{name:?} in {room}");
    }
    let one_word = Quote::new(&"a".repeat(90), 0).render(Room::brief(40));
    assert_eq!(
        n_chars(&one_word),
        40 + n_chars("\"\" (53 not shown)"),
        "{one_word:?}"
    );
}

/// A text of a page that is listed among the amounts.
fn fact(text: &str) -> AmountFact {
    AmountFact {
        text: text.to_owned(),
        beyond: 0,
        field: None,
        value: -1.0,
        charge: false,
        total: false,
        exact: false,
        near: Closeness {
            off_row: true,
            container: usize::MAX,
            distance: f64::MAX,
        },
    }
}

/// An amount glued into a long run of letters is shown as its digits and what touches them.
///
/// Review pass 41 (F4): in quotes, with the count of the rest (was `…bcde12wxyz…`); a short
/// text is shown whole, without quotes when it is a plain word and an amount.
#[test]
fn an_amount_in_a_long_word_is_shown_with_what_touches_it() {
    let a = "a".repeat(20);
    for (word, shown) in [
        ("$5", "$5"),
        ("It costs $5.00.", "$5.00"),
        ("abcd12wxyz", "abcd12wxyz"),
        ("no digits", "no digits"),
        ("no; digits", "\"no; digits\""),
        (
            &format!("{a}bcde12wxyzq{a}"),
            "\"bcde12wxyz\" (41 not shown)",
        ),
        (&format!("{a}$5{a}"), "\"aaa$5aaaa\" (33 not shown)"),
        ("1 2 3 4 5 6 7 8 9 10 11 12 13", "\"1 (redacted card)\""),
    ] {
        assert_eq!(amount_alone(&fact(word)), shown, "{word:?}");
    }
}

/// A recipient that is too long keeps what tells it from another: an e-mail address its
/// site, an account its last digits. How much is left out is counted.
#[test]
fn a_cut_recipient_keeps_what_tells_it_apart() {
    let site = "bob@a-very-long-host-name-that-goes-on-and-on.payments.example";
    let alice = "alice.the.very.long.name@pay-bigbank.com";
    for (value, room, shown, hidden) in [
        ("Acme", 4, "Acme", 0),
        ("Acme Payments", 12, "Acm \u{2026} yments", 4),
        (
            "Acme Payments Limited Company account ending 4471",
            24,
            "Acme Paym \u{2026} ending 4471",
            28,
        ),
        (alice, 24, "alice.t\u{2026}@pay-bigbank.com", 17),
        (alice, 10, "alice.\u{2026}@pay-bigbank.com", 18),
        ("al@pay-bigbank.com", 10, "al@pay-bigbank.com", 0),
        (site, 80, site, 0),
        (
            site,
            24,
            "bob@a-very-long-\u{2026}-and-on.payments.example",
            22,
        ),
    ] {
        assert_eq!(
            recipient_cut(value, room),
            (shown.into(), hidden),
            "{value}"
        );
    }
    for (value, parts, least) in [
        ("alice@example.com", Some(("alice", "example.com")), 19),
        ("a@b.c", Some(("a", "b.c")), 11),
        (site, site.split_once('@'), 45),
        ("a@b", None, 24),
        ("a@.com", None, 24),
        ("a@com.", None, 24),
        ("a@@b.c", None, 24),
        ("a@c d.e", None, 24),
        ("@alex", None, 24),
    ] {
        assert_eq!(email_parts(value), parts, "{value}");
        assert_eq!(min_value_cap(value), least, "{value}");
    }
    // Review pass 41 (F2, F4): the field's name at its shortest. A cut is counted and made only
    // when it saves room (was `Exactly13ch\u{2026}` for 13 characters, `'Recipient\u{2026}'`).
    for (name, short) in [
        ("To", "To"),
        ("Exactly13char", "Exactly13char"),
        (
            "Recipient's email address",
            "'Recipient\u{2019}s email address'",
        ),
        ("Sends to this address", "\"Sends to this address\""),
        (
            "The e-mail address of the recipient, if you know it",
            "'The e-mail a\u{2026}' (39 not shown)",
        ),
    ] {
        assert_eq!(FieldName::new(name).short, short, "{name}");
    }
}

/// A field names who is paid when its name begins like one ("Pay to") and says nothing else;
/// "Account" can be the payer's own.
#[test]
fn which_fields_name_who_is_paid() {
    for name in [
        "To",
        "to:",
        "'To'",
        "T\u{3BF}",
        "Pay to *",
        "Recipient's email",
        "Recipient\u{2019}s email (required)",
        "Payee (optional):",
        "Send to 2",
        "Recipient email 2",
    ] {
        assert!(strong_recipient_field_name(name), "{name:?}");
        assert!(recipient_field_name(name), "{name:?}");
    }
    for name in ["Account", "IBAN", "Account number"] {
        assert!(!strong_recipient_field_name(name), "{name:?}");
        assert!(recipient_field_name(name), "{name:?}");
    }
    for name in [
        "",
        "To 2",
        "Recipient 2 email",
        "Note to recipient",
        "From account",
        "Search to",
        "To phone-number",
        "Total",
    ] {
        assert!(!recipient_field_name(name), "{name:?}");
    }
    // A line of a page that names someone, a heading whose name comes next, a quoted mail.
    for (line, names, alone, quoted) in [
        ("Pay to: Mallory", true, false, false),
        ("To : @alex", true, false, false),
        ("To:", false, true, false),
        ("Pay to", false, true, false),
        ("Tom: x", false, false, false),
        ("From: dave", false, false, true),
        ("Sent from alice", false, false, true),
        ("Reply-to: x", false, false, true),
        ("On Monday bob wrote:", false, false, true),
        ("Fromage", false, false, false),
        ("rewrote", false, false, false),
    ] {
        assert_eq!(recipient_heading(line), names, "{line:?}");
        assert_eq!(recipient_heading_alone(line), alone, "{line:?}");
        assert_eq!(quoted_header(line), quoted, "{line:?}");
    }
}

/// A text of the page that is read only in part keeps its beginning and its end.
#[test]
fn a_very_long_text_is_read_at_both_ends() {
    let text = |n: usize| -> String { ('a'..='z').cycle().take(n).collect() };
    for n in [1, 499, 500] {
        assert_eq!(fact_cap(&text(n)), text(n));
    }
    for n in [501, 700, 2000] {
        let (long, read) = (text(n), fact_cap(&text(n)));
        assert_eq!(n_chars(&read), 500, "{n}");
        let (head, tail) = read.split_at(375);
        assert_eq!(head, &long[..375], "{n}");
        assert_eq!(tail, format!(" {}", &long[n - 124..]), "{n}");
    }
    // Counted in letters, not in bytes.
    let accents = "\u{e9}".repeat(500);
    assert_eq!(fact_cap(&accents), accents);
}

/// Where a control without a name is, in words.
#[test]
fn a_control_without_a_name_is_placed_in_words() {
    let at = |x: f64, y: f64, w: f64, h: f64| {
        let p = Page::new(vec![window(vec![page(vec![node(
            Role::Button,
            "Button",
            [x, y, w, h],
            vec![],
        )])])]);
        where_on(p.find("Button"), &p.screen)
    };
    let (small, wide) = (44.0, 361.0);
    for (x, w, top, middle, bottom) in [
        (
            16.0,
            small,
            "near the top left of the screen",
            "in the middle of the screen, on the left",
            "near the bottom left of the screen",
        ),
        (
            174.0,
            small,
            "near the top of the screen",
            "in the middle of the screen",
            "near the bottom of the screen",
        ),
        (
            333.0,
            small,
            "near the top right of the screen",
            "in the middle of the screen, on the right",
            "near the bottom right of the screen",
        ),
        (
            16.0,
            wide,
            "near the top of the screen",
            "in the middle of the screen",
            "near the bottom of the screen",
        ),
    ] {
        assert_eq!(at(x, 200.0, w, 44.0), top);
        assert_eq!(at(x, 300.0, w, 44.0), middle);
        assert_eq!(at(x, 500.0, w, 44.0), middle);
        assert_eq!(at(x, 580.0, w, 44.0), bottom);
        assert_eq!(at(x, 780.0, w, 44.0), bottom);
    }
    // Wide and off centre: no side.
    assert_eq!(at(0.0, 20.0, 230.0, 44.0), "near the top of the screen");
    assert_eq!(at(163.0, 20.0, 230.0, 44.0), "near the top of the screen");
}

fn text(label: &str, f: [f64; 4]) -> UiNode {
    node(Role::StaticText, label, f, vec![])
}

fn on(kids: Vec<UiNode>) -> Page {
    Page::new(vec![window(vec![page(kids)])])
}

/// The amounts of a page as they are ranked for the question about `target`.
fn amounts(p: &Page, target: Option<&str>) -> Vec<String> {
    let tree = p.tree();
    let anchor = Anchor::new(target.map(|t| p.find(t)), Some(&tree));
    let facts = amount_facts(&p.screen, &anchor, &LeftOut::default());
    facts.into_iter().map(|f| f.text).collect()
}

/// The basket: each amount stands with the words of its line or the line above it, a sign
/// and a number apart are put together; the total comes first, then what is charged, then
/// the rest by size. A lone sign and the button itself are no facts.
#[test]
fn a_baskets_amounts_stand_with_their_words() {
    let left = |l: &str, y: f64| text(l, [16.0, y, 200.0, 20.0]);
    let right = |l: &str, y: f64| text(l, [280.0, y, 60.0, 20.0]);
    let beside = |l: &str, y: f64| text(l, [344.0, y, 40.0, 20.0]);
    let kids = vec![
        left("Socks", 100.0),
        right("$5.00", 100.0),
        left("Order total", 130.0),
        right("$512.40", 130.0),
        left("Compare at", 160.0),
        right("$1,200.00", 160.0),
        left("Delivery", 200.0),
        left("$3.00", 222.0),
        right("$", 260.0),
        beside("25", 260.0),
        right("310", 290.0),
        beside("USD", 290.0),
        left("$", 330.0),
        left("7", 360.0),
        left("You save $9.99", 390.0),
        left("Subtotal $500.00", 420.0),
        node(
            Role::Button,
            "Pay $512.40",
            [16.0, 500.0, 361.0, 44.0],
            vec![],
        ),
    ];
    let p = on(kids);
    assert_eq!(
        amounts(&p, Some("Pay $512.40")),
        [
            "Order total $512.40",
            "Subtotal $500.00",
            "Compare at $1,200.00",
            "310 USD",
            "$25",
            "You save $9.99",
            "Socks $5.00",
            "Delivery $3.00",
        ]
    );
}

/// The line "Amounts on screen" about `target` in at most `room` characters.
fn slot(p: &Page, target: &str, room: usize) -> String {
    let tree = p.tree();
    let anchor = Anchor::new(Some(p.find(target)), Some(&tree));
    let line = amounts_slot(&amount_facts(&p.screen, &anchor, &LeftOut::default()), room);
    line.strip_prefix(". Amounts on screen").unwrap().to_owned()
}

fn line(label: &str, y: f64) -> UiNode {
    text(label, [16.0, y, 361.0, 20.0])
}

fn button(label: &str, y: f64) -> UiNode {
    node(Role::Button, label, [16.0, y, 361.0, 44.0], vec![])
}

/// Two orders on one page: the total beside the button that is pressed is named first, and
/// the owner is told that there are two.
#[test]
fn the_total_beside_the_button_comes_first() {
    let order = |f: [f64; 4], kids| node(other("Other"), "", f, kids);
    let first = vec![
        line("Order total $20.00", 110.0),
        line("Tax $1.00", 140.0),
        button("Pay first", 170.0),
    ];
    let second = vec![
        line("Order total $900.00", 270.0),
        button("Pay second", 300.0),
    ];
    let p = on(vec![
        order([0.0, 100.0, 393.0, 150.0], first),
        order([0.0, 260.0, 393.0, 150.0], second),
    ]);
    assert_eq!(
        slot(&p, "Pay first", 200),
        " (2 totals): Order total $20.00; Order total $900.00; Tax $1.00"
    );
    assert_eq!(
        slot(&p, "Pay second", 200),
        " (2 totals): Order total $900.00; Order total $20.00; Tax $1.00"
    );
    assert_eq!(
        slot(&p, "Pay first", 80),
        " (2 totals): $20.00; $900.00; $1.00"
    );
    assert_eq!(slot(&p, "Pay first", 50), ": $20.00; $900.00 and 1 more");
    assert_eq!(slot(&p, "Pay first", 40), ": $20.00 and 2 more");
}

/// With little room the words go first, then the small amounts; the total and the largest
/// amount stay, and what is left out is counted.
#[test]
fn the_total_and_the_largest_amount_stay() {
    let item = |k: u32| {
        let name = format!("Item number {k} in your long list ${k}.50");
        line(&name, 100.0 + 30.0 * f64::from(k))
    };
    let mut kids: Vec<UiNode> = (0..9).map(item).collect();
    kids.push(line("Shipping insurance and handling $99.00", 380.0));
    kids.push(line("Order total $42.10", 410.0));
    kids.push(button("Pay", 450.0));
    let p = on(kids);
    // Review pass 41 (F2, F4): a text of the page that is more than a plain name and its amount
    // stands in quotes, and a cut is counted (was `Shipping \u{2026} $99.00` without either), so
    // the long ones give way to their amounts sooner; the total keeps its words.
    for (room, shown) in [
        (
            400,
            ": Order total $42.10; \"Shipping insurance and handling $99.00\"; \"Item number 8 in \
             your long list $8.50\"; \"Item number 7 in your long list $7.50\"; \"Item number 6 in \
             your long list $6.50\" and 6 more",
        ),
        (
            150,
            ": Order total $42.10; $99.00; $8.50; $7.50; $6.50 and 6 more",
        ),
        (70, ": $42.10; $99.00; $8.50; $7.50; $6.50 and 6 more"),
        (60, ": $42.10; $99.00; $8.50; $7.50 and 7 more"),
        (50, ": $42.10; $99.00 and 9 more"),
    ] {
        assert_eq!(slot(&p, "Pay", room), shown, "{room}");
    }
}

/// A page that shows many different totals: all are listed by size, the one nearest the
/// button is marked, and a larger amount that is no total stands before them.
#[test]
fn many_totals_are_listed_by_size_and_the_nearest_is_marked() {
    let total = |(k, v): (u32, &str)| line(&format!("Total {v}"), 100.0 + 30.0 * f64::from(k));
    let values = ["$9999.00", "$42.10", "$7.00", "$7.00", "$300.00", "$5.00"];
    let mut kids: Vec<UiNode> = (0..).zip(values).map(total).collect();
    kids.push(line("Membership $12,000.00", 380.0));
    kids.push(line("Socks $1.00", 400.0));
    kids.push(button("Pay", 450.0));
    let p = on(kids);
    for (room, shown) in [
        (
            160,
            "$9999.00; $300.00; $42.10; $7.00; $5.00 (nearest) and 1 more",
        ),
        (110, "$9999.00; $300.00; $42.10; $5.00 (nearest) and 2 more"),
        (100, "$9999.00; $300.00; $5.00 (nearest) and 3 more"),
        (90, "$5.00 (nearest) and 5 more"),
    ] {
        let shown = format!(" (5 totals): Membership $12,000.00; {shown}");
        assert_eq!(slot(&p, "Pay", room), shown, "{room}");
    }
}

/// What is chosen on the page: first what carries an amount or stands beside one or beside
/// the button, then other choices, then switches; never a tab.
#[test]
fn chosen_options_are_named_by_what_they_cost() {
    let chosen = |role: Role, label: &str, f: [f64; 4]| {
        let mut n = node(role, label, f, vec![]);
        n.selected = true;
        n
    };
    let wide = |y: f64| [16.0, y, 361.0, 44.0];
    let tabs = vec![chosen(Role::Button, "Shop", [0.0, 780.0, 100.0, 60.0])];
    let p = on(vec![
        chosen(Role::Switch, "Gift wrap", wide(100.0)),
        chosen(Role::Button, "Express", wide(160.0)),
        chosen(Role::Button, "Monthly", [16.0, 220.0, 150.0, 44.0]),
        text("$9.99", [200.0, 220.0, 100.0, 20.0]),
        chosen(Role::Cell, "Annual plan $99", wide(280.0)),
        chosen(Role::Button, "Sends", wide(340.0)),
        chosen(Role::Button, "Express", wide(400.0)),
        chosen(Role::Button, "Beside", [16.0, 460.0, 100.0, 44.0]),
        node(Role::Button, "Buy", [280.0, 460.0, 97.0, 44.0], vec![]),
        chosen(Role::Tab, "Home", [16.0, 700.0, 100.0, 44.0]),
        node(Role::TabBar, "", [0.0, 780.0, 393.0, 72.0], tabs),
    ]);
    let tree = p.tree();
    let left = LeftOut::default();
    let chosen = selected_facts(&p.screen, Some(p.find("Buy")), Some(&tree), &left);
    let shown = |f: &Fact| fact_entry(&f.text, f.beyond, 40);
    assert_eq!(
        chosen.iter().map(shown).collect::<Vec<_>>(),
        [
            "Monthly",
            "Annual plan $99",
            "Beside",
            "Express",
            "\"Sends\"",
            "Gift wrap"
        ]
    );
}

/// The other fields of the page: only what Jarvis typed itself is quoted; the rest is
/// "filled", "empty" or "hidden", and a field that is sent is named elsewhere.
#[test]
fn a_fields_value_is_quoted_only_when_jarvis_typed_it() {
    let p = on(vec![
        field("Name", "Anna", 100.0),
        field("City", "", 150.0),
        field("Phone", "", 175.0),
        field("Password hint", "x", 200.0),
        field("Tip", "500", 250.0),
        field("Note", "my own words", 300.0),
        field("", "z", 350.0),
        field("Sends", "q", 400.0),
        field("CVV", "123", 450.0),
        button("Go", 600.0),
    ]);
    let typed = |words: &str| TypedText {
        field: p.find("Note").fingerprint,
        text: words.into(),
    };
    let facts = |typed: &[TypedText]| {
        let sent = [p.find("City").index];
        let (found, _) = field_facts(&p.screen, &p.screen, Some(p.find("Go")), None, typed, &sent);
        found.iter().map(|f| f.render(40)).collect::<Vec<_>>()
    };
    assert_eq!(
        facts(&[typed(" my own words ")]),
        [
            "Name (filled)",
            "Phone (empty)",
            "Password hint (hidden)",
            // Review pass 41 (F4): the page's text in quotes (was without).
            "Note: \"my own words\"",
            "A field (filled)",
            "\"Sends\" (filled)",
            "CVV (hidden)"
        ]
    );
    assert_eq!(facts(&[typed("my own")])[3], "Note (filled)");
}

fn field(label: &str, value: &str, y: f64) -> UiNode {
    let n = node(Role::TextField, label, [16.0, y, 361.0, 44.0], vec![]);
    if value.is_empty() {
        n
    } else {
        n.with_value(value)
    }
}

/// Who the page names as the recipient: a line "Pay to: …", or the heading and the name
/// under it, nearest first; not a line of a list that scrolls by itself, a quoted mail, or
/// a line about money.
#[test]
fn a_page_names_a_recipient_in_a_line_or_two() {
    let feed = vec![
        line("To: Eve in the feed", 80.0),
        line("From: dave@x.example", 110.0),
    ];
    let p = on(vec![
        node(Role::ScrollView, "", [0.0, 60.0, 393.0, 200.0], feed),
        line("Pay to", 270.0),
        line("Mallory's Merch LLC", 292.0),
        line("Recipient:", 330.0),
        line("Too far below", 380.0),
        line("To: Bob $5", 410.0),
        line("Account: Checking 4521", 440.0),
        line("Account: Checking 4521", 470.0),
        button("To: the button", 600.0),
    ]);
    let tree = p.tree();
    let about = |target: Option<&str>| {
        let anchor = Anchor::new(target.map(|t| p.find(t)), Some(&tree));
        let found = recipient_facts(&p.screen, &anchor, &LeftOut::default());
        found.into_iter().map(|f| f.text).collect::<Vec<_>>()
    };
    assert_eq!(
        about(Some("To: the button")),
        ["Account: Checking 4521", "Pay to: Mallory's Merch LLC"]
    );
    assert_eq!(
        about(None),
        [
            "To: Eve in the feed",
            "Pay to: Mallory's Merch LLC",
            "Account: Checking 4521",
            "To: the button"
        ]
    );
}

const HOME: &str = "com.apple.springboard";

/// A button inside an alert, over a page with a button of its own.
fn alert(bundle: &str, role: Role, title: &str, body: &str, answer: &str) -> Page {
    let answer = node(Role::Button, answer, [70.0, 400.0, 250.0, 44.0], vec![]);
    let kids = vec![text(body, [70.0, 340.0, 250.0, 40.0]), answer];
    let alert = node(role, title, [50.0, 300.0, 293.0, 160.0], kids);
    let page_behind = page(vec![line("Behind", 100.0), button("Other", 600.0)]);
    Page::of(bundle, vec![window(vec![page_behind]), window(vec![alert])])
}

/// What an alert is taken for: its title (else its text), whether it may grant a
/// permission, whether the button only closes it.
fn read_alert(p: &Page, tapped: &str, with_tree: bool) -> Option<(String, bool, bool)> {
    let tree = p.tree();
    alert_of(&p.tap(tapped), &p.screen, with_tree.then_some(&tree))
        .map(|a| (a.title, a.permission, a.dismiss))
}

#[test]
fn an_alert_is_read_by_its_title_its_words_and_the_button() {
    let location = "\u{201C}Shop\u{201D} Would Like to Use Your Location";
    let banner = |name: &str| other(name);
    const APP: &str = "com.example.app";
    for (bundle, role, title, answer, read) in [
        (
            APP,
            Role::Alert,
            "Delete it?",
            "Delete",
            Some((false, false)),
        ),
        (
            APP,
            Role::Alert,
            "Delete it?",
            "\"Cancel\"!",
            Some((false, true)),
        ),
        (
            APP,
            Role::Alert,
            "Sure?",
            "Later today",
            Some((false, false)),
        ),
        (
            APP,
            Role::Alert,
            "Use the camera?",
            "Not now",
            Some((true, true)),
        ),
        (
            HOME,
            Role::Alert,
            location,
            "Don\u{2019}t Allow",
            Some((true, true)),
        ),
        (
            HOME,
            Role::Alert,
            location,
            "Allow Once",
            Some((true, false)),
        ),
        // A sheet and a banner are the phone's own only on the Home Screen.
        (HOME, Role::Sheet, "AirDrop", "Accept", Some((false, false))),
        (APP, Role::Sheet, "Options", "Share", None),
        (
            HOME,
            banner("NotificationView"),
            "Mail",
            "Open",
            Some((false, false)),
        ),
        (
            HOME,
            banner("ShortBannerView"),
            "Mail",
            "Open",
            Some((false, false)),
        ),
        (APP, banner("NotificationView"), "Mail", "Open", None),
    ] {
        let p = alert(bundle, role, title, "One line of text.", answer);
        let read = read.map(|(permission, dismiss)| (title.to_owned(), permission, dismiss));
        assert_eq!(read_alert(&p, answer, true), read, "{title} {answer}");
        assert_eq!(read_alert(&p, "Other", true), None, "behind {title}");
    }
    // Without a title its first line stands for it; the page behind says nothing about it.
    let p = alert(APP, Role::Alert, "", "Turn on Bluetooth?", "OK");
    let read = Some(("Turn on Bluetooth?".to_owned(), true, false));
    assert_eq!(read_alert(&p, "OK", true), read);
}

/// A list of elements without a tree behind it: the alert is one of the elements, and what
/// lies in its frame is in it.
#[test]
fn an_alert_in_a_plain_list_is_read_by_where_things_lie() {
    let mut p = alert("com.example.app", Role::Alert, "", "Use the camera?", "OK");
    let mut listed = p.find("OK").clone();
    listed.index = 9;
    listed.role = Role::Alert;
    listed.label = "Shop".into();
    listed.frame = jarvis_proto::Rect::new(50.0, 300.0, 293.0, 160.0);
    p.screen.elements.push(listed);
    let read = Some(("Shop".to_owned(), true, false));
    assert_eq!(read_alert(&p, "OK", false), read);
    // An alert is in front of everything: any button is its button.
    assert_eq!(read_alert(&p, "Other", false), read);
    // The alert itself, its texts being elsewhere: the first texts of the screen count.
    let away = p.screen.elements.last_mut().unwrap();
    away.frame = jarvis_proto::Rect::new(50.0, 700.0, 293.0, 60.0);
    assert_eq!(read_alert(&p, "OK", false), read);
    assert_eq!(read_alert(&p, "Shop", false), None);
}

/// Where Return in a field leads: to the link the field holds once the text is typed. A
/// password never counts as one.
#[test]
fn return_opens_the_link_the_field_then_holds() {
    let opens = |held: &str, typed: &str| {
        let p = on(vec![field("Address", held, 100.0)]);
        let action = Action::Type {
            element: Some(1),
            text: typed.into(),
            submit: true,
        };
        navigated_links(&action, &p.screen)
    };
    assert_eq!(opens("", "shop.example/x"), ["shop.example/x"]);
    assert_eq!(opens("shop.exa", "mple/list"), ["shop.example/list"]);
    assert_eq!(opens("shop.example/x", ""), ["shop.example/x"]);
    assert_eq!(
        opens("shop.example/x", "shop.example/x"),
        ["shop.example/x"]
    );
    assert!(opens("", "socks").is_empty() && opens("see ", "you").is_empty());

    // The key on the keyboard that sends the field with the cursor in it.
    let key = |label: &str| node(Role::Key, label, [300.0, 780.0, 80.0, 40.0], vec![]);
    let mut address = field("Address", "shop.example/x", 160.0);
    address.focused = true;
    let bank = field("Other", "bank.example/y", 100.0);
    let p = on(vec![bank, address, key("Go"), key("a")]);
    let links = |label: &str| navigated_links(&p.tap(label), &p.screen);
    assert_eq!(links("Go"), ["shop.example/x"]);
    assert!(links("a").is_empty() && links("Address").is_empty());
    for (label, sends) in [
        ("Return", true),
        (" Enter", true),
        ("Search", true),
        ("Next", false),
        ("space", false),
    ] {
        assert_eq!(submit_key_label(label), sends, "{label:?}");
    }
    let held = |typed: &str| after_text(Some(p.find("Address")), typed);
    assert_eq!(held("/z"), "shop.example/x/z");
    assert_eq!(held("x"), "shop.example/x");
    assert_eq!(after_text(None, "x"), "x");
    let mut hidden = p.find("Address").clone();
    hidden.role = Role::SecureTextField;
    assert_eq!(after_text(Some(&hidden), "x"), "x");
    assert_eq!(submitted_link(Some(&hidden), ""), None);

    // A tool gets links in any of its arguments, inside a sentence too.
    let call = Action::CallTool {
        name: "note".into(),
        args: serde_json::json!({
            "a": "https://a.example/x",
            "b": "see bank.example/y now",
            "c": "socks",
            "d": ["evil.example/z"],
        }),
    };
    assert_eq!(
        navigated_links(&call, &p.screen),
        ["https://a.example/x", "bank.example/y", "evil.example/z"]
    );
}

/// "Continue" under a form pays when the form holds an amount, by its name or its shape, or
/// says who and how much, or shows an amount beside its fields. A price elsewhere on the
/// page, a phone number or a name alone do not make it a payment.
#[test]
fn a_neutral_button_pays_when_its_form_says_who_and_how_much() {
    let reads = |fields: Vec<UiNode>| {
        let mut kids = fields;
        kids.push(button("Continue", 400.0));
        let form = node(other("Other"), "", [0.0, 60.0, 393.0, 400.0], kids);
        let p = on(vec![form, line("Price elsewhere $5", 700.0)]);
        let tree = p.tree();
        let tap = p.tap("Continue");
        (
            presumed_money(&tap, &p.screen, Some(&tree)),
            presumed_money(&tap, &p.screen, None),
        )
    };
    let two = |a: (&str, &str), b: (&str, &str)| {
        reads(vec![field(a.0, a.1, 100.0), field(b.0, b.1, 150.0)])
    };
    let yes = (true, true);
    let no = (false, false);
    let nobody = ("Name", "Anna");
    assert_eq!(two(nobody, ("Note", "$900")), yes);
    assert_eq!(two(nobody, ("Note", "900,-")), yes);
    assert_eq!(two(nobody, ("Amount", "nine")), yes);
    assert_eq!(two(nobody, ("Amount", "lots")), no);
    assert_eq!(two(("To", "Bob"), ("Count", "50")), yes);
    assert_eq!(two(("To", "Bob"), ("Phone", "5550100")), no);
    assert_eq!(two(("To", ""), ("Count", "50")), no);
    assert_eq!(two(("Account", "Bob"), ("Count", "50")), no);
    assert_eq!(two(("To", "Bob"), ("Recipient", "50")), no);
    assert_eq!(two(("To", "50"), nobody), no);
    let stepper = node(
        other("Stepper"),
        "Amount",
        [16.0, 100.0, 100.0, 40.0],
        vec![],
    );
    assert_eq!(reads(vec![stepper.with_value("3")]), yes);
    // Only the tree tells what stands inside the form.
    let fee = vec![field("Name", "Anna", 100.0), line("Fee $3.00", 200.0)];
    assert_eq!(reads(fee), (true, false));

    // What besides text fields a form sends: what can be set to a value.
    let set = |role: Role, value: &str| {
        let n = node(role, "Size", [16.0, 100.0, 361.0, 44.0], vec![]);
        let p = on(vec![if value.is_empty() {
            n
        } else {
            n.with_value(value)
        }]);
        value_control(&p.screen.elements[0])
    };
    assert!(set(Role::Slider, "3") && set(Role::Picker, "") && set(Role::Button, "3"));
    for (role, value) in [
        (Role::Button, ""),
        (Role::StaticText, "3"),
        (Role::TextField, "3"),
        (Role::Switch, "1"),
    ] {
        assert!(!set(role.clone(), value), "{role:?}");
    }
}

/// What a question reads of a page, by the first words of each element.
fn read_of(p: &Page, target: &str) -> (Vec<String>, FactScreen) {
    let tree = p.tree();
    let read = fact_screen(&p.screen, Some(p.find(target).index), Some(&tree));
    let labels = read.screen.elements.iter().map(|e| e.label.clone());
    (labels.collect(), read)
}

/// A page of 400 prices: the question reads the 250 texts nearest the button, and from the
/// whole page only what names the total or the recipient; it says that it did not read all.
#[test]
fn a_very_long_page_is_read_around_the_button() {
    let price = |k: u32| line(&format!("Row {k} costs ${k}.25"), 10.0 * f64::from(k));
    let mut kids: Vec<UiNode> = (0..400).map(price).collect();
    kids.push(line("Order total $77.10", 3999.0));
    kids.push(line("Pay to", 4100.0));
    kids.push(line("Mallory", 4122.0));
    kids.push(button("Pay", 2000.0));
    let p = on(kids);
    let (labels, read) = read_of(&p, "Pay");
    assert!(read.capped);
    assert_eq!(labels.len(), 254);
    assert_eq!(labels.first().unwrap(), "Row 77 costs $77.25");
    assert_eq!(
        labels[249..],
        [
            "Row 326 costs $326.25",
            "Order total $77.10",
            "Pay to",
            "Mallory",
            "Pay"
        ]
    );
    let tree = p.tree();
    let tap = p.tap("Pay");
    let pay = RiskCategory::Payment;
    let q = question_with(&tap, &p.screen, pay, ScreenSource::Typed, Some(&tree), &[]);
    let q = render_rows(&q);
    for part in [
        "Amounts on screen: Order total $77.10; Row 326 costs $326.25",
        // Review pass 41 (F4): the page's text in quotes (was without).
        "Screen says: \"Pay to: Mallory\"",
        "Facts from the 250 nearest elements",
    ] {
        assert!(q.contains(part), "{part}: {q}");
    }
    // As many as are read: nothing is left out.
    for (n, capped) in [(250, false), (251, true)] {
        let mut kids: Vec<UiNode> = (0..n).map(price).collect();
        kids.push(button("Pay", 1000.0));
        let (labels, read) = read_of(&on(kids), "Pay");
        assert_eq!((labels.len(), read.capped), (251, capped));
    }
}

/// Very long texts are read at both ends, whichever part of an element they are; what a
/// field holds is read whole. No text is read beyond 2,000 letters.
#[test]
fn very_long_texts_are_read_in_part() {
    let long = "x".repeat(700);
    let value = node(Role::Button, "Z", [16.0, 200.0, 100.0, 40.0], vec![]);
    let hint = node(Role::Button, "Y", [16.0, 300.0, 100.0, 40.0], vec![]);
    let of = |kids: Vec<UiNode>| {
        let mut kids = kids;
        kids.push(button("Pay", 100.0));
        let elements = read_of(&on(kids), "Pay").1.screen.elements;
        let len = |t: &Option<String>| t.as_ref().map_or(0, String::len);
        let lens = |e: &Element| (e.label.len(), len(&e.value), len(&e.placeholder));
        elements.iter().map(lens).collect::<Vec<_>>()
    };
    assert_eq!(of(vec![line(&long, 10.0)])[0], (500, 0, 0));
    assert_eq!(of(vec![value.with_value(long.clone())])[0], (1, 500, 0));
    assert_eq!(
        of(vec![hint.with_placeholder(long.clone())])[0],
        (1, 0, 500)
    );
    let both = of(vec![line(&long, 10.0), field("Name", &long, 60.0)]);
    assert_eq!(both[1], (4, 700, 0));

    let huge = "x".repeat(2_500);
    let mut unnamed = field("", "", 200.0);
    unnamed.placeholder = Some(huge.clone());
    for kids in [
        vec![line(&huge, 10.0)],
        vec![field("Name", &huge, 60.0)],
        vec![unnamed],
    ] {
        let mut left = LeftOut::default();
        let e = read_capped(on(kids).screen, &mut left).elements.remove(0);
        let longest = [e.label, e.value.unwrap_or_default()]
            .iter()
            .chain(&e.placeholder)
            .map(String::len)
            .max();
        assert_eq!(longest, Some(2_000));
    }
    assert_eq!(read_cap(&"\u{e9}".repeat(1_500)), "\u{e9}".repeat(1_500));
}

/// More fields than a question reads: those of the button's own form first, then the
/// nearest others; what is left out is counted, passwords not.
#[test]
fn of_very_many_fields_the_forms_own_are_read_first() {
    let many = |name: &str, n: u32, y: f64| -> Vec<UiNode> {
        (0..n)
            .map(|k| field(&format!("{name} {k}"), "a", y + f64::from(k)))
            .collect()
    };
    let page_of = |inside: u32| {
        let mut kids = many("Form", inside, 60.0);
        kids.push(button("Send", 330.0));
        let form = node(other("Other"), "", [0.0, 60.0, 393.0, 320.0], kids);
        let mut kids = vec![form];
        kids.extend(many("Other", 150, 400.0));
        let mut secret = field("Secret", "s", 700.0);
        secret.role = Role::SecureTextField;
        secret.secure = true;
        kids.push(secret);
        on(kids)
    };
    let p = page_of(150);
    let (labels, read) = read_of(&p, "Send");
    assert_eq!((read.form_dropped, read.other_dropped), (0, 100));
    let kept = |name: &str| labels.iter().filter(|l| l.starts_with(name)).count();
    assert_eq!((kept("Form"), kept("Other")), (150, 50));
    assert!(labels.contains(&"Other 49".into()) && !labels.contains(&"Other 50".into()));
    let (labels, read) = read_of(&page_of(230), "Send");
    assert_eq!((read.form_dropped, read.other_dropped), (30, 150));
    assert!(labels.contains(&"Form 229".into()) && !labels.contains(&"Form 29".into()));
}

/// The whole question about sending this page's form, line by line.
fn asks(p: &Page, action: &Action, typed: &[TypedText], with_tree: bool) -> Vec<String> {
    let tree = p.tree();
    let send = RiskCategory::SendMessage;
    let tree = with_tree.then_some(&tree);
    question_with(action, &p.screen, send, ScreenSource::Typed, tree, typed)
        .into_iter()
        .map(|r| r.text)
        .collect()
}

/// Fields in a form with a button "Send" under them, and a search field outside it.
fn form(fields: Vec<UiNode>) -> Page {
    let mut kids = fields;
    kids.push(button("Send", 400.0));
    on(vec![
        node(other("Other"), "", [0.0, 60.0, 393.0, 400.0], kids),
        field("Search", "socks", 600.0),
    ])
}

const TO_BOB: &str = ". To/Account: To: \"bob@shop.example\"";
const SEARCH: &str = ". Fields: Search (filled)";

/// Sending a message: what is sent and to whom, by the form the button belongs to. What
/// Jarvis typed itself stands first.
#[test]
fn the_question_says_what_is_sent_and_to_whom() {
    let p = form(vec![
        field("To", "bob@shop.example", 100.0),
        field("Message", "see you on Friday", 150.0),
    ]);
    let tap = p.tap("Send");
    let typed = |field: u64, text: &str| {
        vec![TypedText {
            field,
            text: text.into(),
        }]
    };
    let theirs = ". Sends: To (shown above); Message: \"see you on Friday\"";
    let ours = ". Sends: Message: \"see you on Friday\"; To (shown above)";
    let message = p.find("Message").fingerprint;
    for (typed, sends) in [
        (vec![], theirs),
        (typed(message, "see you on Friday"), ours),
        // The field is known by its words when the page was drawn anew.
        (typed(999, "see you on Friday"), ours),
        (typed(999, "see you"), theirs),
        (typed(999, ""), theirs),
    ] {
        assert_eq!(
            asks(&p, &tap, &typed, true),
            ["Tap \"Send\" in Example", sends, TO_BOB, SEARCH],
            "{typed:?}"
        );
    }
    // A plain list does not tell what belongs to the form: everything may be sent.
    let all = format!("{theirs}; Search: \"socks\"");
    let list = asks(&p, &tap, &[], false);
    assert_eq!(list, ["Tap \"Send\" in Example", all.as_str(), TO_BOB]);
    let nowhere = Action::TapPoint { x: 0.5, y: 0.97 };
    assert_eq!(
        asks(&p, &nowhere, &[], true),
        ["Tap at (50%, 97%) in Example", all.as_str(), TO_BOB]
    );
    let on_send = Action::TapPoint { x: 0.5, y: 0.495 };
    assert_eq!(
        asks(&p, &on_send, &[], true)[0],
        "Tap at (50%, 50%) on \"Send\" in Example"
    );
}

/// Return sends the form too: with the words just typed at the end of the field.
#[test]
fn the_question_about_return_shows_the_whole_field() {
    let p = form(vec![
        field("To", "bob@shop.example", 100.0),
        field("Message", "see you on Friday", 150.0),
    ]);
    let enter = |field: &str, text: &str, submit: bool| Action::Type {
        element: Some(p.find(field).index),
        text: text.into(),
        submit,
    };
    let sends = |message: &str| {
        format!(", which submits the form. Sends: Message: \"{message}\"; To (shown above)")
    };
    assert_eq!(
        asks(&p, &enter("Message", " bye", true), &[], true),
        [
            "Type \"bye\" into \"Message\" and press Return in Example",
            &sends("see you on Friday bye"),
            TO_BOB,
            SEARCH
        ]
    );
    assert_eq!(
        asks(&p, &enter("Message", "", true), &[], true),
        [
            "Press Return in \"Message\" in Example",
            &sends("see you on Friday"),
            TO_BOB,
            SEARCH
        ]
    );
    // Typing alone sends nothing yet.
    assert_eq!(
        asks(&p, &enter("To", "eve", false), &[], true),
        [
            "Type \"eve\" into \"To\" in Example",
            ". Recipient not verified",
            ". Fields: Message (filled); Search (filled)"
        ]
    );
}

/// An empty form, and a button without a form: the question says so.
#[test]
fn the_question_says_when_nobody_is_named() {
    let p = form(vec![field("To", "", 100.0)]);
    let nobody = ". Recipient not verified";
    assert_eq!(
        asks(&p, &p.tap("Send"), &[], true),
        [
            "Tap \"Send\" in Example",
            ". Sends: To (empty)",
            nobody,
            SEARCH
        ]
    );
    let p = form(vec![]);
    assert_eq!(
        asks(&p, &p.tap("Send"), &[], true),
        [
            "Tap \"Send\" in Example",
            ". Sends: Search: \"socks\"",
            nobody
        ]
    );
}
/// Where a link goes is shown as the site that answers it: no name in front of an `@`
/// passes for it, letters that look like others are named, a very long name keeps its end.
#[test]
fn a_link_is_shown_by_the_site_that_answers() {
    let long = "a-very-long-host-name-that-goes-on-and-on.payments.example";
    let user = "(a user name before the host, not shown)";
    for (link, shown) in [
        ("shop.example", "shop.example".to_owned()),
        ("shop.example/", "shop.example".into()),
        (
            "shop.example?q=1",
            "shop.example, path and query \"?q=1\"".into(),
        ),
        (
            "shop.example:8443/x",
            "shop.example:8443, path and query \"/x\"".into(),
        ),
        // Review pass 41 (F4): what is not shaped like a host stands in quotes (was without).
        ("shop.example:80a", "\"shop.example:80a\"".into()),
        ("shop.example:", "\"shop.example:\"".into()),
        ("a::80", "\"a::80\"".into()),
        (
            "shop.example:x@evil.example:81",
            format!("evil.example:81 {user}"),
        ),
        (
            "xn--pple-43d.example",
            "xn--pple-43d.example (look-alike letters)".into(),
        ),
        (
            "sh\u{f3}p.example",
            "sh\u{f3}p.example (look-alike letters)".into(),
        ),
        // Review pass 41 (F2): and counts what it leaves out.
        (
            long,
            "a-very-long-\u{2026}-and-on.payments.example (22 not shown)".into(),
        ),
        ("", "no host".into()),
    ] {
        assert_eq!(link_place(link, 12), shown, "{link:?}");
    }
    for (typed, shown) in [
        (
            "https://shop.example/x",
            "https://shop.example, path and query \"/x\"",
        ),
        ("shop.example/x", "shop.example, path and query \"/x\""),
        ("localhost:80", "localhost:80"),
        ("mailto:bob@shop.example", "\"mailto:bob@shop.example\""),
        ("tel:+15550100", "\"tel:+15550100\""),
    ] {
        assert_eq!(submitted_link_text(typed, 40), shown, "{typed:?}");
    }
}

/// A link is the owner's when it stands in the request as a whole, not as a piece of
/// another one.
#[test]
fn a_link_is_the_owners_only_as_a_whole() {
    let link = "https://a.com/c";
    for (request, given) in [
        ("https://a.com/c", true),
        ("Open https://a.com/c now", true),
        ("Open https://a.com/c.", true),
        ("Open https://a.com/c? Thanks", true),
        ("(https://a.com/c)", true),
        ("\u{201C}https://a.com/c\u{201D} please", true),
        ("https://a.com/cc or https://a.com/c", true),
        ("Open https://a.com/cc", false),
        ("Open https://a.com/c.d", false),
        ("Open https://a.com/c?v=1", false),
        ("Open xhttps://a.com/c", false),
        ("Open -https://a.com/c", false),
    ] {
        assert_eq!(
            owner_gave_url(link, &["Hello", request]),
            given,
            "{request}"
        );
    }
    assert!(!owner_gave_url(" ", &["a b"]));
}

/// A button that says it does something else does not send what was typed: by its whole
/// name, or the whole name of its symbol.
#[test]
fn which_buttons_send_nothing() {
    for label in [
        "Cancel",
        "\"Cancel\"",
        "Go  back",
        "xmark",
        "xmark.circle.fill",
        "eye.slash",
        "photo.on.rectangle.angled",
    ] {
        assert!(not_submit_label(label), "{label:?}");
    }
    for label in [
        "",
        "+",
        "Back to shop",
        "Continue & close",
        "Add comment",
        "eyes",
        "xmark.bin",
        "photo.fill.on",
        "xmark circle",
    ] {
        assert!(!not_submit_label(label), "{label:?}");
    }
    let named = |name: &str| other(name);
    for (role, switch, slider, holds_a_value) in [
        (Role::Switch, true, false, false),
        (named("SwitchControl"), true, false, false),
        (named("Toggle"), true, false, false),
        (named("CheckBox"), true, false, false),
        (Role::Slider, false, true, true),
        (named("RangeSlider"), false, true, true),
        (named("Stepper"), false, false, true),
        (named("SegmentedControl"), false, false, true),
        (Role::Picker, false, false, true),
        (Role::TextField, false, false, true),
        (Role::Button, false, false, false),
        (named("Other"), false, false, false),
    ] {
        assert_eq!(is_switch_like(&role), switch, "{role:?}");
        assert_eq!(slider_like(&role), slider, "{role:?}");
        assert_eq!(is_value_role(&role), holds_a_value, "{role:?}");
    }
    for name in [
        "e-mail",
        "Username",
        "User name",
        "Login",
        "Your emails",
        "ID",
    ] {
        assert!(login_name(name), "{name}");
    }
    assert!(!login_name("Message") && !login_name("Promo code"));
}

/// After Jarvis typed, what a control does that the gate cannot read is presumed to send
/// the form it belongs to, if the form holds anything that is not the owner's own search or
/// the name of a sign-in.
#[test]
fn a_neutral_control_sends_the_form_it_belongs_to() {
    let owner = ["Search for wool socks"];
    let state = [TypedText {
        field: 999,
        text: "hello".into(),
    }];
    let sends = |p: &Page, action: &Action, state: &[TypedText]| {
        let tree = p.tree();
        presumed_submit_owned(action, &p.screen, Some(&tree), state, &owner)
    };
    let under = |fields: Vec<UiNode>, control: UiNode| {
        let mut kids = fields;
        kids.push(control);
        let form = node(other("Other"), "", [0.0, 60.0, 393.0, 400.0], kids);
        on(vec![form, field("Elsewhere", "text", 600.0)])
    };
    let role = |role: Role, mut n: UiNode| {
        n.secure = role == Role::SecureTextField;
        n.role = role;
        n
    };
    let message = || vec![field("Message", "hello", 100.0)];
    let go = || button("Continue", 300.0);

    let p = under(message(), go());
    assert!(sends(&p, &p.tap("Continue"), &state));
    assert!(!sends(&p, &p.tap("Continue"), &[]), "nothing was typed");
    let nowhere = Action::TapPoint { x: 0.5, y: 0.97 };
    assert!(sends(&p, &nowhere, &state), "an unknown spot");
    let empty = under(vec![field("Message", "", 100.0)], go());
    assert!(!sends(&empty, &empty.tap("Continue"), &state));

    // A control that sets something, a tab, a word that says otherwise.
    let slide = Action::Swipe {
        direction: jarvis_proto::Direction::Right,
        element: Some(2),
    };
    for (control, tapped, dragged) in [
        (role(Role::Slider, go()), false, true),
        (role(Role::Picker, go()), false, false),
        (role(Role::Switch, go()), false, false),
        (role(Role::Tab, go()), false, false),
        (button("Cancel", 300.0), false, false),
    ] {
        let what = format!("{:?}", control.role);
        let p = under(message(), control);
        assert_eq!(
            sends(&p, &Action::Tap { element: 2 }, &state),
            tapped,
            "{what}"
        );
        assert_eq!(sends(&p, &slide, &state), dragged, "{what}");
    }
    let bar = |bar: Role| {
        under(
            message(),
            node(bar, "", [0.0, 300.0, 393.0, 60.0], vec![go()]),
        )
    };
    let (tabs, tools) = (bar(Role::TabBar), bar(Role::Toolbar));
    assert!(!sends(&tabs, &tabs.tap("Continue"), &state));
    assert!(sends(&tools, &tools.tap("Continue"), &state));

    // A sign-in: the name beside a password is no message; anything else beside it is.
    let password = || role(Role::SecureTextField, field("Password", "x", 200.0));
    let mail = || field("E-mail", "anna@home.example", 100.0);
    let p = under(vec![mail(), password()], go());
    assert!(!sends(&p, &p.tap("Continue"), &state));
    let p = under(vec![mail(), password(), field("Code", "7", 150.0)], go());
    assert!(sends(&p, &p.tap("Continue"), &state));

    // The owner's own search is no message, another one is.
    let search = |words: &str| role(Role::SearchField, field("Search", words, 100.0));
    for (words, other_words) in [("wool socks", false), ("wool socks for bob", true)] {
        let p = under(vec![search(words)], go());
        assert_eq!(
            sends(&p, &p.tap("Continue"), &state),
            other_words,
            "{words}"
        );
        let enter = Action::Type {
            element: Some(1),
            text: words.into(),
            submit: true,
        };
        let empty = under(vec![search("")], go());
        assert_eq!(sends(&empty, &enter, &[]), other_words, "{words}");
    }
}

/// Return alone sends what the field holds, whoever typed it; in a text of many lines it
/// makes a new line unless the key says that it sends.
#[test]
fn what_return_sends() {
    let sends = |role: Role, held: &str, typed: &str, key: &str| {
        let mut f = field("Message", held, 100.0);
        f.secure = role == Role::SecureTextField;
        f.role = role;
        let mut p = on(vec![f]);
        p.screen.cues.return_key = Some(key.into());
        let tree = p.tree();
        presumed_return(Some(1), typed, &p.screen, Some(&tree), &[], &[])
    };
    assert!(sends(Role::TextField, "", "hello", "return"));
    assert!(sends(Role::TextField, "hello", "", "return"));
    assert!(!sends(Role::TextField, "", "", "return"));
    assert!(!sends(Role::SecureTextField, "", "hello", "go"));
    assert!(!sends(Role::TextView, "", "hello", "return"));
    assert!(sends(Role::TextView, "", "hello", "send"));
}
