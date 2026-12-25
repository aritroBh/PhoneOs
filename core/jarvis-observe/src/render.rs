//! Prompt text for a compact screen, degraded gracefully to fit a token budget.

use jarvis_proto::{CompactScreen, CoverKind, Element, Role};

/// Label caps (in characters) tried in order when the full text is over budget.
const LABEL_CAPS: [usize; 4] = [48, 32, 20, 12];

/// Hundredths of a token for each piece of a text, as [`estimate_tokens`] counts them.
///
/// Fitted on the 142 captured iOS screens and the scripted tasks' prompts with the tokenizers
/// of Gemma 4 and Qwen3.5: the estimate is 0.89 to 1.23 times the real count there, 1.01 on
/// average (four bytes per token, the estimate before, was 0.53 to 0.98 times it: digits,
/// brackets, quotes and line breaks are a token each, and a screen is full of them). Other
/// scripts come out high, never low: Russian 1.7 times, Japanese 2.3 times.
mod weight {
    /// The start of a word, or of a hump in `StaticText`.
    pub(super) const WORD: usize = 105;
    /// Each letter of a word after the sixth.
    pub(super) const LONG: usize = 25;
    /// Letters of a word that come with its first token.
    pub(super) const SHORT: usize = 6;
    /// Digits and line breaks.
    pub(super) const DIGIT: usize = 100;
    /// Any other ASCII character but a space, which belongs to the word after it.
    pub(super) const SIGN: usize = 90;
    /// Characters of two bytes (accents, Greek, Cyrillic, Arabic, Hebrew).
    pub(super) const TWO_BYTES: usize = 45;
    /// Characters of three bytes (Chinese, Japanese, Korean, typographic signs).
    pub(super) const THREE_BYTES: usize = 90;
    /// Characters of four bytes (emoji).
    pub(super) const FOUR_BYTES: usize = 250;
}

/// The weight of `text` in hundredths of a token. Texts joined at a line break add up.
fn weigh(text: &str) -> usize {
    let mut sum = 0usize;
    // Letters of the current word so far, and whether the last one was a small letter.
    let mut run = 0usize;
    let mut small = false;
    for b in text.bytes() {
        if b.is_ascii_alphabetic() {
            if run == 0 || (small && b.is_ascii_uppercase()) {
                sum += weight::WORD;
                run = 1;
            } else {
                run += 1;
                if run > weight::SHORT {
                    sum += weight::LONG;
                }
            }
            small = b.is_ascii_lowercase();
            continue;
        }
        run = 0;
        sum += match b {
            // The later bytes of a character: its first one counted for all.
            b' ' | 0x80..=0xBF => 0,
            b'\n' | b'0'..=b'9' => weight::DIGIT,
            0x00..=0x7F => weight::SIGN,
            0xC0..=0xDF => weight::TWO_BYTES,
            0xE0..=0xEF => weight::THREE_BYTES,
            0xF0..=0xFF => weight::FOUR_BYTES,
        };
    }
    sum
}

/// Tokens `text` takes, estimated (see [`weight`]); never 0 for a text that has any.
pub fn estimate_tokens(text: &str) -> u32 {
    tokens_of_weight(weigh(text)).max(u32::from(!text.is_empty()))
}

/// [`estimate_tokens`] of a text of this weight.
fn tokens_of_weight(hundredths: usize) -> u32 {
    u32::try_from(hundredths.div_ceil(100)).unwrap_or(u32::MAX)
}

/// The role as the rendered screen names it (`Button`, `Cell`, ...).
pub fn role_name(role: &Role) -> &str {
    match role {
        Role::Button => "Button",
        Role::Link => "Link",
        Role::TextField => "TextField",
        Role::SecureTextField => "SecureTextField",
        Role::TextView => "TextView",
        Role::SearchField => "SearchField",
        Role::StaticText => "StaticText",
        Role::Image => "Image",
        Role::Cell => "Cell",
        Role::Switch => "Switch",
        Role::Slider => "Slider",
        Role::Picker => "Picker",
        Role::Tab => "Tab",
        Role::NavigationBar => "NavigationBar",
        Role::TabBar => "TabBar",
        Role::Toolbar => "Toolbar",
        Role::Alert => "Alert",
        Role::Sheet => "Sheet",
        Role::Keyboard => "Keyboard",
        Role::Key => "Key",
        Role::ScrollView => "ScrollView",
        Role::Table => "Table",
        Role::CollectionView => "CollectionView",
        Role::WebView => "WebView",
        Role::Window => "Window",
        Role::Application => "Application",
        // Probe run 134: an edit menu's item keeps its own name (it is pressed like a button).
        r if r.is_menu_item() => "MenuItem",
        Role::Other(_) => "Other",
    }
}

