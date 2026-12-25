//! Typed-text verification: did what the agent typed arrive in the field, and what is to be
//! done when it did not?
//!
//! Synthesized text entry can drop (or occasionally double) characters and report success
//! after the first few, so after a `type` the session reads the target field's value on the
//! next observation and compares it with [`check_typed`]. The comparison is deliberately
//! forgiving about what the keyboard and the field legitimately change and strict about lost
//! characters:
//!
//! - **Prior text.** Typing appends at the caret, so a field that held `prior` should hold
//!   `prior + typed`. The text after an unchanged prior is compared; failing that, the
//!   typed text counts when the field is exactly the prior text with the typed text
//!   inserted somewhere (the caret was elsewhere, see [`arrived_inside`]); a field that now
//!   holds exactly the typed text counts too (some fields select their content on focus, so
//!   typing replaces it).
//! - **Case.** Auto-capitalisation changes case, so comparison ignores case
//!   (`char::to_lowercase`, which also covers non-ASCII letters).
//! - **Whitespace.** A trailing space or newline may be added (auto-correction accepts a
//!   word with a space); leading and trailing whitespace is ignored, a run of whitespace
//!   counts as one space, and non-breaking spaces count as spaces.
//! - **Smart punctuation.** Curly quotes count as straight quotes, `…` as `...`, an em dash
//!   as `--` and an en dash as `-`.
//! - **A field's own formatting.** Numbers, codes, dates and amounts are written the way the
//!   field likes it: `5551234567` as `(555) 123-4567`, `1200` as `1,200`, `25` as `$25.00`
//!   ([`same_when_formatted`]). Another amount or another date is no formatting.
//! - **Dots.** A field that hides its text shows one dot per character: as many as were typed
//!   is all that can be checked. Another number of dots says nothing.
//! - **Placeholders.** Some runners report an empty field's placeholder as its value; a
//!   value equal to the placeholder is read as empty.
//! - **Long texts.** iOS gives back only the beginning of a long value ([`READ_UNITS`]): a
//!   reading that ends there has to be the beginning of what the field should hold.
//! - **Unknown values.** A field that reports no value at all after typing cannot be
//!   checked ([`TypedVerdict::Unverifiable`]): retyping on a guess could double the text.
//!   Secure fields never expose their value, so the session never checks them (and never
//!   types into them: those are handed to the owner).
//!
//! Auto-correction that rewrites a word ("teh" to "the") is reported as a mismatch.
//!
//! What to do about a mismatch is [`repair`]'s: text that stopped half-way is typed on from
//! there, and only text whose end is wrong is deleted, back to where it is still right. What
//! the field held before is never touched.

/// The longest value iOS gives back, in UTF-16 units; the rest of a longer one is missing
/// without a sign (measured by others on a phone: `docs/research/iphone/xcuitest-speed.md`).
const READ_UNITS: usize = 512;

/// Whether `value` may be only the beginning of what the field holds. One unit less than the
/// limit counts too: half an emoji is left out.
pub(crate) fn may_go_on(value: &str) -> bool {
    (READ_UNITS - 1..=READ_UNITS).contains(&value.encode_utf16().count())
}

/// Whether `text` begins with `read`, a reading of a field that ends at the limit.
pub(crate) fn begins_like(text: &str, read: &str) -> bool {
    norm(text).starts_with(norm(read).trim_end_matches('\u{FFFD}'))
}

/// How a field's content differs from what was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MismatchKind {
    /// Nothing of the typed text arrived.
    Missing,
    /// A beginning of the typed text arrived: the end was lost or the field has a length
    /// limit.
    Truncated,
    /// Some characters are missing from the middle.
    Dropped,
    /// Extra characters appeared (for example doubled keystrokes).
    Extra,
    /// The text differs in some other way (auto-correction, a different field).
    Different,
}

impl MismatchKind {
    /// A few words for the model.
    pub fn describe(self) -> &'static str {
        match self {
            MismatchKind::Missing => "nothing arrived",
            MismatchKind::Truncated => "the end is missing (or the field limits its length)",
            MismatchKind::Dropped => "characters were dropped",
            MismatchKind::Extra => "extra characters appeared",
            MismatchKind::Different => "the text differs",
        }
    }
}

