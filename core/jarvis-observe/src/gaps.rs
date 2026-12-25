//! Gaps that are narrower than a space (review pass 42, P42B-3).
//!
//! The listing writes every run of white space as one space, so `De<U+200A>lete Account` was
//! listed as "De lete Account": two harmless words, where the owner reads "Delete". The safety
//! gate reads such a gap both ways, as the space it is and as none, but it never saw one.
//!
//! The listed text stays as it is: the prompt, the stored routines and the question go by it.
//! The gate is told beside it ([`jarvis_proto::ScreenCues::narrow`]) what an element says with
//! its narrow gaps in it.
//!
//! An element's text is put together from the texts of several nodes, but the words on both
//! sides of a gap stay next to each other. So the gaps are found again by these two words,
//! wherever the text went. A wide gap between the same two words elsewhere on the screen counts
//! as narrow then, which only makes the gate ask.

use std::collections::HashMap;

use jarvis_proto::{Element, HiddenText, NarrowText, UiNode};
use jarvis_safety::is_narrow_space;

use crate::compact::is_secure;
use crate::fingerprint::Fnv64;

/// The narrow gaps of a tree: the words around each (hashed) and the first character of the gap.
struct Gaps(HashMap<u64, char>);

/// The key of the gap between two words. The listing sets a comma behind a text it goes on after.
fn between(before: &str, after: &str) -> u64 {
    let mut h = Fnv64::new();
    h.field(before.trim_end_matches(','));
    h.field(after.trim_end_matches(','));
    h.finish()
}

/// Whether `text` may hold a narrow gap (almost none does): no character of it is ASCII but the
/// line breaks.
fn may_hold(text: &str) -> bool {
    text.bytes()
        .any(|b| b >= 0x80 || matches!(b, b'\n' | b'\r' | 0x0C))
}

impl Gaps {
    /// Every gap of the texts of `root` that holds nothing wider.
    fn of(root: &UiNode) -> Gaps {
        let mut gaps = Gaps(HashMap::new());
        let mut open = vec![root];
        while let Some(n) = open.pop() {
            let value = n.value.as_deref().filter(|_| !is_secure(n));
            for text in [n.label.as_deref(), value, n.placeholder.as_deref()] {
                if let Some(text) = text.filter(|t| may_hold(t)) {
                    gaps.note(text);
                }
            }
            open.extend(&n.children);
        }
        gaps
    }

    fn note(&mut self, text: &str) {
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let (before, tail) = rest.split_at(end);
            let next = tail.trim_start();
            let gap = tail.get(..tail.len() - next.len()).unwrap_or_default();
            if !next.is_empty() && gap.chars().all(is_narrow_space) {
                let end = next.find(char::is_whitespace).unwrap_or(next.len());
                let after = next.get(..end).unwrap_or_default();
                if let Some(c) = gap.chars().next() {
                    self.0.entry(between(before, after)).or_insert(c);
                }
            }
            rest = next;
        }
    }

    /// `text`, a listed one, with its narrow gaps; `None` when it has none.
    fn put_back(&self, text: &str) -> Option<String> {
        let words: Vec<&str> = text.split(' ').collect();
        let gap = |pair: &[&str]| match pair {
            [a, b] => self.0.get(&between(a, b)).copied(),
            _ => None,
        };
        if !words.windows(2).any(|p| gap(p).is_some()) {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        for (i, word) in words.iter().enumerate() {
            if let Some(before) = i.checked_sub(1).and_then(|b| words.get(b..=i)) {
                out.push(gap(before).unwrap_or(' '));
            }
            out.push_str(word);
        }
        Some(out)
    }
}

/// What the elements listed from the tree `root` say with their narrow gaps in them, for each
/// that has one. (What a text field holds is its content, not its name.) The gaps of `hidden`,
/// which only the gate reads, are put back in place.
pub(crate) fn narrow_texts(
    root: &UiNode,
    elements: &[Element],
    hidden: &mut [HiddenText],
) -> Vec<NarrowText> {
    let gaps = Gaps::of(root);
    if gaps.0.is_empty() {
        return Vec::new();
    }
    let put_back = |t: Option<&str>| t.and_then(|t| gaps.put_back(t));
    for h in hidden {
        if let Some(label) = put_back(Some(&h.label)) {
            h.label = label;
        }
    }
    elements
        .iter()
        .filter_map(|e| {
            let value = e.value.as_deref().filter(|_| !e.role.is_text_input());
            let narrow = NarrowText {
                index: e.index,
                label: put_back(Some(&e.label)),
                value: put_back(value),
                placeholder: put_back(e.placeholder.as_deref()),
            };
            let any =
                narrow.label.is_some() || narrow.value.is_some() || narrow.placeholder.is_some();
            any.then_some(narrow)
        })
        .collect()
}
