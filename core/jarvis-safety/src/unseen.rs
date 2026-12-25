//! What nobody sees (`docs/reviews/2026-12-25/hidden-characters.md`).
//!
//! A label can hold characters that are not drawn: a zero-width space, a word joiner, a
//! variation selector, a tag. The English words were read without them, but not the name of
//! an icon (`arrow.up<U+200B>.circle.fill`), a host, a telephone number, the words beside a
//! price in a list row, or a word of another language that must stand letter for letter
//! (`S<U+200B>il`): there one such character made a tap free that asks without it.
//!
//! Two rules, both at the door and not in the readers, so that no reader has to remember them:
//!
//! 1. **What is drawn is what is judged.** Every entrance of the gate that is handed a screen
//!    goes on with [`Seen`] of it: the same screen without the characters nobody sees.
//! 2. **A character hidden inside a word or a number has no use in the name of a control**
//!    ([`hides_in_a_word`]): such a control is `Unverified`, whatever its words say.
//!
//! Not taken out: the direction controls ([`crate::drawn`] reads what they turn around; every
//! reader of words, names and numbers skips them), the format characters that fonts draw, and
//! what a text field holds, which is compared with what was typed there letter for letter.

use std::borrow::Cow;

use jarvis_proto::{Action, CompactScreen, Element, RawInput, RawNode, RiskCategory};

use crate::evaluate::ScreenTree;
use crate::lang::{is_latin, is_unspaced};
use crate::norm::{
    folds_to_ascii_letter, is_bidi_control, is_drawn_format, is_mark, is_thin_space,
};
use crate::text::{is_digit, is_invisible};

/// Whether `c` is drawn as nothing at all and turns nothing around.
fn unseen(c: char) -> bool {
    is_invisible(c) && !is_bidi_control(c) && !is_drawn_format(c)
}

/// Whether `c`, a letter by its category, is drawn as an empty place (the Hangul fillers, the
/// Braille blank, the null note head). It separates words like a space (`Pay<U+3164>now`) and
/// can stand inside one like a narrow one (`Del<U+3164>ete`), so it is read as a thin space,
/// which the gate reads both ways.
fn blank(c: char) -> bool {
    matches!(
        u32::from(c),
        0x115F | 0x1160 | 0x2800 | 0x3164 | 0xFFA0 | 0x1D159
    )
}

const THIN_SPACE: char = '\u{2009}';

/// `text` as it is drawn: without the characters nobody sees.
pub(crate) fn seen_text(text: &str) -> Cow<'_, str> {
    if !holds_unseen(text) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.chars()
            .filter_map(|c| match c {
                c if blank(c) => Some(THIN_SPACE),
                c if unseen(c) => None,
                c => Some(c),
            })
            .collect(),
    )
}

/// A letter of the scripts that have no use for a character nobody sees: Latin, Greek and
/// Cyrillic (and what is read as a Latin letter: `Ｓend`).
fn plain_letter(c: char) -> bool {
    c.is_alphabetic()
        && (is_latin(c)
            || matches!(u32::from(c), 0x0370..=0x052F | 0x1C80..=0x1C8F | 0x1F00..=0x1FFF)
            || folds_to_ascii_letter(c))
}

/// A letter, or a sign on one, of a script that puts spaces between its words. (Thai, Chinese
/// and their like put none; Mongolian writes its endings behind a thin space.)
fn spaced_letter(c: char) -> bool {
    (c.is_alphabetic() || is_mark(c)) && !is_unspaced(c) && !matches!(u32::from(c), 0x1800..=0x18AF)
}

/// A gap that is easily overlooked inside a word.
fn gap(c: char) -> bool {
    blank(c) || is_thin_space(c)
}

/// `text` with the words closed up that have a [`gap`] between two of their letters
/// (`E<U+200A>rase`), of any script; `None` when it has none.
pub(crate) fn closed_up(text: &str) -> Option<String> {
    if !text.chars().any(gap) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let letter = |i: Option<usize>| {
        i.and_then(|i| chars.get(i))
            .is_some_and(|c| (c.is_alphabetic() && !blank(*c)) || is_mark(*c))
    };
    let closed: String = chars
        .iter()
        .enumerate()
        .filter(|(i, c)| !(gap(**c) && letter(i.checked_sub(1)) && letter(Some(i + 1))))
        .map(|(_, c)| *c)
        .collect();
    (closed.len() < text.len()).then_some(closed)
}

/// Whether `c` belongs to the sign before it and changes how that is drawn: a variation
/// selector, a tag (the flag of England is a black flag and six tags).
fn belongs_to_the_one_before(c: char) -> bool {
    matches!(
        u32::from(c),
        0xFE00..=0xFE0F | 0x180B..=0x180F | 0xE0000..=0xE0FFF
    )
}