/// Escapes `"`, `\` and control characters so a label stays on one line inside quotes.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Cuts `s` to at most `cap` characters, ending in `…` when cut.
fn truncate(s: &str, cap: Option<usize>) -> String {
    match cap {
        Some(cap) if s.chars().count() > cap => {
            let mut t: String = s.chars().take(cap.saturating_sub(1)).collect();
            t.push('…');
            t
        }
        _ => s.to_owned(),
    }
}

/// `on`/`off` for a switch whose value is one of the forms iOS and SwiftUI report
/// (`1`/`0`, `true`/`false`, `on`/`off`); `None` for anything else, which is shown raw.
/// Only the rendering changes: `Element::value` keeps the raw value for verification.
pub fn switch_state(e: &Element) -> Option<&'static str> {
    if e.role != Role::Switch {
        return None;
    }
    match e
        .value
        .as_deref()
        .map(str::trim)?
        .to_ascii_lowercase()
        .as_str()
    {
        "1" | "true" | "on" => Some("on"),
        "0" | "false" | "off" => Some("off"),
        _ => None,
    }
}

/// The marker after a covered control's line, or that of an element its scroll view does not
/// show: a tap on it would be refused (see
/// `jarvis_observe::compact`'s `cues.covered`). Fixed text; the cover is named by its role
/// only, never by its label.
pub fn cover_marker(by: CoverKind) -> &'static str {
    match by {
        CoverKind::NavigationBar => " (under the navigation bar: scroll)",
        CoverKind::TabBar => " (under the tab bar: scroll)",
        CoverKind::Toolbar => " (under the toolbar: scroll)",
        CoverKind::Keyboard => " (under the keyboard)",
        CoverKind::Other => " (covered)",
        CoverKind::OutOfView => " (under the edge of its list: scroll)",
    }
}

/// Probe run 134: the marker after the line of an element whose position on screen is not
/// known (`cues.unplaced`: inside another process's remote container, the share sheet's).
/// A tap, long press, typing, clear or drag naming it is refused
/// (`jarvis_safety::unplaced_target`, the same cue). Fixed text.
pub const UNPLACED_MARKER: &str = " (position not known: cannot be tapped)";

/// The marker after the line of a secure field that holds something (`cues.filled`): that it
/// does, never what. Fixed text.
pub const FILLED_MARKER: &str = " (filled)";

/// The marker after the line of iOS's own suggestion for a sign-in (`cues.offers`): the one
/// way Jarvis fills in a password, a passkey or a code. Fixed text: a page that writes these
/// words writes them inside the quotes of its own label.
pub const OFFER_MARKER: &str = " (offered by iOS)";

/// Longest name of a row after a control that reads like another one, in characters.
const ROW_NAME_CHARS: usize = 40;

/// `e`'s line. With the name of its row when another control reads the same (`[5] Button "Mark
/// as completed" for "Pay rent"`); with the cover marker when the screen's cues say a tap on it
/// is refused, or the position marker when its position is not known. A focused input needs no
/// tap: iOS keeps it clear of the keyboard, over the rows of the list (Spotlight's field in
/// probe run 134), and typing goes into it as it is.
fn line_of(screen: &CompactScreen, e: &Element, cap: Option<usize>) -> String {
    let mut line = element_line(e, cap, screen.cues.back == Some(e.index));
    if let Some(row) = screen.cues.row_name_of(e.index).and_then(|i| screen.get(i)) {
        let cap = cap.map_or(ROW_NAME_CHARS, |c| c.min(ROW_NAME_CHARS));
        line.push_str(&format!(
            " for \"{}\"",
            escape(&truncate(&row.label, Some(cap)))
        ));
    }
    if screen.cues.is_filled(e.index) {
        line.push_str(FILLED_MARKER);
    }
    if screen.cues.offer_of(e.index).is_some() {
        line.push_str(OFFER_MARKER);
    }
    if screen.cues.is_unplaced(e.index) {
        line.push_str(UNPLACED_MARKER);
    } else if let Some(by) = screen
        .cues
        .cover_of(e.index)
        .filter(|_| !(e.focused && e.role.is_text_input()))
    {
        line.push_str(cover_marker(by));
    }
    line
}

