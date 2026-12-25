//! Review pass 41 (F2): where in a text the words stand that give it a category, so that a
//! question without room for the whole text keeps them. The tables (English and
//! [`crate::lang`]'s) and both readings (the words, the look-alike sets) are the gate's own:
//! what is asked is what is shown.

use crate::phrases::{
    action_tables, any_tokens, match_label, match_label_read, match_tokens, match_whole,
    Categories, LabelRisk, Phrase, ACTION_PHRASES, COMPOSE_FIELD_PHRASES, CREDENTIAL_FIELD_PHRASES,
    PRICE_VERB_PHRASES, SETTINGS_ACTION_PHRASES, WHOLE_LABEL_PHRASES,
};
use crate::sets::{
    any_units, match_units, soft_boundaries, whole_units, with_units, Unit, MAX_SOFT_BOUNDARIES,
};
use crate::text::tokens;
use jarvis_proto::RiskCategory;

/// Whose text it is, which decides the tables the gate reads it with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Words<'a> {
    /// The label or value of a control that is pressed, in the app `app`.
    Control {
        /// The bundle id.
        app: &'a str,
    },
    /// The label or placeholder of a field that is typed into (with `submit`, and sent).
    Field {
        /// The bundle id.
        app: &'a str,
        /// Return is pressed after the typing.
        submit: bool,
    },
    /// The text of a control, a field or a key alike: every table reads it.
    Any {
        /// The bundle id.
        app: &'a str,
    },
    /// Text that is typed and sent with Return.
    Typed {
        /// The bundle id.
        app: &'a str,
    },
    /// An argument of a tool.
    Argument,
}

/// Where a piece of a text stands in it: a phrase may count only as all of a label
/// ([`WHOLE_LABEL_PHRASES`]), an entry of another language's table also only at its start or
/// at its end ([`crate::lang`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    /// It starts where the text does (or the second of two that are read as one).
    pub first: bool,
    /// It ends where the text does (or the first of two).
    pub last: bool,
}

impl Place {
    /// All of the text.
    pub(crate) const WHOLE: Place = Place {
        first: true,
        last: true,
    };
}

impl Words<'_> {
    /// Every category the words of `text` give.
    pub(crate) fn given(self, text: &str) -> Categories {
        self.said(text).all
    }

    /// What the words of `text` say: [`Words::given`], and whether one of a control's is a
    /// generic confirmation.
    fn said(self, text: &str) -> LabelRisk {
        self.said_by(text, &tokens(text))
    }

    /// [`Words::said`] when `text`'s [`tokens`] are at hand.
    pub(crate) fn said_by(self, text: &str, toks: &[String]) -> LabelRisk {
        self.read(text, toks, Place::WHOLE, true)
    }

    /// [`Words::said`] for the piece `place` of a text; without `settled` only by the words
    /// that give a category on any screen, not by the verbs of a control the rest of the
    /// screen gives their meaning (`Save` on an account screen, `Install` or `Book` beside a
    /// price).
    fn read(self, text: &str, toks: &[String], place: Place, settled: bool) -> LabelRisk {
        let mut said = match self {
            Words::Control { app } | Words::Any { app } => {
                let tables = action_tables(app);
                let mut said = match_tokens(toks, &tables);
                // (Apart from the others: a longer phrase of one table hides nothing in another.)
                let field: &[&[Phrase]] = match self {
                    Words::Any { .. } => &[CREDENTIAL_FIELD_PHRASES, COMPOSE_FIELD_PHRASES],
                    _ => &[],
                };
                // What counts as the whole label only (`Forgot password?`).
                let whole: &[&[Phrase]] = match place == Place::WHOLE {
                    true => &[WHOLE_LABEL_PHRASES],
                    false => &[],
                };
                for table in field {
                    said = said.with(match_tokens(toks, &[table]));
                }
                said = said.with(match_whole(toks, whole));
                let (mut settings, mut price) = (
                    settled && any_tokens(toks, SETTINGS_ACTION_PHRASES),
                    settled && any_tokens(toks, PRICE_VERB_PHRASES),
                );
                with_units(text, |u| {
                    if broken_up(u) {
                        // Not read by the sets, which then say yes to every question.
                        return;
                    }
                    said = said
                        .with(match_units(u, &tables, false))
                        .with(whole_units(u, whole))
                        .with(crate::lang::lookalikes(
                            text,
                            u,
                            false,
                            place == Place::WHOLE,
                        ));
                    for table in field {
                        said = said.with(match_units(u, &[table], false));
                    }
                    settings |= settled && any_units(u, SETTINGS_ACTION_PHRASES, false);
                    price |= settled && any_units(u, PRICE_VERB_PHRASES, false);
                });
                if settings {
                    said.all.insert(RiskCategory::AccountChange);
                }
                if price {
                    said.all.insert(RiskCategory::Purchase);
                }
                said
            }
            Words::Field { app, submit } => {
                let said = match_label_read(text, &[CREDENTIAL_FIELD_PHRASES]);
                if submit {
                    said.with(match_label_read(text, &action_tables(app)))
                        .with(match_label(text, &[COMPOSE_FIELD_PHRASES]))
                } else {
                    said
                }
            }
            Words::Typed { app } => match_label(text, &action_tables(app)),
            Words::Argument => match_label(text, &[ACTION_PHRASES]),
        }
        .with(crate::lang::said(self, text, toks, place, settled));
        // Given by no words: what the sets say of a text they do not read.
        said.all.remove(RiskCategory::Unverified);
        said.category = said.all.iter().next().unwrap_or_default();
        said
    }
}

