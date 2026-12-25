//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md): when a field that
//! writes a number its own way still holds what was typed, and what is mended when it does
//! not. Told wrongly, a text is typed twice or a wrong one is sent.

use jarvis_agent::typing::{
    arrived_inside, check_typed, repair, same_when_formatted, MismatchKind, Repair, TypedVerdict,
};

/// The same number, written as the field writes it, and numbers that only look alike.
#[test]
fn a_number_is_the_same_in_the_fields_own_writing() {
    for (typed, shown) in [
        ("-25", "$-25"),
        ("-25", " - 25"),
        ("555-1234", "5551234"),
        ("0123456", "+49 123456"),
        ("+49 30 1234567", "0049 30 1234567"),
        ("0049 30 1234567", "+49 30 1234567"),
        ("030 1234567", "+49 30 1234567"),
    ] {
        assert!(same_when_formatted(typed, shown), "{typed} as {shown}");
    }
    for (typed, shown) in [
        ("25", "$-25"),
        ("-25", "$25"),
        ("01/05/26", "1/6/26"),
        ("+1 234", "001234"),
        ("+12345", "0012345"),
        ("0301234567", "+1234 301234567"),
        ("0301234567", "+049 301234567"),
        ("+49 30 1234567", "030 7654321"),
    ] {
        assert!(!same_when_formatted(typed, shown), "{typed} as {shown}");
    }
}

fn arrived(typed: &str, before: &str, after: &str) -> bool {
    check_typed(typed, Some(before), Some(after), None) == TypedVerdict::Match
}

/// A number typed behind other text arrived when it stands there in the field's own writing,
/// also when the field writes the whole number anew.
#[test]
fn a_number_arrives_behind_what_was_there() {
    assert!(arrived("1234567", "Tel ", "Tel 123 4567"));
    assert!(arrived("1234567", "Reach me at ", "Reach me at 123 4567"));
    assert!(arrived("4", "123", "1,234"));
    assert!(!arrived("1234567", "Tel ", "Tel 123 4568"));
    assert!(!arrived("4", "123", "1,235"));
    // Behind it, not in the middle: nothing to tell the model.
    let inside = |typed, before, after| arrived_inside(typed, Some(before), Some(after), None);
    assert!(!inside("1234567", "Tel ", "Tel 123 4567"));
    assert!(!inside("Bob", "Hello", "Hello Bob"));
    assert!(inside("Bob", "Hello you", "Hello Bob you"));
    assert!(inside("12", "11", "1121"), "between the two ones");
}

/// In which way a text is wrong.
#[test]
fn each_kind_of_wrong_text_has_its_name() {
    let kind = |shown: &str| match check_typed("hello", None, Some(shown), None) {
        TypedVerdict::Mismatch { kind, .. } => Some(kind),
        _ => None,
    };
    for (shown, name) in [
        ("", MismatchKind::Missing),
        ("hel", MismatchKind::Truncated),
        ("hllo", MismatchKind::Dropped),
        ("heello", MismatchKind::Extra),
        ("jello", MismatchKind::Different),
        ("jell", MismatchKind::Different),
        ("jelloo", MismatchKind::Different),
    ] {
        assert_eq!(kind(shown), Some(name), "{shown:?}");
    }
}

/// What is mended: the rest is typed where the text stopped; a wrong end is deleted, not
/// more of it than allowed; a number the field writes its own way is only ever finished.
#[test]
fn only_a_sure_repair_is_made() {
    let mend = |typed: &str, shown: &str, most: usize| repair(typed, None, shown, None, most);
    let rest = |text: &str| Some(Repair::TypeRest(text.into()));
    let redo = |deletes: usize, keeps: &str, rest: &str| {
        Some(Repair::Redo {
            deletes,
            keeps: keeps.into(),
            rest: rest.into(),
        })
    };
    assert_eq!(mend("hello", "hel", 9), rest("lo"));
    // A kind of space the field put there instead is right.
    assert_eq!(mend("a bc", "a\u{a0}b", 9), rest("c"));
    assert_eq!(mend("hello", "hexx", 2), redo(2, "he", "llo"));
    assert_eq!(mend("hello", "hexx", 1), None);
    // iOS made one character of two dots and a wrong third one.
    assert_eq!(mend("..b", "\u{2026}", 9), redo(1, "", "..b"));

    assert_eq!(mend("123456", "123 4", 9), rest("56"));
    assert_eq!(mend("123456", "999", 9), None, "other digits");
    assert_eq!(mend("123-456", "(", 9), None, "nothing of it is there");
}