/// `back`: `e` is the navigation bar's back button (`cues.back`).
fn element_line(e: &Element, cap: Option<usize>, back: bool) -> String {
    let mut line = format!("[{}] {}", e.index, role_name(&e.role));
    if !e.label.is_empty() {
        line.push_str(&format!(" \"{}\"", escape(&truncate(&e.label, cap))));
    }
    let switch = switch_state(e);
    match (&e.value, &e.placeholder) {
        _ if switch.is_some() => {}
        (Some(v), _) => line.push_str(&format!(" value=\"{}\"", escape(&truncate(v, cap)))),
        (None, Some(p)) if e.role.is_text_input() && *p != e.label => {
            line.push_str(&format!(" placeholder=\"{}\"", escape(&truncate(p, cap))));
        }
        _ => {}
    }
    let mut flags: Vec<&str> = Vec::new();
    if let Some(state) = switch {
        flags.push(state);
    }
    if e.focused {
        flags.push("focused");
    }
    if e.selected {
        flags.push("selected");
    }
    if !e.enabled {
        flags.push("disabled");
    }
    if back {
        flags.push("back");
    }
    if !flags.is_empty() {
        line.push_str(&format!(" ({})", flags.join(", ")));
    }
    line
}

fn header(screen: &CompactScreen) -> String {
    let mut out = match &screen.app_name {
        Some(name) if !name.is_empty() => format!("App: {name} ({})", screen.app_bundle_id),
        _ => format!("App: {}", screen.app_bundle_id),
    };
    if screen.keyboard_visible {
        out.push_str("\nKeyboard: visible");
        // The Return key's label only when it says more than "return" (a "send" key sends), and
        // with it how the key is pressed, as the rule about `type` in the system prompt writes
        // it: the key is no row, and a real model that wanted to press "go" looked for one and
        // tapped something else, three times in one task (REAL-8). It takes as many tokens as
        // the name alone did (` (Return key: "go")`).
        if let Some(key) = screen
            .cues
            .return_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty() && !k.eq_ignore_ascii_case("return"))
        {
            out.push_str(&format!(", \"{}\" = submit:true", escape(key)));
        }
    }
    if let Some((page, count)) = screen.cues.page {
        out.push_str(&format!("\nPage {page} of {count}"));
        out.push_str(match (page > 1, page < count) {
            (_, true) => " (scroll right for the next page)",
            (true, false) => " (scroll left for the previous page)",
            (false, false) => "",
        });
    }
    if screen.cues.more_above {
        out.push_str(&format!("\n{MORE_ABOVE}"));
    }
    out
}

/// Cue line when a list continues above the visible part.
pub const MORE_ABOVE: &str = "… more above; scroll up";
/// Cue line when a list continues below the visible part.
pub const MORE_BELOW: &str = "… more below; scroll down";

/// The footer lines of a rendering that omits `omitted` static texts and cuts `cut` shown
/// elements from the bottom.
fn footer(screen: &CompactScreen, omitted: usize, cut: usize) -> String {
    let mut out = String::new();
    if omitted > 0 {
        out.push_str(&format!("\n… {omitted} static texts omitted"));
    }
    if cut > 0 {
        out.push_str(&format!("\n… {cut} more elements below; scroll down"));
    } else if screen.cues.more_below {
        out.push('\n');
        out.push_str(MORE_BELOW);
    }
    out
}

/// A screen as text that fits a budget, still in pieces.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rows {
    /// The lines above the elements: the app, the keyboard, the page.
    pub header: String,
    /// The elements that fit, top to bottom: their index on the screen and what is said about
    /// each (`Button "Sign in"`), without a number.
    pub rows: Vec<(u32, String)>,
    /// The lines below the elements; empty when there is nothing to say.
    pub footer: String,
}

/// The header and every element's line at `cap`, or `None` as soon as they and `footer`
/// are over budget (`fits` of their weight is false).
fn lines_within(
    screen: &CompactScreen,
    fixed: usize,
    cap: Option<usize>,
    wider: impl Fn(&Element) -> usize,
    fits: impl Fn(usize) -> bool,
) -> Option<Vec<(u32, String)>> {
    let mut out = Vec::with_capacity(screen.elements.len());
    let mut weight = fixed;
    for e in &screen.elements {
        let line = line_of(screen, e, cap);
        weight += weight::DIGIT + weigh(&line) + wider(e);
        if !fits(weight) {
            return None;
        }
        out.push((e.index, line));
    }
    fits(weight).then_some(out)
}