/// Whether the sets do not read a text of these units ([`MAX_SOFT_BOUNDARIES`]).
fn broken_up(units: &[Unit]) -> bool {
    soft_boundaries(units) > MAX_SOFT_BOUNDARIES
}

/// A stretch of a text whose words give `category`: the characters `from..to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stretch {
    pub category: RiskCategory,
    pub from: usize,
    pub to: usize,
}

/// A text is searched in pieces of about this many characters that overlap by half, so that
/// the work grows with its length and not with its square: a phrase of the tables is at most
/// 29 characters long, and one spelled out with up to three characters between its letters
/// (`D . e . l . e . t . e`) still lies within half a piece. Words stretched further than that
/// are not found; a quote then names their category instead of showing them.
const PIECE: usize = 240;
/// How many words on each side of a stretch, at most [`AROUND_CHARS`] characters away, can
/// make it part of a longer, harmless phrase (`Don't Allow`, `Resend code`): as many as the
/// longest phrase has.
const AROUND: usize = 5;
const AROUND_CHARS: usize = 40;
/// A run of words longer than this is cut down to the characters that give the category (a
/// word glued into hundreds of others).
const MAX_WHOLE_WORDS: usize = 40;
/// How many characters around such a cut are read with it.
const CUT_CHECK: usize = 8;
/// How many words that only a cut made are passed over in one run ([`narrowed`]).
const MAX_PASSED: usize = 8;

/// The first stretch of `shown` that gives each category of `wanted`, riskiest first, and the
/// categories no stretch gives. `shown` is a cleaned text (single spaces), or two of them with
/// a space between, the first `label` characters long; `raw` the text it was cleaned from,
/// whose line breaks the gate reads both as a space and as nothing (`De\nlete`). `wanted`: the
/// categories the gate took from these words, or `None` for every one they give (a text the
/// gate reads by its words alone, or did not read).
///
/// Words that give a category on any screen are looked for first, and only then a verb the
/// rest of the screen gives it: `Install` beside no price is no reason to leave `Place order`
/// out of a purchase.
pub(crate) fn stretches(
    shown: &[char],
    label: usize,
    raw: &str,
    wanted: Option<Categories>,
    words: Words<'_>,
) -> (Vec<Stretch>, Categories) {
    let broken = raw.contains(is_line_break);
    let read = |settled: bool| {
        move |from: usize, to: usize| -> Categories {
            let text: String = shown.get(from..to).unwrap_or_default().iter().collect();
            let place = Place {
                first: from == 0 || from == label.saturating_add(1),
                last: to == shown.len() || to == label,
            };
            let given = |text: &str| words.read(text, &tokens(text), place, settled).all;
            if broken && text.contains(' ') {
                given(&text).with(given(&text.replace(' ', "\n")))
            } else {
                given(&text)
            }
        }
    };
    let (wanted, given) = match wanted {
        Some(w) => (w, w),
        None => {
            let given = words.given(raw);
            // The pieces of a long text, and of one the sets do not read as a whole, may give
            // more than the whole of it.
            let whole = shown.len() <= PIECE && !with_units(raw, broken_up);
            (if whole { given } else { Categories::every() }, given)
        }
    };
    let (mut out, mut left) = search(shown, wanted, read(false));
    if !left.is_empty() && matches!(words, Words::Control { .. }) {
        let (more, rest) = search(shown, left, read(true));
        out.extend(more);
        left = rest;
    }
    out.sort_by_key(|s| std::cmp::Reverse(crate::phrases::severity(s.category)));
    (out, left.only(given))
}