/// The frame of a key cap, drawn around the digit before it (`1<U+FE0F><U+20E3>`).
const KEY_CAP: char = '\u{20E3}';

/// Whether `text` hides a character inside a word or a number: between two characters that are
/// drawn, one of them a digit or a [`plain_letter`]. Writing has no use for it there.
/// What does have a use does not count: a soft hyphen between two letters (web pages are full
/// of them), a selector or a tag behind the sign it belongs to, a character at an edge
/// (`Send<U+200B>`), the joiners and breaks between letters of scripts that are written with
/// them (Persian, Thai).
///
/// So does a gap that is easily overlooked, a thin space or a [`blank`], between two letters
/// (`Contin<U+200A>ue`); beside a digit or a sign it is how times and units are written
/// (`9:41<U+202F>AM`).
pub(crate) fn hides_in_a_word(text: &str) -> bool {
    if !text.chars().any(|c| unseen(c) || is_thin_space(c)) {
        return false;
    }
    let read = |c: char| is_digit(c) || plain_letter(c);
    let mut before: Option<char> = None;
    let mut hidden: Vec<char> = Vec::new();
    for c in text.chars() {
        if unseen(c) || is_thin_space(c) {
            hidden.push(c);
            continue;
        }
        if c.is_whitespace() {
            before = None;
            hidden.clear();
            continue;
        }
        if let Some(b) = before {
            let counts = hidden.iter().any(|h| match *h {
                h if gap(h) => spaced_letter(b) && spaced_letter(c),
                '\u{AD}' => !(b.is_alphabetic() && c.is_alphabetic()),
                h if belongs_to_the_one_before(h) => read(b) && c != KEY_CAP,
                _ => read(b) || read(c),
            });
            if counts {
                return true;
            }
        }
        hidden.clear();
        before = Some(c);
    }
    false
}

/// Whether the name or the value of `el` hides a character inside a word (what a text field
/// holds is its content, not its name).
fn hides(el: &Element) -> bool {
    let value = el.value.as_deref().filter(|_| !el.role.is_text_input());
    [Some(el.label.as_str()), value, el.placeholder.as_deref()]
        .into_iter()
        .flatten()
        .any(hides_in_a_word)
}

/// What the second rule makes of `action` on `screen` as it was handed to the gate:
/// `Unverified` when a control it presses, or the field it types into, hides a character
/// inside a word. (A long row of free text is content, as everywhere.)
pub(crate) fn hidden_risk(action: &Action, screen: &CompactScreen) -> RiskCategory {
    match with_gaps(screen) {
        Cow::Owned(gapped) => {
            crate::phrases::max_risk(hidden_in(action, screen), hidden_in(action, &gapped))
        }
        Cow::Borrowed(screen) => hidden_in(action, screen),
    }
}

fn hidden_in(action: &Action, screen: &CompactScreen) -> RiskCategory {
    if !screen.elements.iter().any(hides) {
        return RiskCategory::None;
    }
    let field = match action {
        Action::Type { element, .. } => crate::classify::type_target(*element, screen),
        _ => None,
    };
    let pressed = crate::classify::read_targets(action, screen);
    let hidden = pressed
        .iter()
        .map(|(el, _)| *el)
        .filter(|el| !crate::classify::is_content_row(el))
        .chain(field)
        .any(hides);
    match hidden {
        true => RiskCategory::Unverified,
        false => RiskCategory::None,
    }
}

/// `screen` with the gaps narrower than a space in its texts, as they are drawn; the listing
/// writes them as spaces ([`jarvis_proto::ScreenCues::narrow`]). What is judged: read as a
/// space and as none (P42B-3). The owner is shown a space there, as the listing has it.
pub(crate) fn with_gaps(screen: &CompactScreen) -> Cow<'_, CompactScreen> {
    if screen.cues.narrow.is_empty() {
        return Cow::Borrowed(screen);
    }
    let mut out = screen.clone();
    let mut narrow = std::mem::take(&mut out.cues.narrow).into_iter().peekable();
    // Both by ascending index.
    for e in &mut out.elements {
        while narrow.next_if(|n| n.index < e.index).is_some() {}
        if let Some(n) = narrow.next_if(|n| n.index == e.index) {
            let drawn = |t: String| seen_text(&t).into_owned();
            if let Some(label) = n.label {
                e.label = drawn(label);
            }
            e.value = n.value.map(drawn).or(e.value.take());
            e.placeholder = n.placeholder.map(drawn).or(e.placeholder.take());
        }
    }
    Cow::Owned(out)
}