/// Smallest `n` in `0..=max` with `fits(n)`, assuming `fits` is monotone; `None` if even `max` fails.
fn smallest_fitting(max: usize, fits: impl Fn(usize) -> bool) -> Option<usize> {
    if !fits(max) {
        return None;
    }
    let (mut lo, mut hi) = (0, max);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    Some(lo)
}

/// Positions of static texts, farthest from any interactive element first (ties: lowest on screen first).
fn static_text_omission_order(screen: &CompactScreen) -> Vec<usize> {
    let mut anchors: Vec<f64> = screen
        .elements
        .iter()
        .filter(|e| e.role.is_interactive())
        .map(|e| e.frame.center().y)
        .collect();
    anchors.sort_by(f64::total_cmp);
    let distance = |y: f64| -> f64 {
        let at = anchors.partition_point(|a| *a < y);
        let below = anchors.get(at).map(|a| (a - y).abs());
        let above = at
            .checked_sub(1)
            .and_then(|i| anchors.get(i))
            .map(|a| (y - a).abs());
        match (above, below) {
            (Some(a), Some(b)) => a.min(b),
            (Some(d), None) | (None, Some(d)) => d,
            (None, None) => f64::INFINITY,
        }
    };
    let mut texts: Vec<(usize, f64)> = screen
        .elements
        .iter()
        .enumerate()
        .filter(|(_, e)| e.role == Role::StaticText)
        .map(|(i, e)| (i, distance(e.frame.center().y)))
        .collect();
    texts.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
    texts.into_iter().map(|(i, _)| i).collect()
}

/// Renders the screen as prompt text within `budget_tokens` (see [`estimate_tokens`]).
///
/// First line `App: Name (bundle.id)`, then `Keyboard: visible` when up (with
/// `, "send" = submit:true` when the Return key reads anything but "return"), then one
/// line per element, e.g. `[4] TextField "Email" value="a@b.c" (focused)`. Over budget, it degrades in order: truncate long labels and values; omit static
/// texts far from interactive elements (`… N static texts omitted`); drop elements from the
/// bottom (`… N more elements below; scroll down`). Element indices are never renumbered. If even the header and footer exceed the budget, those alone are returned.
///
/// The back button of the navigation bar has the flag `back`: iOS labels it with the previous
/// page's title.
///
/// Switches show `(on)`/`(off)` instead of their raw `0`/`1` value ([`switch_state`]). The
/// screen's [`jarvis_proto::ScreenCues`] add one line each: `Page 1 of 2 (swipe left for
/// the next page)` and `… more above; scroll up` after the header, `… more below; scroll
/// down` at the end (the budget-cut line says the same when elements were dropped).
pub fn render(screen: &CompactScreen, budget_tokens: u32) -> String {
    let fitted = fit(screen, budget_tokens, |_| 0);
    let size = fitted.rows.iter().map(|(_, l)| l.len() + 1).sum::<usize>();
    let mut out = String::with_capacity(fitted.header.len() + size + fitted.footer.len());
    out.push_str(&fitted.header);
    for (_, line) in &fitted.rows {
        out.push('\n');
        out.push_str(line);
    }
    out.push_str(&fitted.footer);
    out
}

/// The same choice of rows as [`render`]'s, in pieces, for a caller that numbers the rows
/// itself. The budget leaves room for numbers up to `last_number`.
pub fn render_rows(screen: &CompactScreen, budget_tokens: u32, last_number: u32) -> Rows {
    let digits = |n: u32| n.max(1).ilog10() as usize;
    let widest = digits(last_number);
    let fitted = fit(screen, budget_tokens, |e| {
        widest.saturating_sub(digits(e.index)) * weight::DIGIT
    });
    Rows {
        rows: fitted
            .rows
            .into_iter()
            .map(|(index, line)| {
                let text = line.split_once("] ").map_or("", |(_, text)| text);
                (index, text.to_owned())
            })
            .collect(),
        footer: fitted.footer.trim_start_matches('\n').to_owned(),
        header: fitted.header,
    }
}