/// [`stretches`] by one reading: `given(from, to)` are the categories of `shown[from..to]`.
fn search(
    shown: &[char],
    wanted: Categories,
    given: impl Fn(usize, usize) -> Categories,
) -> (Vec<Stretch>, Categories) {
    let runs = word_ranges(shown);
    let at = |k: usize| runs.get(k).map_or(0, |r| r.0);
    let end = |k: usize| runs.get(k).map_or(shown.len(), |r| r.1);
    let readable = |from: usize, to: usize| {
        let piece = shown.get(from..to).unwrap_or_default();
        piece.len() <= MAX_SOFT_BOUNDARIES
            || !with_units(&piece.iter().collect::<String>(), broken_up)
    };
    let mut left = wanted;
    let mut out: Vec<Stretch> = Vec::new();
    let mut first = 0usize;
    while first < runs.len() && !left.is_empty() {
        let mut last = first;
        while last + 1 < runs.len() && end(last + 1) - at(first) <= PIECE {
            last += 1;
        }
        // The sets read no piece that is broken up more than a label may be: it ends before
        // that (a word that is so by itself is read by its plain words).
        if !readable(at(first), end(last)) {
            last = turning_point(last, first, |k| readable(at(first), end(k)));
        }
        let here = given(at(first), end(last)).only(left);
        for j in first..=last {
            if here.only(left).is_empty() {
                break;
            }
            for c in given(at(first), end(j)).only(here).only(left).iter() {
                // The shortest run of words that ends here and gives it.
                let mut i = j;
                while i > first && !given(at(i), end(j)).has(c) {
                    i -= 1;
                }
                if !stands_alone(&runs, i, j, |a, b| given(a, b).has(c)) {
                    continue;
                }
                let (from, to) = narrowed((at(i), end(j)), |a, b| given(a, b).has(c));
                out.push(Stretch {
                    category: c,
                    from,
                    to,
                });
                left.remove(c);
            }
        }
        // The next piece starts at the middle of this one, or at the word after it.
        let half = at(first).midpoint(end(last));
        let next = (first + 1..=last).find(|&k| at(k) >= half);
        first = next.unwrap_or(last + 1);
    }
    (out, left)
}

/// Between `no`, where `holds` does not hold, and `yes`, where it does: a place where it
/// starts to, found by halving (a label is read a few times, not once per character).
fn turning_point(mut no: usize, mut yes: usize, holds: impl Fn(usize) -> bool) -> usize {
    while no.abs_diff(yes) > 1 {
        let middle = no.midpoint(yes);
        if holds(middle) {
            yes = middle;
        } else {
            no = middle;
        }
    }
    yes
}

/// Whether the words `i..=j` of `runs` give the category with the words around them too: no
/// longer phrase takes their meaning away (`Allow` in `Don't Allow`).
fn stands_alone(
    runs: &[(usize, usize)],
    i: usize,
    j: usize,
    gives: impl Fn(usize, usize) -> bool,
) -> bool {
    let (Some(&(from, _)), Some(&(_, to))) = (runs.get(i), runs.get(j)) else {
        return false;
    };
    let before = runs
        .iter()
        .take(i + 1)
        .skip(i.saturating_sub(AROUND))
        .filter(|r| from - r.0 <= AROUND_CHARS);
    before.clone().all(|a| {
        runs.iter()
            .skip(j)
            .take(AROUND + 1)
            .filter(|r| r.1 - to <= AROUND_CHARS)
            .all(|b| gives(a.0, b.1))
    })
}