/// The result of [`check_typed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedVerdict {
    /// The field holds the typed text.
    Match,
    /// The field does not hold the typed text.
    Mismatch {
        /// How it differs.
        kind: MismatchKind,
        /// The part of the field compared with the typed text (after the prior text, when
        /// that was unchanged), as the field shows it.
        found: String,
    },
    /// The field reports no value (or only dots, and not as many as were typed), or what was
    /// typed is behind the part of it that can be read, so nothing can be said.
    Unverifiable,
}

/// Compares the typed text with the field's value after typing.
///
/// `before` and `after` are the field's reported values before and after typing,
/// `placeholder` its placeholder (a value equal to it reads as empty). See the module docs
/// for the rules.
pub fn check_typed(
    typed: &str,
    before: Option<&str>,
    after: Option<&str>,
    placeholder: Option<&str>,
) -> TypedVerdict {
    let Some(after) = after else {
        return TypedVerdict::Unverifiable;
    };
    let want = norm(typed);
    if want.is_empty() {
        return TypedVerdict::Match;
    }
    let after_raw = effective(after, placeholder);
    let prior_raw = before.map_or("", |b| effective(b, placeholder));
    let cur = norm(after_raw);
    let prior = norm(prior_raw);
    if cur == want || same_when_formatted(typed, after_raw) {
        return TypedVerdict::Match;
    }
    if may_go_on(after_raw) {
        if cur == prior {
            return TypedVerdict::Unverifiable;
        }
        if begins_like(&format!("{prior_raw}{typed}"), after_raw) {
            return TypedVerdict::Match;
        }
    }
    let (got, got_raw) = match cur.strip_prefix(prior.as_str()) {
        Some(rest) if !prior.is_empty() => {
            let raw = tail_raw(after_raw, prior_raw);
            if rest.trim() == want || same_when_formatted(typed, &raw) {
                return TypedVerdict::Match;
            }
            (rest.trim().to_owned(), raw)
        }
        _ => (cur.clone(), after_raw.trim().to_owned()),
    };
    // The whole field is one number or code, what it held before included.
    let one_code = || {
        is_code(prior_raw)
            && is_code(typed)
            && same_when_formatted(&format!("{prior_raw}{typed}"), after_raw)
    };
    if inserted(&cur, &want, &prior).is_some() || one_code() {
        return TypedVerdict::Match;
    }
    match as_dots(typed, after_raw).or_else(|| as_dots(typed, &got_raw)) {
        Some(true) => return TypedVerdict::Match,
        Some(false) => return TypedVerdict::Unverifiable,
        None => {}
    }
    TypedVerdict::Mismatch {
        kind: classify(&want, &got),
        found: got_raw,
    }
}

/// Whether the typed text arrived in the middle of (or before) what the field held, instead
/// of behind it: complete, but not where a person would have written it.
pub fn arrived_inside(
    typed: &str,
    before: Option<&str>,
    after: Option<&str>,
    placeholder: Option<&str>,
) -> bool {
    let (Some(before), Some(after)) = (before, after) else {
        return false;
    };
    let (want, prior) = (norm(typed), norm(effective(before, placeholder)));
    let cur = norm(effective(after, placeholder));
    if want.is_empty() || prior.is_empty() || cur == want {
        return false;
    }
    let appended = cur
        .strip_prefix(prior.as_str())
        .is_some_and(|rest| rest.trim() == want);
    !appended && inserted(&cur, &want, &prior) == Some(false)
}

// ---- What to do about a mismatch -----------------------------------------------------------

/// What makes a field that shows the wrong text show the right one (see [`repair`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repair {
    /// What is there is right as far as it goes: type this, the rest.
    TypeRest(String),
    /// The end is wrong: press Delete this often, and once the field shows exactly `keeps`,
    /// type `rest`.
    Redo {
        /// Delete presses.
        deletes: usize,
        /// The whole field after them.
        keeps: String,
        /// What is typed then.
        rest: String,
    },
}

