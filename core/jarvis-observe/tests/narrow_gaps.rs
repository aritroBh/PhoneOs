#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Gaps narrower than a space (review pass 42, P42B-3): the listing writes a space, and the
//! safety gate is told what stands there (`ScreenCues::narrow`).

#[path = "common/ios.rs"]
mod ios;

use std::path::Path;

use jarvis_observe::{compact, compact_view};
use jarvis_proto::fixtures::{node, rect, screen};
use jarvis_proto::{CompactScreen, NarrowText, Role, Screen, UiNode};
use jarvis_safety::is_narrow_space;

/// What `ios` (the parser of recorded trees) uses to print a compact screen.
fn compact_text(c: &CompactScreen) -> String {
    format!("{c:?}")
}

fn app(kids: Vec<UiNode>) -> Screen {
    let window = UiNode::new(Role::Window, rect(0.0, 0.0, 393.0, 852.0)).with_children(kids);
    let root = UiNode::new(Role::Application, rect(0.0, 0.0, 393.0, 852.0));
    let root = root.with_label("Shop").with_children(vec![window]);
    screen("com.example.shop", "Shop", root, false)
}

fn at(y: f64) -> jarvis_proto::Rect {
    rect(16.0, y, 300.0, 40.0)
}

/// The only element of a page with `n` on it: its label as listed, and with its narrow gaps.
fn one(n: UiNode) -> (String, Option<NarrowText>) {
    let c = compact(&app(vec![n]));
    assert_eq!(c.elements.len(), 1, "{:#?}", c.elements);
    assert!(c.cues.narrow.len() <= 1);
    (c.elements[0].label.clone(), c.cues.narrow.first().cloned())
}

#[test]
fn the_listing_has_a_space_and_the_gate_what_stands_there() {
    for (raw, listed, narrow) in [
        ("De\u{200A}lete it", "De lete it", Some("De\u{200A}lete it")),
        ("7:53\u{202F}AM", "7:53 AM", Some("7:53\u{202F}AM")),
        ("Dele\nte", "Dele te", Some("Dele\nte")),
        // Two in a row, and one at the edge.
        ("Pa\u{2009}\u{200A}y", "Pa y", Some("Pa\u{2009}y")),
        ("\u{200A}Pay\u{200A}", "Pay", None),
        // As wide as a space, or with one in it.
        ("Pay now", "Pay now", None),
        ("Pay\u{A0}now", "Pay now", None),
        ("Pay\u{200A} \u{200A}now", "Pay now", None),
        ("Text\n Encrypted", "Text Encrypted", None),
    ] {
        let (label, cue) = one(node(Role::Button, raw, at(100.0)));
        assert_eq!(label, listed, "{raw:?}");
        let label = cue.and_then(|c| c.label);
        assert_eq!(label.as_deref(), narrow, "{raw:?}");
    }
}

/// A name put together from several texts keeps the gap of each, wherever it went.
#[test]
fn also_in_a_name_made_of_several_texts() {
    let texts = |a: &str, b: &str| {
        vec![
            node(Role::StaticText, a, at(100.0)),
            node(Role::StaticText, b, at(120.0)),
        ]
    };
    for (a, b, narrow) in [
        ("De\u{200A}lete", "Account", "De\u{200A}lete, Account"),
        ("Account", "Era\u{2009}se all", "Account, Era\u{2009}se all"),
    ] {
        for role in [Role::Cell, Role::Button] {
            let row = UiNode::new(role, rect(0.0, 90.0, 393.0, 80.0)).with_children(texts(a, b));
            let (label, cue) = one(row);
            assert_eq!(label, narrow.replace(is_narrow_space, " "));
            assert_eq!(cue.unwrap().label.as_deref(), Some(narrow));
        }
    }
    // A value, and what a field that is still empty shows.
    let volume = node(Role::Slider, "Volume", at(100.0)).with_value("De\u{200A}lete");
    let narrow = one(volume).1.unwrap();
    assert_eq!(
        (narrow.label, narrow.value),
        (None, Some("De\u{200A}lete".into()))
    );
    let field = UiNode::new(Role::TextField, at(100.0)).with_placeholder("Mes\u{200A}sage");
    let narrow = one(field).1.unwrap();
    assert_eq!(narrow.label.as_deref(), Some("Mes\u{200A}sage"));
}

/// What a field holds is content, and a secret is not read at all. Nothing of it is in a screen
/// that is written down.
#[test]
fn not_what_a_field_holds_and_not_in_what_is_written_down() {
    let field = node(Role::TextField, "Note", at(100.0)).with_value("De\u{200A}lete");
    assert_eq!(one(field).1, None);
    let mut secret = node(Role::SecureTextField, "Password", at(100.0));
    secret.value = Some("De\u{200A}lete".into());
    secret.secure = true;
    let page = app(vec![secret, node(Role::Button, "De lete", at(200.0))]);
    assert!(compact_view(&page).screen.cues.narrow.is_empty());

    let c = compact(&app(vec![node(Role::Button, "De\u{200A}lete", at(100.0))]));
    assert_eq!(c.cues.narrow.len(), 1);
    let written = serde_json::to_string(&c).unwrap();
    assert!(
        !written.contains('\u{200A}') && !written.contains("narrow"),
        "{written}"
    );
}

fn recorded(at: &Path, out: &mut Vec<Screen>) {
    for entry in std::fs::read_dir(at).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            recorded(&path, out);
        } else if path.extension().is_some_and(|e| e == "txt") {
            let text = std::fs::read_to_string(&path).unwrap();
            let typed = text.split("\n== raw XCUITest snapshot").next().unwrap();
            out.extend(ios::parse_screen(typed).ok());
        }
    }
}

/// On every recorded screen, with other gaps in the place of its spaces: with its narrow gaps a
/// text is the listed one but for the gaps.
#[test]
fn it_is_the_listed_text_but_for_the_gaps() {
    let gaps = ['\u{200A}', '\u{202F}', '\n', ' '];
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut screens = Vec::new();
    recorded(&here.join("tests/fixtures"), &mut screens);
    recorded(&here.join("../jarvis-agent/tests/fixtures"), &mut screens);
    assert!(screens.len() > 200, "{}", screens.len());
    let (mut found, mut k) = (0, 0);
    for mut s in screens {
        let plain = compact(&s);
        let mut open = vec![&mut s.root];
        while let Some(n) = open.pop() {
            for text in [&mut n.label, &mut n.value].into_iter().flatten() {
                *text = text
                    .chars()
                    .map(|c| {
                        k += usize::from(c == ' ');
                        if c == ' ' {
                            gaps[k % 4]
                        } else {
                            c
                        }
                    })
                    .collect();
            }
            open.extend(&mut n.children);
        }
        let c = compact(&s);
        let labels = |c: &CompactScreen| -> Vec<String> {
            c.elements.iter().map(|e| e.label.clone()).collect()
        };
        assert_eq!(labels(&c), labels(&plain), "the listing changed");
        for n in &c.cues.narrow {
            let e = c.get(n.index).unwrap();
            for (narrow, listed) in [(&n.label, Some(&e.label)), (&n.value, e.value.as_ref())] {
                let Some(narrow) = narrow else { continue };
                assert_eq!(&narrow.replace(is_narrow_space, " "), listed.unwrap());
                found += narrow.chars().filter(|c| is_narrow_space(*c)).count();
            }
        }
    }
    assert!(found > 1_000, "{found}");
}