/// `run`, or the first short part of it for which `gives` holds when it is longer than
/// [`MAX_WHOLE_WORDS`]: read in overlapping pieces too (`PIECE / 2`).
fn narrowed(run: (usize, usize), gives: impl Fn(usize, usize) -> bool) -> (usize, usize) {
    let (a, b) = run;
    if b.saturating_sub(a) <= MAX_WHOLE_WORDS {
        return run;
    }
    let mut from = a;
    // How often a word that only the cut made is passed over (`最近削除` of the harmless
    // `最近削除した項目`): a label full of them is not worth more reading.
    let mut passed = 0usize;
    loop {
        let to = from.saturating_add(PIECE / 2).min(b);
        if gives(from, to) {
            let end = turning_point(from, to, |e| gives(from, e));
            let start = turning_point(end, from, |s| gives(s, end));
            // Where the piece was cut is no boundary: the word has to stand there with what
            // is around it too.
            let around = (
                start.saturating_sub(CUT_CHECK).max(a),
                end.saturating_add(CUT_CHECK).min(b),
            );
            if gives(around.0, around.1) {
                return (start, end);
            }
            if passed < MAX_PASSED {
                passed += 1;
                from = start.saturating_add(1);
                continue;
            }
        }
        if to == b {
            return run;
        }
        from = from.saturating_add(PIECE / 4);
    }
}

/// The words of `chars` (between spaces) as ranges of it.
pub(crate) fn word_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, c) in chars.iter().enumerate() {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                out.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, chars.len()));
    }
    out
}

/// A line or paragraph break: inside a word the gate reads it both ways ([`crate::norm`]).
fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const APP: Words<'static> = Words::Control {
        app: "com.example.app",
    };

    /// The words found for each category of `text`, riskiest first.
    fn found(text: &str) -> Vec<(RiskCategory, String)> {
        let shown: Vec<char> = crate::evaluate::clean(text, usize::MAX).chars().collect();
        let (out, lost) = stretches(&shown, shown.len(), text, None, APP);
        assert!(lost.is_empty(), "{text:?}: {lost:?} not found");
        out.iter()
            .map(|s| {
                (
                    s.category,
                    shown.get(s.from..s.to).unwrap().iter().collect::<String>(),
                )
            })
            .collect()
    }

    #[test]
    fn the_words_of_every_category_are_found() {
        use RiskCategory::{AccountChange, Delete, Payment, SystemSetting};
        let long = "x".repeat(120);
        for (text, want) in [
            ("Delete".to_owned(), vec![(Delete, "Delete")]),
            (
                format!("Continue {long} and delete everything {long} now"),
                vec![(Delete, "delete")],
            ),
            (
                "Pay and delete everything".to_owned(),
                vec![(Payment, "Pay"), (Delete, "delete")],
            ),
            // By the look-alike sets, spelled out, over a line break.
            (format!("{long} DeIete it"), vec![(Delete, "DeIete")]),
            (
                format!("{long} D e l e t e it"),
                vec![(Delete, "D e l e t e")],
            ),
            (format!("{long} De\nlete it"), vec![(Delete, "De lete")]),
            // Glued into a long word: the characters that give it.
            (
                format!("{long}Delete{}", "X".repeat(120)),
                vec![(Delete, "Delete")],
            ),
            // A verb that buys only beside a price does not stand for the words that buy.
            (
                "Install now or place order".to_owned(),
                vec![
                    (RiskCategory::Purchase, "order"),
                    (SystemSetting, "Install now"),
                ],
            ),
            (
                "Install it".to_owned(),
                vec![(RiskCategory::Purchase, "Install")],
            ),
            // Not the word a longer harmless phrase holds, but the one that asks.
            (
                "Don't Allow. Sign out and allow".to_owned(),
                vec![(AccountChange, "Sign out"), (SystemSetting, "allow")],
            ),
        ] {
            let got = found(&text);
            for (c, words) in &want {
                assert!(
                    got.iter().any(|(g, w)| g == c && w == words),
                    "{text:?}: {got:?}, want {c:?} by {words:?}"
                );
            }
        }
    }
}
