//! The question's rows (`QuestionRow`): a slot's cut (a release build's last resort) keeps
//! them joining to the cut text, and the composed rows are the question as they stand.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

fn rows(parts: &[(QuestionRowKind, &str)]) -> Vec<QuestionRow> {
    parts.iter().map(|(k, t)| row(*k, t)).collect()
}

#[test]
fn a_cut_keeps_the_rows_and_their_join() {
    let r = rows(&[
        (QuestionRowKind::Recipient, ". To/Account: To: \"bob\""),
        (
            QuestionRowKind::ScreenSays,
            ". Screen says: Pay to: Mallory",
        ),
    ]);
    let joined = render_rows(&r);
    for n in [0, 1, 5, 25, 26, 40, n_chars(&joined)] {
        let cut = hard_cut(&joined, n);
        let split = split_cut(&r, &cut);
        assert_eq!(render_rows(&split), cut, "{n}");
        assert!(split.iter().all(|r| !r.text.is_empty()));
        if let Some(first) = split.first() {
            assert_eq!(first.kind, QuestionRowKind::Recipient);
        }
    }
    // Uncut: the rows as they were.
    assert_eq!(fit_rows(r.clone(), 1000), r);
}

/// Review pass 41 (F5): the composed rows are the question; nothing is rewritten after the
/// pieces are written. (A sanitising pass over the whole line took the `screen` of Jarvis's
/// heading and a page's `Data` for the prompt's block marker.)
#[test]
fn the_rows_stand_as_they_are_composed() {
    let r = rows(&[
        (QuestionRowKind::Action, "Tap \"Pay\" in Shop"),
        (
            QuestionRowKind::Amount,
            ". Amounts on screen: \"Data plan $5.00\"",
        ),
    ]);
    assert_eq!(finish_question(r.clone()), r);
}

/// A debug build catches a piece that was not cleaned where it was written.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "a piece of the question was not cleaned")]
fn a_piece_that_was_not_cleaned_is_caught() {
    finish_question(rows(&[(QuestionRowKind::Action, "Tap  \"Pay\"")]));
}

/// A debug build catches a row of a fact family without its marker.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "row reads")]
fn a_row_without_its_marker_is_caught() {
    finish_question(rows(&[
        (QuestionRowKind::Action, "Tap \"Pay\""),
        (QuestionRowKind::Amount, ". Amounts on (screen data)"),
    ]));
}