/// How to get from `after`, what the field shows, to `before` followed by `typed`.
///
/// `None` when that is not certain: the text the field held before is not intact, or the
/// characters that would have to go are not each removed by one Delete (a composed emoji, a
/// combining mark), or there are more than `max` of them, or the field writes numbers its own
/// way. Nothing is deleted then.
pub fn repair(
    typed: &str,
    before: Option<&str>,
    after: &str,
    placeholder: Option<&str>,
    max: usize,
) -> Option<Repair> {
    let after = effective(after, placeholder);
    let prior = before.map_or("", |b| effective(b, placeholder));
    let mut arrived = after.strip_prefix(prior)?;
    // Whitespace before the typed text that was not typed belongs to what was there: a
    // source that trims values did not show it.
    if !typed.starts_with(char::is_whitespace) {
        arrived = arrived.trim_start();
    }
    let (same, typed_chars) = common_start(arrived, typed);
    let total = arrived.chars().count();
    if same == total {
        let rest: String = typed.chars().skip(typed_chars).collect();
        return (!rest.is_empty()).then_some(Repair::TypeRest(rest));
    }
    if is_code(typed) {
        // Its separators may be the field's own, so nothing can be counted: only what is
        // missing at the end is typed.
        return missing_end(typed, arrived).map(Repair::TypeRest);
    }
    let wrong: Vec<char> = arrived.chars().skip(same).collect();
    // All of it is there, and the keyboard put a space behind it.
    if typed_chars == typed.chars().count() && wrong.iter().all(|c| c.is_whitespace()) {
        return None;
    }
    if wrong.len() > max || !wrong.iter().all(|c| one_delete(*c)) {
        return None;
    }
    let keep = after.chars().count().saturating_sub(wrong.len());
    Some(Repair::Redo {
        deletes: wrong.len(),
        keeps: after.chars().take(keep).collect(),
        rest: typed.chars().skip(typed_chars).collect(),
    })
}

/// How many characters of `shown` and of `typed` agree from the start (case, smart
/// punctuation and the kind of space aside), counted in each of the two.
fn common_start(shown: &str, typed: &str) -> (usize, usize) {
    let (a, b) = (folded(shown), folded(typed));
    let same = a.iter().zip(&b).take_while(|(x, y)| x.0 == y.0).count();
    // Only up to where a character ends in both: "…" is three characters in the other.
    let ends = |f: &[(char, usize)], n: usize| -> Option<usize> {
        match (n.checked_sub(1).and_then(|i| f.get(i)), f.get(n)) {
            (None, _) => Some(0),
            (Some(last), next) if next.is_none_or(|n| n.1 != last.1) => Some(last.1 + 1),
            _ => None,
        }
    };
    (0..=same)
        .rev()
        .find_map(|n| Some((ends(&a, n)?, ends(&b, n)?)))
        .unwrap_or((0, 0))
}

/// The folded characters of `s`, each with the position of the character it came from.
fn folded(s: &str) -> Vec<(char, usize)> {
    let mut out = Vec::with_capacity(s.len());
    let mut one = String::new();
    for (i, c) in s.chars().enumerate() {
        one.clear();
        fold(c, &mut one);
        out.extend(one.chars().map(|f| (f, i)));
    }
    out
}

/// Whether one press of Delete removes exactly this character, whatever stands before it. A
/// list of what is sure: iOS deletes a whole composed character at once (an emoji with a skin
/// tone, a flag, a letter with a combining mark), and which those are is Unicode's to change.
fn one_delete(c: char) -> bool {
    matches!(c,
        ' '..='~' | '\n' | '\t'
        // Latin, Greek, Cyrillic and Armenian letters, without the combining marks between.
        | '\u{00A0}'..='\u{02AF}' | '\u{0370}'..='\u{0482}' | '\u{048A}'..='\u{058A}'
        // Punctuation, currency signs.
        | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{205E}' | '\u{20A0}'..='\u{20CF}'
        // Kana, Chinese characters, whole Hangul syllables.
        | '\u{3000}'..='\u{3029}' | '\u{3030}'..='\u{3096}' | '\u{309B}'..='\u{30FF}'
        | '\u{4E00}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7A3}'
        // Pictures, without the skin tones.
        | '\u{1F300}'..='\u{1F3FA}' | '\u{1F400}'..='\u{1FAFF}'
    )
}

// ---- A field's own formatting --------------------------------------------------------------