/// The rows (with their numbers) that fit. `wider`: weight a row takes besides its line.
fn fit(screen: &CompactScreen, budget_tokens: u32, wider: impl Fn(&Element) -> usize) -> Rows {
    // Each candidate rendering is the header, element lines and footer lines; its size is
    // the sum of their weights. Candidates are weighed, and only the one returned is built.
    let fits = |weight: usize| tokens_of_weight(weight) <= budget_tokens;
    let header = header(screen);
    let head_weight = weigh(&header);
    let texts = screen
        .elements
        .iter()
        .filter(|e| e.role == Role::StaticText)
        .count();
    let remaining = screen.elements.len() - texts;
    if !fits(head_weight) {
        // Every candidate starts with the header, so none fits, and the search ends where
        // it always does then: every static text omitted, every other element cut.
        return Rows {
            header,
            rows: Vec::new(),
            footer: footer(screen, texts, remaining),
        };
    }

    // The full text, then label caps, as long as everything fits.
    let plain = footer(screen, 0, 0);
    let fixed = head_weight + weigh(&plain);
    let (last_cap, caps) = LABEL_CAPS
        .split_last()
        .map_or((None, &[][..]), |(l, c)| (Some(*l), c));
    for cap in std::iter::once(None).chain(caps.iter().copied().map(Some)) {
        if let Some(rows) = lines_within(screen, fixed, cap, &wider, fits) {
            return Rows {
                header,
                rows,
                footer: plain,
            };
        }
    }
    let lines: Vec<(u32, String)> = screen
        .elements
        .iter()
        .map(|e| (e.index, line_of(screen, e, last_cap)))
        .collect();
    let weights: Vec<usize> = lines
        .iter()
        .zip(&screen.elements)
        .map(|((_, l), e)| weigh(l) + weight::DIGIT + wider(e))
        .collect();
    let line_weight = |i: usize| weights.get(i).copied().unwrap_or(0);
    let all: usize = weights.iter().sum();
    if fits(fixed + all) {
        return Rows {
            header,
            rows: lines,
            footer: plain,
        };
    }

    // Omit static texts, farthest from a control first: the fewest that fit.
    let order = static_text_omission_order(screen);
    // Weight of the lines left once the first k texts of `order` are omitted, by k.
    let mut left_after = Vec::with_capacity(order.len() + 1);
    let mut left = all;
    left_after.push(left);
    for &i in &order {
        left -= line_weight(i);
        left_after.push(left);
    }
    let omitted_fits = |k: usize| {
        let lines = left_after.get(k).copied().unwrap_or(0);
        fits(head_weight + lines + weigh(&footer(screen, k, 0)))
    };
    let mut omitted = vec![false; screen.elements.len()];
    let omit = |omitted: &mut Vec<bool>, k: usize| {
        for &i in order.get(..k).unwrap_or(&order) {
            if let Some(slot) = omitted.get_mut(i) {
                *slot = true;
            }
        }
    };
    // The first `most` lines that are not omitted.
    let shown = |lines: Vec<(u32, String)>, omitted: &[bool], most: usize| {
        lines
            .into_iter()
            .zip(omitted)
            .filter(|(_, o)| !**o)
            .map(|(l, _)| l)
            .take(most)
            .collect()
    };
    if let Some(k) = smallest_fitting(order.len(), omitted_fits) {
        omit(&mut omitted, k);
        return Rows {
            header,
            rows: shown(lines, &omitted, usize::MAX),
            footer: footer(screen, k, 0),
        };
    }

    // Every static text omitted: cut the fewest elements from the bottom that fit.
    omit(&mut omitted, order.len());
    // Weight of the first j shown lines, by j.
    let mut shown_upto = vec![0usize];
    let mut sum = 0usize;
    for (i, o) in omitted.iter().enumerate() {
        if !o {
            sum += line_weight(i);
            shown_upto.push(sum);
        }
    }
    let left = shown_upto.len() - 1;
    let kept = |cut: usize| left.saturating_sub(cut);
    let cut_fits = |cut: usize| {
        let lines = shown_upto.get(kept(cut)).copied().unwrap_or(0);
        fits(head_weight + lines + weigh(&footer(screen, order.len(), left - kept(cut))))
    };
    let cut = smallest_fitting(remaining, cut_fits).unwrap_or(remaining);
    Rows {
        header,
        rows: shown(lines, &omitted, kept(cut)),
        footer: footer(screen, order.len(), left - kept(cut)),
    }
}

/// The rendering as it was before candidates were measured instead of built: the
/// reference the differential test below holds [`render`] to.
#[cfg(test)]
mod reference {
    use super::*;

