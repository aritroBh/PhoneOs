//! iOS's scroll indicators, one rule for the digest (the position is left out), for the
//! listing (the "more below" cue) and for the tap rule (an indicator takes no tap).
//!
//! Every scroll view, table, collection, web view and text view reports two, whether they
//! are drawn or not: an `Other` along its right or lower edge, up to 30 points thick, with
//! the number of pages in its label (`Vertical scroll bar, 3 pages`), the position as value
//! (`12%`) and a single empty `Other` in it, 3 points thick, flush with that edge: the bar.
//! All 856 indicators in the captured trees of iOS 26.5 and 27.2 have this shape, and
//! nothing else has.
//!
//! A phone in another language has other words in the label, and another region writes the
//! position in its own way (`0\u{a0}%` on a phone set to German formats). So an indicator is
//! known by its shape as well as by the English label.

use jarvis_proto::{Role, UiNode};

/// What a scroll indicator says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Indicator {
    /// For scrolling up and down.
    pub vertical: bool,
    /// How many pages the content has, when the label says it in digits.
    pub pages: Option<u32>,
    /// Where the view stands, 0 to 100, when the value says it in digits.
    pub percent: Option<u32>,
}

/// XCUITest's type name of a view that is nothing in particular.
const PLAIN: &str = "Other";
/// The strip an indicator is, across, in points (30 measured, less in a small text field).
const STRIP: f64 = 31.0;
/// The bar in it, across (3 measured; 2.9 while the lock screen scales its content).
const BAR: f64 = 3.5;
/// How far the bar may be from the strip's edge (0 measured).
const FLUSH: f64 = 1.0;
/// Longest label or value looked at, in bytes: theirs are short (30 at most), a page's node
/// may hold a book.
const LONGEST: usize = 200;

/// The scroll indicator `node` is, if it is one.
pub(crate) fn indicator(node: &UiNode) -> Option<Indicator> {
    let Role::Other(name) = &node.role else {
        return None;
    };
    if node.secure {
        return None; // Nothing is decided by a secret, not even this.
    }
    let value = node.value.as_deref().filter(|v| v.len() <= LONGEST)?;
    let label = node.label.as_deref().unwrap_or_default().trim();
    if label.len() > LONGEST || !is_percentage(value) {
        return None;
    }
    let (vertical, pages) = match english(label) {
        Some(said) => said,
        None if name == PLAIN => (bar_in(node)?, number(label)?),
        None => return None,
    };
    Some(Indicator {
        vertical,
        pages,
        percent: number(value).flatten().map(|p| p.min(100)),
    })
}

/// The direction and the pages of iOS's English label.
fn english(label: &str) -> Option<(bool, Option<u32>)> {
    let label = label.to_lowercase();
    let (vertical, rest) = match label.strip_prefix("vertical scroll bar,") {
        Some(rest) => (true, rest),
        None => (false, label.strip_prefix("horizontal scroll bar,")?),
    };
    let pages = rest.trim();
    let pages = pages
        .strip_suffix("pages")
        .or_else(|| pages.strip_suffix("page"))?
        .trim();
    let digits = !pages.is_empty() && pages.chars().all(|c| c.is_ascii_digit());
    digits.then(|| (vertical, pages.parse().ok()))
}

/// Whether `value` is a percentage as some region writes it: up to three digits and a
/// percent sign, before or after them, with spaces and marks of the writing direction.
fn is_percentage(value: &str) -> bool {
    let (mut digits, mut signs) = (0, 0);
    for c in value.chars() {
        match c {
            '%' | '\u{66a}' | '\u{fe6a}' | '\u{ff05}' => signs += 1,
            '\u{200e}' | '\u{200f}' | '\u{61c}' => {}
            c if c.is_numeric() => digits += 1,
            c if c.is_whitespace() => {}
            _ => return false,
        }
    }
    signs == 1 && (1..=3).contains(&digits)
}

/// The number in `text`: the outer `None` when there is none or more than one, the inner
/// when it is not written in ASCII digits.
fn number(text: &str) -> Option<Option<u32>> {
    let mut found = text
        .split(|c: char| !c.is_numeric())
        .filter(|d| !d.is_empty());
    let first = found.next()?;
    found.next().is_none().then(|| first.parse().ok())
}

/// The bar of the strip `node`: the only node in it, a plain one without words, thin or, as
/// long as the view has not been laid out, without an area.
fn bar_of(node: &UiNode) -> Option<&UiNode> {
    let [bar] = node.children.as_slice() else {
        return None;
    };
    let empty = |s: &Option<String>| s.as_deref().is_none_or(|t| t.trim().is_empty());
    let bare = matches!(&bar.role, Role::Other(name) if name == PLAIN)
        && bar.children.is_empty()
        && [&bar.label, &bar.value, &bar.identifier, &bar.placeholder]
            .into_iter()
            .all(empty);
    let f = &bar.frame;
    (bare && (f.width <= BAR || f.height <= BAR)).then_some(bar)
}

/// The direction of the strip `node`, by the bar in it.
fn bar_in(node: &UiNode) -> Option<bool> {
    let (s, b) = (&node.frame, &bar_of(node)?.frame);
    let is_bar = |strip: f64, bar: f64, gap: f64| {
        bar > 0.0 && bar <= BAR && strip > BAR && strip <= STRIP && gap.abs() <= FLUSH
    };
    if is_bar(s.width, b.width, s.max_x() - b.max_x()) {
        Some(true)
    } else if is_bar(s.height, b.height, s.max_y() - b.max_y()) {
        Some(false)
    } else {
        None
    }
}

/// Whether `node` is a scroll indicator that holds just its bar: what the digest leaves out,
/// because iOS moves the bar about while nothing scrolls.
pub(crate) fn holds_only_its_bar(node: &UiNode) -> bool {
    indicator(node).is_some() && bar_of(node).is_some()
}