/// Whether `shown` is `typed` as a field that formats numbers, codes, dates and amounts writes
/// it. Only for text that is such a thing ([`is_code`]); every letter and digit typed must be
/// there, in order, and nothing else but:
///
/// - separators, brackets, a plus, currency signs (`4242 4242 4242 4242`, `12/27`), or fewer
///   of them than were typed;
/// - the unit the field works in, before or behind (`25 USD`);
/// - zeros behind the decimal sign (`25` as `25.00`). A decimal sign anywhere else is another
///   amount: `1250` and `12.50` are different both ways, and so is a lost minus;
/// - in a date or time, leading zeros and the century (`1/5/26` as `01/05/2026`). Its parts
///   must be the same ones in the same order: `1.12.2026` is not `11.22.026`, and `7:30` shown
///   as `730` rather lost a key (a short number with a dash, `555-1234`, may lose that);
/// - in a phone number, the country's code in place of a leading 0 or 00, and the other way.
pub fn same_when_formatted(typed: &str, shown: &str) -> bool {
    if negative(typed) != negative(shown) {
        return false;
    }
    if !is_code(typed) {
        return with_separators(typed, shown);
    }
    // Several numbers, one of them with a sign that carries its meaning ("10,25 7:30"): each
    // for itself. (The spaces in a phone or card number are only its writing.)
    let words = |s| str::split_whitespace(s).collect::<Vec<_>>();
    let (each, all) = (words(typed), words(shown));
    let delicate = |w: &&str| decimals(w).is_some() || w.contains([':', '/']);
    if each.len() > 1 && each.iter().any(delicate) {
        return each.len() == all.len()
            && (each.iter().zip(&all)).all(|(t, s)| t == s || same_when_formatted(t, s));
    }
    let shown = without_unit(typed, shown);
    let (t, s) = (significant(typed), significant(shown));
    if s.is_empty() {
        return false;
    }
    if decimals(typed).is_some() || decimals(shown).is_some() {
        return amount(typed, t) == amount(shown, s);
    }
    if t == s {
        let (a, b) = (groups(typed), groups(shown));
        let bare = b.len() == 1 && !typed.contains([':', '/', '.']);
        return !is_date_like(&a) || bare || same_groups(&a, &b);
    }
    (is_date_like(&groups(typed)) && same_groups(&groups(typed), &groups(shown)))
        || same_phone(typed, &t, shown, &s)
}

/// Whether `text` is a number, a code, a date or an amount: every word of it is mostly digits
/// (or only separators), so a field may write it its own way. Not "flat 3", nor "covid-19",
/// whose dash belongs to it.
fn is_code(text: &str) -> bool {
    let count = |w: &str, of: fn(&char) -> bool| w.chars().filter(of).count();
    let code = |w: &str| {
        let digits = count(w, char::is_ascii_digit);
        digits > 0 && count(w, |c| c.is_alphabetic()) <= digits
    };
    text.split_whitespace().any(code)
        && text
            .split_whitespace()
            .all(|w| code(w) || w.chars().all(is_separator))
}

/// Whether `shown` is `typed` with separators put between, and nothing else, for a code that is
/// more letters than digits (`ab12cd` as `AB-12-CD`). None that was typed may be missing: in
/// "covid-19" it belongs to the word.
fn with_separators(typed: &str, shown: &str) -> bool {
    let digit = |w: &str| w.chars().any(|c| c.is_ascii_digit());
    if typed.is_empty() || !typed.split_whitespace().all(digit) {
        return false;
    }
    let mut left = typed.chars().flat_map(char::to_lowercase).peekable();
    shown
        .chars()
        .flat_map(char::to_lowercase)
        .all(|c| left.next_if_eq(&c).is_some() || is_separator(c))
        && left.peek().is_none()
}

/// Characters a field adds or leaves out when it writes a number or a code its own way.
/// Phone numbers come wrapped in invisible direction marks.
fn is_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(c,
            '-' | '/' | '.' | ',' | '(' | ')' | '[' | ']' | '+' | ':' | '\'' | '%' | '#' | '_'
            | '|' | '$' | '\u{A2}'..='\u{A5}' | '\u{B7}' | '\u{200B}'..='\u{200F}'
            | '\u{2010}'..='\u{2015}' | '\u{2019}' | '\u{202A}'..='\u{202E}' | '\u{2060}'
            | '\u{2066}'..='\u{2069}' | '\u{20A0}'..='\u{20CF}' | '\u{2212}')
}