    /// How much of the screen to show.
    struct Plan<'a> {
        /// Label/value character cap.
        cap: Option<usize>,
        /// Static texts to omit, in omission order (positions in `elements`).
        omitted_texts: &'a [usize],
        /// Number of bottom elements to cut after omitting texts.
        cut: usize,
    }

    fn build(screen: &CompactScreen, plan: &Plan<'_>) -> String {
        let mut omitted = vec![false; screen.elements.len()];
        for &i in plan.omitted_texts {
            if let Some(slot) = omitted.get_mut(i) {
                *slot = true;
            }
        }
        let shown: Vec<&Element> = screen
            .elements
            .iter()
            .zip(&omitted)
            .filter(|(_, o)| !**o)
            .map(|(e, _)| e)
            .collect();
        let keep = shown.len().saturating_sub(plan.cut);
        let mut out = header(screen);
        for e in shown.iter().take(keep) {
            out.push('\n');
            out.push_str(&line_of(screen, e, plan.cap));
        }
        if !plan.omitted_texts.is_empty() {
            out.push_str(&format!(
                "\n… {} static texts omitted",
                plan.omitted_texts.len()
            ));
        }
        let cut = shown.len() - keep;
        if cut > 0 {
            out.push_str(&format!("\n… {cut} more elements below; scroll down"));
        } else if screen.cues.more_below {
            out.push('\n');
            out.push_str(MORE_BELOW);
        }
        out
    }

    pub(super) fn render(screen: &CompactScreen, budget_tokens: u32) -> String {
        let fits = |s: &str| estimate_tokens(s) <= budget_tokens;
        let none: [usize; 0] = [];

        let full = build(
            screen,
            &Plan {
                cap: None,
                omitted_texts: &none,
                cut: 0,
            },
        );
        if fits(&full) {
            return full;
        }
        for cap in LABEL_CAPS {
            let s = build(
                screen,
                &Plan {
                    cap: Some(cap),
                    omitted_texts: &none,
                    cut: 0,
                },
            );
            if fits(&s) {
                return s;
            }
        }

        let cap = LABEL_CAPS.last().copied();
        let order = static_text_omission_order(screen);
        let with_omitted = |k: usize, cut: usize| {
            build(
                screen,
                &Plan {
                    cap,
                    omitted_texts: order.get(..k).unwrap_or(&order),
                    cut,
                },
            )
        };
        if let Some(k) = smallest_fitting(order.len(), |k| fits(&with_omitted(k, 0))) {
            return with_omitted(k, 0);
        }
        let remaining = screen.elements.len() - order.len();
        let cut = smallest_fitting(remaining, |c| fits(&with_omitted(order.len(), c)))
            .unwrap_or(remaining);
        with_omitted(order.len(), cut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_proto::fixtures::random::{random_compact_screen, Rng};

    /// Differential test: [`render`] gives exactly the reference's text on thousands of
    /// random screens, at every budget from 0 past the full text's size on small screens
    /// and at random budgets (with 0, 1, 2, 3 and the full size) on larger ones.
    /// `RENDER_SCREENS=<n>` and `RENDER_BUDGETS=<n>` (the largest full size whose every
    /// budget is tried, and the number of random ones) change the defaults of 1,000 and 40
    /// (about 25 s in a debug build); 3,000 and 400 were run once (about 5 minutes).
    #[test]
    fn render_matches_the_reference_at_every_budget() {
        let var = |name: &str, default: u64| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        let screens = var("RENDER_SCREENS", 1_000);
        let every = u32::try_from(var("RENDER_BUDGETS", 40)).unwrap_or(u32::MAX);
        let mut compared = 0u64;
        for seed in 0..screens {
            let screen = random_compact_screen(seed);
            let full = estimate_tokens(&reference::render(&screen, u32::MAX));
            let mut budgets: Vec<u32> = if full <= every {
                (0..=full + 2).collect()
            } else {
                let mut r = Rng::new(seed);
                (0..every)
                    .map(|_| u32::try_from(r.below(u64::from(full) + 3)).unwrap_or(0))
                    .collect()
            };
            budgets.extend([0, 1, 2, 3, full.saturating_sub(1), full, u32::MAX]);
            for b in budgets {
                assert_eq!(
                    render(&screen, b),
                    reference::render(&screen, b),
                    "seed {seed}, budget {b}"
                );
                compared += 1;
            }
        }
        assert!(compared > screens * 10, "{compared}");
    }
}