/// Goes on with `$screen` (and `$tree`) as they are drawn: the first line of every entrance of
/// the gate ([`crate::unseen`]) that says what the owner is shown. One that judges begins with
/// [`as_judged`].
macro_rules! as_drawn {
    ($screen:ident) => {
        let seen = $crate::unseen::Seen::of($screen, None);
        let $screen = seen.screen();
    };
    ($screen:ident, $tree:ident) => {
        let seen = $crate::unseen::Seen::of($screen, $tree);
        let $screen = seen.screen();
        let seen_tree = seen.tree();
        let $tree = seen_tree.as_ref();
    };
}
pub(crate) use as_drawn;

/// [`as_drawn`], with the narrow gaps in the texts ([`with_gaps`]).
macro_rules! as_judged {
    ($screen:ident) => {
        $crate::unseen::as_drawn!($screen);
        let gapped = $crate::unseen::with_gaps($screen);
        let $screen = &*gapped;
    };
    ($screen:ident, $tree:ident) => {
        $crate::unseen::as_drawn!($screen, $tree);
        let gapped = $crate::unseen::with_gaps($screen);
        let $screen = &*gapped;
    };
}
pub(crate) use as_judged;

/// A screen, and the raw tree handed over with it, as they are drawn.
pub(crate) struct Seen<'a> {
    screen: Cow<'a, CompactScreen>,
    tree: Option<ScreenTree<'a>>,
    nodes: Option<Vec<RawNode>>,
    inputs: Option<Vec<RawInput>>,
}

impl<'a> Seen<'a> {
    /// `screen` and `tree` themselves unless a text in them hides something (which costs one
    /// look at each text), so that what was worked out about a screen by its address holds.
    pub(crate) fn of(screen: &'a CompactScreen, tree: Option<&ScreenTree<'a>>) -> Seen<'a> {
        let tree = tree.copied();
        Seen {
            screen: seen_screen(screen),
            nodes: tree.and_then(|t| seen_nodes(t.nodes)),
            inputs: tree.and_then(|t| seen_inputs(t.inputs)),
            tree,
        }
    }

    pub(crate) fn screen(&self) -> &CompactScreen {
        &self.screen
    }

    pub(crate) fn tree(&self) -> Option<ScreenTree<'_>> {
        self.tree.map(|t| ScreenTree {
            nodes: self.nodes.as_deref().unwrap_or(t.nodes),
            inputs: self.inputs.as_deref().unwrap_or(t.inputs),
            ..t
        })
    }
}

fn holds_unseen(text: &str) -> bool {
    text.chars().any(unseen)
}

fn any_unseen<'t>(texts: impl IntoIterator<Item = Option<&'t str>>) -> bool {
    texts.into_iter().flatten().any(holds_unseen)
}

fn clear(text: &mut Option<String>) {
    if let Some(t) = text.as_deref().filter(|t| holds_unseen(t)) {
        *text = Some(seen_text(t).into_owned());
    }
}

fn seen_screen(screen: &CompactScreen) -> Cow<'_, CompactScreen> {
    let named = |e: &Element| {
        let value = e.value.as_deref().filter(|_| !e.role.is_text_input());
        any_unseen([Some(e.label.as_str()), value, e.placeholder.as_deref()])
    };
    let keyed = any_unseen([screen.cues.return_key.as_deref()])
        || screen.cues.hidden.iter().any(|h| holds_unseen(&h.label));
    if !keyed && !screen.elements.iter().any(named) {
        return Cow::Borrowed(screen);
    }
    let mut out = screen.clone();
    for e in &mut out.elements {
        if holds_unseen(&e.label) {
            e.label = seen_text(&e.label).into_owned();
        }
        clear(&mut e.placeholder);
        if !e.role.is_text_input() {
            clear(&mut e.value);
        }
    }
    clear(&mut out.cues.return_key);
    for h in &mut out.cues.hidden {
        h.label = seen_text(&h.label).into_owned();
        clear(&mut h.value);
    }
    Cow::Owned(out)
}

fn seen_nodes(nodes: &[RawNode]) -> Option<Vec<RawNode>> {
    any_unseen(nodes.iter().map(|n| n.label.as_deref())).then(|| {
        let mut out = nodes.to_vec();
        out.iter_mut().for_each(|n| clear(&mut n.label));
        out
    })
}

fn seen_inputs(inputs: &[RawInput]) -> Option<Vec<RawInput>> {
    let named = |i: &RawInput| any_unseen([i.label.as_deref(), i.placeholder.as_deref()]);
    inputs.iter().any(named).then(|| {
        let mut out = inputs.to_vec();
        for i in &mut out {
            clear(&mut i.label);
            clear(&mut i.placeholder);
        }
        out
    })
}