/// The letters and digits (and anything else that is no separator), in lower case.
fn significant(s: &str) -> String {
    s.chars()
        .filter(|c| !is_separator(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// A minus before the number: "-25", "- $25".
fn negative(s: &str) -> bool {
    let minus = |c: char| matches!(c, '-' | '\u{2212}');
    let sign = |c: char| minus(c) || c.is_whitespace() || is_currency(c);
    let head: String = s.chars().take_while(|c| sign(*c)).collect();
    head.chars().any(minus)
}

fn is_currency(c: char) -> bool {
    matches!(c, '$' | '\u{A2}'..='\u{A5}' | '\u{20A0}'..='\u{20CF}')
}

/// `shown` without a unit the field put before or behind a plain number (`CHF 25.00`,
/// `25 kg`): one short run of letters that `typed` has none of.
fn without_unit<'a>(typed: &str, shown: &'a str) -> &'a str {
    const LONGEST_UNIT: usize = 4;
    if typed.chars().any(char::is_alphabetic) {
        return shown;
    }
    let shown = shown.trim();
    let is_unit = |u: &str| (1..=LONGEST_UNIT).contains(&u.chars().count());
    let body = shown.trim_start_matches(char::is_alphabetic);
    if is_unit(&shown[..shown.len() - body.len()]) {
        return body;
    }
    let body = shown.trim_end_matches(char::is_alphabetic);
    if is_unit(&shown[body.len()..]) {
        return body;
    }
    shown
}

/// How many digits follow the decimal sign, when `s` has one: the last dot or comma, the only
/// one of its kind, with one or two digits behind it and no letter or digit after those.
fn decimals(s: &str) -> Option<usize> {
    let sign = s.chars().rev().find(|c| matches!(c, '.' | ','))?;
    if s.chars().filter(|c| *c == sign).count() != 1 {
        return None;
    }
    let (_, tail) = s.rsplit_once(sign)?;
    let digits = tail.chars().take_while(char::is_ascii_digit).count();
    let only = tail.chars().skip(digits).all(is_separator);
    ((1..=2).contains(&digits) && only).then_some(digits)
}

/// `s`, whose significant characters are `digits`, as an amount: before and behind the
/// decimal sign, without zeros that change nothing.
fn amount(s: &str, digits: String) -> (String, String) {
    let behind = decimals(s).unwrap_or(0);
    let at = digits.len().saturating_sub(behind);
    let (whole, part) = digits.split_at_checked(at).unwrap_or((&digits, ""));
    let whole = whole.trim_start_matches('0');
    (whole.to_owned(), part.trim_end_matches('0').to_owned())
}

/// The runs of digits in `s` (letters end one too).
fn groups(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|g| !g.is_empty())
        .collect()
}

/// Two or three short numbers, as in a date or a time: their borders carry the meaning.
fn is_date_like(g: &[&str]) -> bool {
    (2..=3).contains(&g.len())
        && g.iter().all(|n| n.len() <= 4)
        && g.iter().map(|n| n.len()).sum::<usize>() <= 8
}

/// The same numbers in the same order, leading zeros aside; the last one may be a year with
/// and without its century.
fn same_groups(a: &[&str], b: &[&str]) -> bool {
    let plain = |n: &str| n.trim_start_matches('0').to_owned();
    // Not 2020 and 20: that may as well be a year that was cut off.
    let year = |long: &str, short: &str| {
        long.len() == 4
            && short.len() == 2
            && short != "20"
            && long.starts_with("20")
            && long.ends_with(short)
    };
    a.len() == b.len()
        && a.iter().zip(b).enumerate().all(|(i, (x, y))| {
            plain(x) == plain(y) || (i + 1 == a.len() && (year(x, y) || year(y, x)))
        })
}

/// Whether the digits `t` typed and `s` shown are one phone number, written with and without
/// the country's code.
fn same_phone(typed: &str, t: &str, shown: &str, s: &str) -> bool {
    /// Digits of the shortest number this is tried for: a year is no phone number.
    const SHORTEST: usize = 7;
    let digits = |x: &str| x.len() >= SHORTEST && x.bytes().all(|b| b.is_ascii_digit());
    if !digits(t) || !digits(s) {
        return false;
    }
    let plus = |x: &str| {
        x.trim_start_matches(|c: char| is_separator(c) && c != '+')
            .starts_with('+')
    };
    // `long` has a country's code of one to three digits before the national number, which
    // `short` writes with a leading 0 or without one.
    let codes = |long: &str, short: &str| {
        let national = short.strip_prefix('0').unwrap_or(short);
        national.len() + 1 >= SHORTEST
            && long
                .strip_suffix(national)
                .is_some_and(|code| (1..=3).contains(&code.len()) && !code.starts_with('0'))
    };
    match (plus(typed), plus(shown)) {
        (false, true) => t.strip_prefix("00") == Some(s) || codes(s, t),
        (true, false) => s.strip_prefix("00") == Some(t) || codes(t, s),
        _ => false,
    }
}

