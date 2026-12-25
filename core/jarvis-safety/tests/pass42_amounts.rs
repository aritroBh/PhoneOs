#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 42, part A, at the gate: amounts, masking and characters in the owner's question.
//! `a<N>_…` is finding P42A-<N> (`docs/reviews/2026-12-25/pass42-question.md`).

mod common;

use common::{app_screen, button, label};
use jarvis_proto::{Action, CompactScreen, ConfirmRequest, Element, Policy, Rect};
use jarvis_safety::{evaluate, evaluate_confined, Decision, ScreenSource};

fn tap(element: u32) -> Action {
    Action::Tap { element }
}

fn asked(d: Decision) -> ConfirmRequest {
    match d {
        Decision::Confirm(r) => r,
        other => panic!("not asked: {other:?}"),
    }
}

fn ask(s: &CompactScreen, a: &Action) -> ConfirmRequest {
    asked(evaluate(&Policy::default(), a, s, None))
}

fn at(mut e: Element, y: f64) -> Element {
    e.frame = Rect::new(16.0, y, 361.0, 24.0);
    e
}

/// The digits of `s`, those of Nepali and Burmese too.
fn digits(s: &str) -> String {
    let zero = |c: char| match c {
        '0'..='9' => Some('0'),
        '\u{966}'..='\u{96F}' => Some('\u{966}'),
        '\u{1040}'..='\u{1049}' => Some('\u{1040}'),
        _ => None,
    };
    s.chars()
        .filter_map(|c| char::from_digit(u32::from(c) - u32::from(zero(c)?), 10))
        .collect()
}

// ---- P42A-1: an amount with a space between its thousands ------------------------------------

/// Prices as iOS writes them in French, Hungarian, Russian (U+202F or U+00A0 between the
/// thousands), each in one line of text above the button. The line is cut to its start and its
/// end, and the end begins inside the amount: 12 345,67 EUR is asked about as "345,67 EUR".
#[test]
fn a1_an_amount_is_never_shown_by_its_last_group_alone() {
    let mut wrong = Vec::new();
    for (line, amount) in [
        (
            "Montant du virement à exécuter aujourd’hui",
            "12\u{202F}345,67\u{A0}EUR",
        ),
        (
            "Montant total à payer, livraison comprise",
            "1\u{202F}249,50\u{A0}CHF",
        ),
        (
            "Montant total à payer aujourd’hui",
            "1\u{202F}234\u{202F}567,00\u{A0}€",
        ),
        (
            "Fizetendő végösszeg a szállítással együtt",
            "1\u{A0}234\u{A0}567\u{A0}Ft",
        ),
        (
            "Итого к оплате с учётом доставки на дом",
            "1\u{A0}234\u{A0}567,00\u{A0}₽",
        ),
    ] {
        let s = app_screen(vec![
            at(label(1, &format!("{line} {amount}")), 120.0),
            at(button(2, "Pay"), 700.0),
        ]);
        let q = ask(&s, &tap(2)).summary;
        // The last group is there, the whole amount is not.
        let last = digits(
            amount
                .rsplit(['\u{202F}', '\u{A0}'])
                .nth(1)
                .unwrap_or_default(),
        );
        if digits(&q).contains(&last) && !digits(&q).contains(&digits(amount)) {
            wrong.push(q);
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// In a question that is nearly full (here: a tree deeper than Jarvis reads, and a note on what
/// it read before) the smaller amounts stand alone: four prices of 1 990 to 4 990 euros read
/// `990,00 €; 990,00 €; 990,00 €; 990,00 €`.
#[test]
fn a1_an_amount_that_stands_alone_is_the_whole_amount() {
    let mut els: Vec<Element> = (1..=5)
        .map(|i| {
            let text = format!("Article {i} de votre commande livré demain : {i} 990,00 €");
            at(label(i, &text), 60.0 + 40.0 * f64::from(i))
        })
        .collect();
    els.push(at(label(6, "Total de votre commande : 12 345,67 €"), 420.0));
    els.push(at(button(7, "Pay"), 700.0));
    let q = asked(evaluate_confined(
        &Policy::default(),
        &tap(7),
        &app_screen(els),
        None,
        ScreenSource::Incomplete,
        None,
        &[],
        &[],
        &["Messages".to_owned()],
    ))
    .summary;
    assert!(!q.contains("; 990,00 €"), "{q}");
}

/// The same on the button itself: the label is cut, and what is kept of the amount is wrong.
#[test]
fn a1_the_amount_a_cut_label_keeps_is_the_whole_amount() {
    for (l, whole, group) in [
        (
            "Payer maintenant la totalité de la commande, soit 12 345,67 EUR en une fois avec la carte enregistrée sur ce compte",
            "12 345,67 EUR",
            "345,67 EUR",
        ),
        (
            "Zapłać teraz całą kwotę zamówienia, czyli 5 000,00 PLN, kartą zapisaną na tym koncie i zakończ zakupy",
            "5 000,00 PLN",
            "000,00 PLN",
        ),
    ] {
        let q = ask(&app_screen(vec![button(1, l)]), &tap(1)).summary;
        assert_eq!(q.matches(group).count(), q.matches(whole).count(), "{q}");
    }
}

/// The largest amount on the screen is always in the question (fifth review) — by its value:
/// `9 000 000,00` counts as 0.
#[test]
fn a1_the_largest_amount_is_the_largest() {
    let mut els: Vec<Element> = (1..=8)
        .map(|i| {
            at(
                label(i, &format!("Position {i}: 9{i}0,00 €")),
                60.0 + 40.0 * f64::from(i),
            )
        })
        .collect();
    els.push(at(label(9, "Kaufpreis 9 000 000,00 €"), 460.0));
    els.push(at(button(10, "Pay"), 700.0));
    let q = ask(&app_screen(els), &tap(10)).summary;
    assert!(q.contains("9 000 000,00"), "{q}");
}