/// The end of a number or code that is missing: `shown` holds its first letters and digits in
/// the field's own writing.
fn missing_end(typed: &str, shown: &str) -> Option<String> {
    let there = significant(shown);
    if there.is_empty() || !significant(typed).starts_with(&there) {
        return None;
    }
    let mut left = there.chars().count();
    let mut rest = typed.chars();
    while left > 0 {
        if !is_separator(rest.next()?) {
            left -= 1;
        }
    }
    let rest = rest.as_str();
    (!significant(rest).is_empty()).then(|| rest.to_owned())
}

/// For a field that hides its text: whether it shows one dot (or the character itself, as iOS
/// does for the last one) for every character typed. `None` when there is no dot, or a
/// character that was not typed.
fn as_dots(typed: &str, shown: &str) -> Option<bool> {
    let dot = |c: char| matches!(c, '\u{2022}' | '\u{25CF}' | '\u{2219}' | '\u{26AB}' | '*');
    if !shown.chars().any(dot) || typed.chars().any(dot) {
        return None;
    }
    let fits = |t: Vec<char>, s: Vec<char>| {
        t.len() == s.len()
            && t.iter()
                .zip(&s)
                .all(|(t, s)| dot(*s) || t.to_lowercase().eq(s.to_lowercase()))
    };
    let all = |s: &str| s.trim().chars().collect::<Vec<_>>();
    let bare = |s: &str| s.chars().filter(|c| !is_separator(*c)).collect::<Vec<_>>();
    if fits(all(typed), all(shown)) || fits(bare(typed), bare(shown)) {
        return Some(true);
    }
    shown
        .chars()
        .all(|c| dot(c) || is_separator(c))
        .then_some(false)
}

// ---- Comparing -----------------------------------------------------------------------------

/// `value`, or empty when it is the placeholder.
fn effective<'a>(value: &'a str, placeholder: Option<&str>) -> &'a str {
    match placeholder {
        Some(p) if !p.is_empty() && value == p => "",
        _ => value,
    }
}

/// The raw text after `prior_raw` in `after_raw`, trimmed (falls back to all of it).
fn tail_raw(after_raw: &str, prior_raw: &str) -> String {
    after_raw
        .strip_prefix(prior_raw)
        .unwrap_or(after_raw)
        .trim()
        .to_owned()
}

/// `c` in lower case, smart punctuation as typed on a plain keyboard, any whitespace a space.
fn fold(c: char, out: &mut String) {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{2032}' => out.push('\''),
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => out.push('"'),
        '\u{2026}' => out.push_str("..."),
        '\u{2014}' => out.push_str("--"),
        '\u{2013}' => out.push('-'),
        c if c.is_whitespace() => out.push(' '),
        c => out.extend(c.to_lowercase()),
    }
}

/// Folded ([`fold`]), with whitespace runs as one space and none at the ends.
fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        fold(c, &mut out);
    }
    collapse(&out)
}

/// Whether `cur` is `prior` with `want` inserted at some position (whitespace runs around
/// the insertion are not significant): `Some(true)` when it can be read as appended,
/// `Some(false)` when text of `prior` follows it.
fn inserted(cur: &str, want: &str, prior: &str) -> Option<bool> {
    cur.match_indices(want)
        .filter_map(|(i, m)| {
            let (head, rest) = cur.split_at(i);
            let tail = rest.get(m.len()..).unwrap_or("");
            (collapse(&format!("{head}{tail}")) == prior).then(|| tail.trim().is_empty())
        })
        .max()
}

/// Whitespace runs as one space, trimmed.
fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `small` is a subsequence of `big` (by chars).
fn subsequence(small: &str, big: &str) -> bool {
    let mut it = big.chars();
    small.chars().all(|c| it.any(|b| b == c))
}

fn classify(want: &str, got: &str) -> MismatchKind {
    if got.is_empty() {
        MismatchKind::Missing
    } else if want.starts_with(got) || missing_end(want, got).is_some_and(|_| is_code(want)) {
        MismatchKind::Truncated
    } else if got.chars().count() < want.chars().count() && subsequence(got, want) {
        MismatchKind::Dropped
    } else if got.chars().count() > want.chars().count() && subsequence(want, got) {
        MismatchKind::Extra
    } else {
        MismatchKind::Different
    }
}
