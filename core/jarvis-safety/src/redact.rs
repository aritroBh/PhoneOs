//! Redaction of secrets before text reaches a prompt or a log.
//!
//! Detectors, all hand-written:
//!
//! * **Card numbers**: 13–19 digits, optionally grouped by one or two spaces (incl. NBSP,
//!   thin and figure spaces), dashes or dots, that pass the Luhn check. Inside a longer
//!   grouped run, any run of whole groups that qualifies.
//! * **IBANs**: country letters, check digits and body, validated with mod-97.
//! * **One-time codes**: a standalone 4–8 digit number (or `123 456`, `48 29 13`,
//!   `123-456`) in the same sentence as `code`, `OTP`, `verification`, `passcode`,
//!   `password`, `PIN`, `login`, `sign in`... (`zip code`, `tracking code` and similar do
//!   not count; numbers right after `Order`, `Flight`... and phone numbers are kept).
//! * **API keys and tokens**: well-known prefixes (`sk-`, `ghp_`, `xoxb-`, `AKIA`, `AIza`,
//!   JWTs...), base64 secrets with `/`/`+` (AWS), and long high-entropy strings.
//! * **Labelled secrets**: the value after `password:`, `token=`, `Bearer `,
//!   `aws_secret_access_key=`, and the token after `password is`, `CVV`, `PIN`... when it
//!   is not a plain word.
//! * **Seed phrases**: 12+ consecutive short lowercase words with few chat words among
//!   them (heuristic).
//!
//! Phone numbers, dates, times, prices and ordinary numbers are left alone. Invisible
//! characters are dropped first so they cannot split a secret.

use std::collections::HashMap;

use jarvis_proto::{CompactScreen, Element, RiskCategory, Role};

use crate::phrases::{match_label, CREDENTIAL_FIELD_PHRASES, HIDDEN_FIELD_PHRASES};
use crate::text::{fold_fullwidth, is_invisible};

/// Replacement for a card number.
pub const CARD_MASK: &str = "[redacted card]";
/// Replacement for a one-time code.
pub const CODE_MASK: &str = "[redacted number]";
/// Replacement for an API key or token.
pub const KEY_MASK: &str = "[redacted key]";
/// Replacement for a labelled secret, a seed phrase or a secure field's value.
pub const SECRET_MASK: &str = "[redacted secret]";
/// Replacement for a bank account number (IBAN).
pub const ACCOUNT_MASK: &str = "[redacted account]";

/// Every mask.
const MASKS: [&str; 5] = [CARD_MASK, CODE_MASK, KEY_MASK, SECRET_MASK, ACCOUNT_MASK];

/// The end of the mask that begins at `i`, if one does: also as a prompt shows it, with round
/// brackets (`sanitize_screen_text`).
fn mask_at(chars: &[char], i: usize) -> Option<usize> {
    let open = at(chars, i).filter(|c| matches!(c, '[' | '('))?;
    let inner = |m: &&str| {
        let m = m.trim_matches(['[', ']']);
        let end = i + 1 + m.chars().count();
        let same = chars
            .get(i + 1..end)
            .is_some_and(|c| m.chars().eq(c.iter().copied()));
        let close = if open == '[' { ']' } else { ')' };
        (same && at(chars, end) == Some(close)).then_some(end + 1)
    };
    MASKS.iter().find_map(inner)
}

/// Masks card numbers, one-time codes, API keys and labelled secrets in `text`.
///
/// The masks contain no digits or trigger words, so re-redacting never alters an existing
/// mask (it can, rarely, mask a code that has moved closer to its keyword).
pub fn redact(text: &str) -> String {
    let chars = visible_chars(text);
    masked(&chars, find_spans(&chars))
}

/// [`redact`] for a text whose lines are shown as one: what is a secret as it stands, where a
/// line break ends a sentence ("Your code is 482913\n120 seconds left"), or in the line it
/// becomes ("Your code is:\n482913", a card number over four lines). Both are found in the same
/// characters and masked once: masking first and joining then would leave three groups of that
/// card. The line breaks stay.
pub fn redact_lines(text: &str) -> String {
    let chars = visible_chars(text);
    let mut spans = find_spans(&chars);
    let breaks = [
        '\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}',
    ];
    if chars.iter().any(|c| breaks.contains(c)) {
        // The line, and where each of its characters stands in `chars`.
        let (mut line, mut places) = (Vec::new(), Vec::new());
        for (i, c) in chars.iter().enumerate() {
            let c = if c.is_whitespace() { ' ' } else { *c };
            if c != ' ' || line.last().is_some_and(|l| *l != ' ') {
                line.push(c);
                places.push(i);
            }
        }
        let joined = find_spans(&line).into_iter().filter_map(|(s, e, mask)| {
            let last = places.get(e.checked_sub(1)?)?;
            Some((*places.get(s)?, last + 1, mask))
        });
        spans.extend(joined);
        spans.sort_by_key(|&(s, e, _)| (s, std::cmp::Reverse(e)));
    }
    masked(&chars, spans)
}

/// `chars` with every one of `spans` (sorted by start) replaced by its mask.
fn masked(chars: &[char], spans: Vec<(usize, usize, &'static str)>) -> String {
    if spans.is_empty() {
        return chars.iter().collect();
    }
    let mut out = String::with_capacity(chars.len());
    let mut pos = 0usize;
    for (start, end, mask) in spans {
        if start < pos {
            // Overlaps the previous mask: swallow the tail too.
            pos = pos.max(end);
            continue;
        }
        out.extend(chars.get(pos..start).unwrap_or_default());
        out.push_str(mask);
        pos = end;
    }
    out.extend(chars.get(pos..).unwrap_or_default());
    out
}

/// True when `text` contains anything [`redact`] would mask, or is a single password-like
/// word (8+ characters mixing lowercase, uppercase, digits and symbols).
pub fn contains_secret(text: &str) -> bool {
    let chars = visible_chars(text);
    !find_spans(&chars).is_empty() || is_password_like(text)
}

/// Whether `el` is an entry field (a text input, or a picker, slider or other value
/// control) whose label or placeholder names a credential or a bank or card detail
/// (password, passcode, PIN, SSN, card number, CVV/CVC, security code, expiry,
/// recovery/seed phrase, one-time/verification code, IBAN, routing or account number...).
/// Its value is never shown: not in prompts ([`redact_element`]) and not in the owner's
/// summaries (listed by name, "(hidden)"). An identifier only counts where compaction used
/// it as the label.
pub fn credential_like_field(el: &Element) -> bool {
    let tables = [CREDENTIAL_FIELD_PHRASES, HIDDEN_FIELD_PHRASES];
    let named = |t: &str| {
        match_label(t, &tables).category != RiskCategory::None || crate::lang::names_secret(t)
    };
    entry_field(&el.role) && (named(&el.label) || el.placeholder.as_deref().is_some_and(named))
}

/// Whether something is entered into an element of `role`: a text input, or a picker, slider or
/// other value control.
fn entry_field(role: &Role) -> bool {
    role.is_text_input()
        || matches!(role, Role::Picker | Role::Slider)
        || matches!(role, Role::Other(n) if {
            let n = n.to_lowercase();
            ["stepper", "slider", "picker", "segmented", "field"]
                .iter()
                .any(|k| n.contains(k))
        })
}

/// A copy of `el` safe for prompts and logs: secure fields lose their value, a field
/// named as a credential or bank/card detail ("Verification code", "CVV", "IBAN"; see
/// [`credential_like_field`]) has its value masked, and label, value and placeholder are
/// passed through [`redact`].
pub fn redact_element(el: &Element) -> Element {
    // Field by field, so the texts are not cloned only to be replaced.
    let Element {
        index,
        role,
        label: _,
        value: _,
        placeholder: _,
        frame,
        enabled,
        focused,
        selected,
        secure,
        fingerprint,
    } = el;
    let mut out = Element {
        index: *index,
        role: role.clone(),
        label: redact(&el.label),
        value: None,
        placeholder: el.placeholder.as_deref().map(redact),
        frame: *frame,
        enabled: *enabled,
        focused: *focused,
        selected: *selected,
        secure: *secure,
        fingerprint: *fingerprint,
    };
    let credential_field = credential_like_field(el);
    out.value = if el.secure {
        None
    } else if credential_field {
        el.value.as_ref().map(|v| {
            if v.is_empty() {
                String::new()
            } else {
                SECRET_MASK.to_owned()
            }
        })
    } else {
        // Beside its name a value is judged as in "Password, hunter22". What a field holds is
        // what was typed there; its name decides above.
        let name = if entry_field(&el.role) { "" } else { &el.label };
        el.value.as_deref().map(|v| redact_beside(v, name, ""))
    };
    out
}

/// Longest part of a neighbour read for a value that stands alone, in characters: about the
/// [`CODE_WINDOW`] words a code may be away from its word.
const NEIGHBOUR_CHARS: usize = 240;

/// `text` as [`redact`] reads it, and as it reads it after `before` or before `after`, what stands
/// beside it: a value in a row beside its name, a number alone under "Enter the code we sent
/// you." Each side is judged on its own; only `text` is given back.
pub fn redact_beside(text: &str, before: &str, after: &str) -> String {
    let own = visible_chars(text);
    let mut spans = find_spans(&own);
    let mut judge = |head: &[char], tail: &[char]| {
        let all = [head, &own, tail].concat();
        let (from, to) = (head.len(), head.len() + own.len());
        let inside = find_spans(&all)
            .into_iter()
            .filter(|(s, e, _)| *s < to && *e > from);
        spans.extend(inside.map(|(s, e, mask)| (s.max(from) - from, e.min(to) - from, mask)));
    };
    let mut head = neighbour(end_of(before, NEIGHBOUR_CHARS));
    if !head.is_empty() {
        head.extend([',', ' ']);
        judge(&head, &[]);
    }
    let mut tail = neighbour(start_of(after, NEIGHBOUR_CHARS));
    if !tail.is_empty() {
        tail.splice(..0, [',', ' ']);
        judge(&[], &tail);
    }
    spans.sort_by_key(|&(s, e, _)| (s, std::cmp::Reverse(e)));
    masked(&own, spans)
}

/// The first `n` characters of `text`: no more is read of a long one, which may stand beside
/// thousands of values.
fn start_of(text: &str, n: usize) -> &str {
    let end = text.char_indices().nth(n).map(|(i, _)| i);
    end.and_then(|i| text.get(..i)).unwrap_or(text)
}

/// The last `n` characters of `text` ([`start_of`]).
fn end_of(text: &str, n: usize) -> &str {
    let start = text
        .char_indices()
        .rev()
        .nth(n)
        .map(|(i, c)| i + c.len_utf8());
    start.and_then(|i| text.get(i..)).unwrap_or(text)
}

/// The words of a neighbour, whose full stops end no sentence here ("Enter the code we sent
/// you." and the number under it belong together). A question names nothing ("Forgot password?").
fn neighbour(text: &str) -> Vec<char> {
    let mut chars = visible_chars(text.trim());
    for i in 0..chars.len() {
        let ends = match at(&chars, i) {
            Some('!' | ';' | '\n' | '\u{2026}') => true,
            Some('.') => at(&chars, i + 1).is_none_or(char::is_whitespace),
            _ => false,
        };
        if let Some(c) = chars.get_mut(i).filter(|_| ends) {
            *c = ',';
        }
    }
    chars
}

/// Longest text taken for a value that stands alone, in bytes (a password has up to 64).
const MAX_ALONE: usize = 80;

/// Whether `text` is a value and nothing else, and one that can be a secret: a number as long as a
/// code, also in groups ("482 913"), or one word that is no ordinary one ("hunter22").
fn stands_alone(text: &str) -> bool {
    if text.len() > MAX_ALONE {
        return false;
    }
    let digits = text.chars().filter(|c| digit(*c).is_some()).count();
    let number = |c: char| digit(c).is_some() || c == '-' || c.is_whitespace();
    if text.chars().all(number) {
        return (4..=8).contains(&digits);
    }
    let mut words = text.split_whitespace();
    let word = words.next().filter(|_| words.next().is_none());
    word.is_some_and(|w| can_be_secret("password", w))
}

/// Whether `text` has a word in it that could name something: "10:24" and "1." have none.
fn has_words(text: &str) -> bool {
    text.split(|c: char| !c.is_alphabetic())
        .any(|w| w.chars().count() > 2)
}

/// Whether `text` ends with the name of a code or a password ("Your verification code", "Show
/// PIN", "Wi-Fi password:"): what stands under it is one.
fn names_a_code(text: &str) -> bool {
    let words = words(&visible_chars(end_of(text, MAX_ALONE)));
    let mut last = words.iter().rev().map(|(_, _, w)| w.as_str());
    let (name, before) = (
        last.next().unwrap_or_default(),
        last.next().unwrap_or_default(),
    );
    let (kind, name) = name.rsplit_once('-').unwrap_or((before, name));
    CODE_NAMES.contains(&name) && !CODE_EXEMPT_BEFORE.contains(&kind)
}

/// One text on a screen, for [`secrets_beside_names`].
#[derive(Debug, Clone, Copy)]
pub struct ScreenText<'a> {
    /// The role of what shows it.
    pub role: &'a Role,
    /// The text as it stands there; empty where something is left out in between.
    pub text: &'a str,
    /// Whether [`redact`] hides something in it.
    pub masked: bool,
}

/// The texts among `texts` (a screen's, in reading order) that are a secret only by what else
/// stands there, each with what is shown instead: "482913" under "Your verification code",
/// "hunter22" after "Wi-Fi password". Only a value that stands alone is judged so.
///
/// * The last text before it names it, as in one text ("Enter the code we sent you."), also a
///   whole list of codes under one heading. A button or a picture in between does not say what the
///   number is; only one right before it that names a code itself does ("Show PIN"). A field's name
///   is what the field holds.
/// * The text after it does when it speaks of it ("is your Acme code", "This code expires in 5
///   minutes"), or is its caption: nothing else names it ("Your verification code" under it).
/// * It says again what is masked elsewhere on the screen: the texts in a row "Password, hunter22".
/// * A year is one only right after the name of a code.
pub fn secrets_beside_names(texts: &[ScreenText<'_>]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut open = Vec::new();
    // The last text with words, and the button right before, when it names a code.
    let (mut heading, mut button) = ("", "");
    for (i, t) in texts.iter().enumerate() {
        if t.role.is_text_input() || t.text.trim().is_empty() {
            (heading, button) = ("", "");
            continue;
        }
        if !stands_alone(t.text) {
            // An address is a value as well.
            let words = has_words(t.text) && !is_address(t.text.trim());
            if t.role.is_interactive() && *t.role != Role::Cell {
                button = if names_a_code(t.text) { t.text } else { "" };
            } else if words && *t.role != Role::Image {
                (heading, button) = (t.text, "");
            }
            continue;
        }
        let before = if button.is_empty() { heading } else { button };
        let year = is_year(t.text.trim());
        let named = i
            .checked_sub(1)
            .and_then(|p| texts.get(p))
            .is_some_and(|p| has_words(p.text) && !p.role.is_text_input() && !stands_alone(p.text));
        let next = texts.get(i + 1).filter(|n| *n.role == Role::StaticText);
        let after = next
            .map(|n| start_of(n.text, NEIGHBOUR_CHARS))
            .filter(|n| speaks_of_a_code(n) || (!named && !year && names_a_code(n)));
        let before = if year && !names_a_code(before) {
            ""
        } else {
            before
        };
        let shown = redact_beside(t.text, before, after.unwrap_or_default());
        if shown != redact(t.text) {
            found.push((i, shown));
        } else if !t.masked && !year {
            open.push(i);
        }
    }
    if open.is_empty() {
        return found;
    }
    // What is hidden on this screen, and what is shown for it.
    let mut hidden: HashMap<String, String> = HashMap::new();
    for (i, shown) in &found {
        if let Some(t) = texts.get(*i) {
            hidden
                .entry(squeezed(t.text))
                .or_insert_with(|| shown.clone());
        }
    }
    for t in texts.iter().filter(|t| t.masked) {
        let chars = visible_chars(t.text);
        for (s, e, mask) in find_spans(&chars) {
            let secret: String = chars.get(s..e).unwrap_or_default().iter().collect();
            hidden
                .entry(squeezed(&secret))
                .or_insert_with(|| mask.to_owned());
        }
    }
    found.extend(open.into_iter().filter_map(|i| {
        let shown = hidden.get(&squeezed(texts.get(i)?.text))?;
        Some((i, shown.clone()))
    }));
    found
}

/// `text` without blanks and signs: how a value is compared with another writing of it.
fn squeezed(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether `text`, which stands after a number, says of it that it is a code: "is your Acme
/// code", "Do not share this code".
fn speaks_of_a_code(text: &str) -> bool {
    let words = words(&visible_chars(text));
    let word = |k: usize| words.get(k).map_or("", |(_, _, w)| w.as_str());
    LINKS.contains(&word(0))
        || (1..words.len()).any(|k| CODE_NAMES.contains(&word(k)) && word(k - 1) == "this")
}

/// A copy of `screen` with every element passed through [`redact_element`], and the values that
/// stand alone judged by the texts beside them ([`secrets_beside_names`]).
pub fn redact_screen(screen: &CompactScreen) -> CompactScreen {
    // Field by field, so the elements are not cloned only to be replaced.
    let CompactScreen {
        app_bundle_id,
        app_name,
        size,
        keyboard_visible,
        elements,
        cues,
    } = screen;
    CompactScreen {
        app_bundle_id: app_bundle_id.clone(),
        app_name: app_name.clone(),
        size: *size,
        keyboard_visible: *keyboard_visible,
        elements: redact_elements(elements),
        cues: cues.clone(),
    }
}

fn redact_elements(elements: &[Element]) -> Vec<Element> {
    let mut out: Vec<Element> = elements.iter().map(redact_element).collect();
    // A part of a screen (the question reads the elements nearest its target) has gaps: what
    // stands on both sides of one is not beside each other.
    let mut texts: Vec<ScreenText<'_>> = Vec::with_capacity(elements.len());
    let mut places: Vec<usize> = Vec::with_capacity(elements.len());
    let mut next = None;
    for (i, (el, shown)) in elements.iter().zip(&out).enumerate() {
        let text = |text, masked| ScreenText {
            role: &el.role,
            text,
            masked,
        };
        if next.is_some_and(|n| n != el.index) {
            texts.push(text("", false));
            places.push(i);
        }
        texts.push(text(&el.label, el.label != shown.label));
        places.push(i);
        next = Some(el.index.wrapping_add(1));
    }
    for (at, shown) in secrets_beside_names(&texts) {
        if let Some(el) = places.get(at).and_then(|i| out.get_mut(*i)) {
            el.label = shown;
        }
    }
    out
}

/// The characters of `text` without invisible ones, so `4111\u{200B}1111…` cannot dodge a
/// detector. [`redact`] output therefore never contains invisible characters either.
fn visible_chars(text: &str) -> Vec<char> {
    text.chars().filter(|c| !is_invisible(*c)).collect()
}

/// A decimal digit's value, accepting fullwidth digits.
fn digit(c: char) -> Option<u32> {
    fold_fullwidth(c).to_digit(10)
}

/// Spans `(start, end, mask)` over `chars`, sorted by start, possibly overlapping.
fn find_spans(chars: &[char]) -> Vec<(usize, usize, &'static str)> {
    let mut spans = Vec::new();
    // The words of `chars`, which code and seed detection both read.
    let ws = words(chars);
    card_spans(chars, &mut spans);
    iban_spans(chars, &mut spans);
    code_spans(chars, &ws, &mut spans);
    bound_code_spans(chars, &mut spans);
    repeated_code_spans(chars, &ws, &mut spans);
    labelled_secret_spans(chars, &mut spans);
    key_spans(chars, &mut spans);
    seed_spans(chars, &ws, &mut spans);
    spans.sort_by_key(|&(s, e, _)| (s, std::cmp::Reverse(e)));
    spans
}

fn at(chars: &[char], i: usize) -> Option<char> {
    chars.get(i).copied()
}

/// Luhn checksum over digit values.
fn luhn(digits: &[u32]) -> bool {
    let mut sum = 0u32;
    for (i, d) in digits.iter().rev().enumerate() {
        let v = if i % 2 == 1 {
            let x = d.saturating_mul(2);
            if x > 9 {
                x - 9
            } else {
                x
            }
        } else {
            *d
        };
        sum = sum.saturating_add(v);
    }
    sum.is_multiple_of(10)
}

/// Longest international phone number, without its `+` (ITU-T E.164).
const MAX_PHONE_DIGITS: usize = 15;

/// Whether the run of digits that starts at `start` is a phone number with its country code:
/// after a `+`, or written with `00` in its place (no card number starts with 00). One mobile
/// number in ten from Germany, China or Brazil passes the check of a card number.
fn is_international_phone(chars: &[char], start: usize, digits: &[u32]) -> bool {
    let before = start.checked_sub(1).and_then(|i| at(chars, i));
    if before.is_some_and(|c| fold_fullwidth(c) == '+') {
        return digits.len() <= MAX_PHONE_DIGITS;
    }
    digits.starts_with(&[0, 0]) && digits.len() <= MAX_PHONE_DIGITS + 2
}

/// Card numbers: grouped digit runs with 13–19 digits passing Luhn.
fn card_spans(chars: &[char], spans: &mut Vec<(usize, usize, &'static str)>) {
    let mut i = 0usize;
    while i < chars.len() {
        let starts_run = at(chars, i).and_then(digit).is_some()
            && (i == 0 || at(chars, i - 1).and_then(digit).is_none());
        if !starts_run {
            i += 1;
            continue;
        }
        // groups: (start, end, digit values)
        let mut groups: Vec<(usize, usize, Vec<u32>)> = Vec::new();
        let mut j = i;
        loop {
            let gs = j;
            let mut ds = Vec::new();
            while let Some(d) = at(chars, j).and_then(digit) {
                ds.push(d);
                j += 1;
            }
            groups.push((gs, j, ds));
            // One or two separators between groups.
            let is_sep = |c: Option<char>| {
                matches!(
                    c,
                    Some(' ' | '-' | '.' | '\u{a0}' | '\u{2007}' | '\u{2009}' | '\u{202F}')
                )
            };
            let width = if is_sep(at(chars, j)) && is_sep(at(chars, j + 1)) {
                2
            } else if is_sep(at(chars, j)) {
                1
            } else {
                0
            };
            if width > 0 && at(chars, j + width).and_then(digit).is_some() {
                j += width;
            } else {
                break;
            }
        }
        let whole: Vec<u32> = groups.iter().flat_map(|(_, _, ds)| ds).copied().collect();
        if is_international_phone(chars, i, &whole) {
            i = j.max(i + 1);
            continue;
        }
        for a in 0..groups.len() {
            let mut all: Vec<u32> = Vec::new();
            for b in a..groups.len() {
                if let Some((_, _, ds)) = groups.get(b) {
                    all.extend(ds);
                }
                if (13..=19).contains(&all.len()) && luhn(&all) {
                    if let (Some(first), Some(last)) = (groups.get(a), groups.get(b)) {
                        spans.push((first.0, last.1, CARD_MASK));
                    }
                }
                if all.len() > 19 {
                    break;
                }
            }
        }
        i = j.max(i + 1);
    }
}

/// Words whose value after `:`/`=` is a secret.
const SECRET_KEYS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "pass",
    "passcode",
    "secret",
    "client_secret",
    "token",
    "access_token",
    "refresh_token",
    "auth_token",
    "apikey",
    "api_key",
    "api-key",
    "x-api-key",
    "aws_secret_access_key",
    "aws_access_key_id",
    "aws_session_token",
    "secret_access_key",
    "secret_key",
    "private_key",
];

/// Whether `word` (lowercase) before `:` or `=` names a secret: one of [`SECRET_KEYS`], or a
/// longer name that ends in one (`db_password`, `github-token`). Not one that ends in
/// "pass": a boarding-pass is none.
fn names_secret(word: &str) -> bool {
    SECRET_KEYS.contains(&word)
        || word
            .rsplit_once(['_', '-'])
            .is_some_and(|(_, last)| last != "pass" && SECRET_KEYS.contains(&last))
}

/// Words whose following token is a secret even without `:` (`password is hunter2`,
/// `CVV 123`, `Wi-Fi password hunter22`).
const VALUE_KEYWORDS: &[&str] = &[
    "password", "passcode", "passwd", "pwd", "pin", "cvv", "cvc", "cvv2",
];

/// Words behind "the password is" that say something of the password and are not it.
pub const NO_VALUE: &[&str] = &[
    "needed",
    "required",
    "wrong",
    "incorrect",
    "correct",
    "invalid",
    "rejected",
    "accepted",
    "saved",
    "stored",
    "changed",
    "updated",
    "set",
    "reset",
    "expired",
    "missing",
    "empty",
    "hidden",
];

/// Values after `password:`, `token=`, `Bearer ` and similar.
fn labelled_secret_spans(chars: &[char], spans: &mut Vec<(usize, usize, &'static str)>) {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut i = 0usize;
    while i < chars.len() {
        if !at(chars, i).is_some_and(is_word) || (i > 0 && at(chars, i - 1).is_some_and(is_word)) {
            i += 1;
            continue;
        }
        let mut j = i;
        while at(chars, j).is_some_and(is_word) {
            j += 1;
        }
        let word: String = chars
            .get(i..j)
            .unwrap_or_default()
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        let value = if word == "bearer" {
            (at(chars, j) == Some(' ')).then_some((j, false))
        } else {
            value_of(chars, j, &word)
        };
        let Some((mut k, beside)) = value else {
            i = j;
            continue;
        };
        while at(chars, k) == Some(' ') {
            k += 1;
        }
        let vs = k;
        while at(chars, k).is_some_and(|c| !c.is_whitespace() && c != ',' && c != ';') {
            k += 1;
        }
        // Sentence punctuation after the value is not part of it.
        while k > vs && matches!(at(chars, k - 1), Some('.' | '!' | '?' | ')')) {
            k -= 1;
        }
        let value: String = chars.get(vs..k).unwrap_or_default().iter().collect();
        // Only signs are no value: the closing quote of a title that ends in "PIN", say.
        let says_something = value.chars().any(char::is_alphanumeric);
        // Nor is a mask, also as a prompt shows it (`sanitize_screen_text`).
        let mask = value.trim_start_matches(['[', '(']).starts_with("redacted");
        if says_something && !mask {
            spans.push((vs, k, SECRET_MASK));
        }
        // What only stands beside the name can be the next name: "Password, Wi-Fi-Password: X".
        i = if beside { j } else { k.max(j) };
    }
}

/// Longest word read as a password beside its name, in characters (a longer one is no password).
const MAX_PASSWORD: usize = 128;

/// Where the value of the secret `name` (lowercase), which ends at `from`, begins, and whether it
/// only stands beside the name (the last case): `None` when `name` is no such name or nothing
/// behind it is taken for the value.
///
/// * `password: X`, `token=X`, `password is X`, `password is: X`: whatever follows, unless it only
///   says something of the password ([`value_after_is`]).
/// * `password X`: a word that is not letters alone.
/// * `Password, X`, `Password · X`, `Password – X` (two texts of a row, joined) and `Password hint:
///   X`: there stands anything ("Change", "On", "10:24"), so only what can be the secret
///   ([`can_be_secret`]).
fn value_of(chars: &[char], from: usize, name: &str) -> Option<(usize, bool)> {
    let strong = VALUE_KEYWORDS.contains(&name);
    if !strong && !names_secret(name) {
        return None;
    }
    let word_at = |k: usize, stop: &[char]| -> String {
        let word = chars.iter().skip(k).take(MAX_PASSWORD + 1);
        word.take_while(|c| !c.is_whitespace() && !stop.contains(*c))
            .collect()
    };
    let mut k = from;
    while at(chars, k) == Some(' ') {
        k += 1;
    }
    let link = word_at(k, &[':', ',', '=']).to_lowercase();
    let linked = strong && k > from && matches!(link.as_str(), "is" | "was" | "are");
    // "PIN code: 4821", "Password (guest): hunter22": one more word of the name.
    let colon = k + link.chars().count();
    let more = strong
        && k > from
        && is_ordinary_word(&link)
        && at(chars, colon) == Some(':')
        && at(chars, colon + 1) == Some(' ');
    if linked || more {
        k += link.chars().count();
    }
    let (mut told, mut beside) = (linked, more && !linked);
    while let Some(c) = at(chars, k) {
        match c {
            ' ' => {}
            ':' | '=' => told = true,
            // What joins the texts of a row, for the model and for devices; bullets are the
            // app's own mask.
            ',' | '\u{b7}' | '\u{2022}' | '|' | '>' | '\u{2192}' => beside = true,
            '-' | '\u{2013}' | '\u{2014}'
                if !at(chars, k + 1).is_some_and(char::is_alphanumeric) =>
            {
                beside = true
            }
            _ => break,
        }
        k += 1;
    }
    if !strong && !told {
        return None;
    }
    if beside {
        return can_be_secret(name, &word_at(k, &[',', ';'])).then_some((k, true));
    }
    if linked {
        return value_after_is(chars, k).map(|k| (k, false));
    }
    let next = word_at(k, &[]);
    let plain = next
        .trim_start_matches('(')
        .trim_end_matches(['.', ',', ';', '!', '?', ')'])
        .chars()
        .all(char::is_alphabetic);
    (told || !plain).then_some((k, false))
}

/// Whether `word` is an ordinary one: letters, with at most one of the signs words are written
/// with in it ("Wi-Fi", "Sign-In", "don't", "On/Off", "AT&T"), whatever stands around it.
fn is_ordinary_word(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let signs = word.chars().filter(|c| !c.is_alphabetic());
    let mut signs = signs.map(|c| matches!(c, '-' | '\'' | '\u{2019}' | '/' | '&'));
    !word.is_empty() && signs.next().unwrap_or(true) && signs.next().is_none()
}

/// Whether `word` is the address of a person or a page (as in [`is_password_like`], but
/// `p@ssword` is none).
fn is_address(word: &str) -> bool {
    word.contains("://")
        || word.starts_with("www.")
        || word
            .split_once('@')
            .is_some_and(|(name, host)| !name.is_empty() && host.trim_matches('.').contains('.'))
}

/// Whether `value`, which stands beside the name of a secret in a row, can be that secret: a
/// number as long as a PIN (a card's: three digits), or a word of four characters or more that is
/// no ordinary one. Not a time, a date, a price or a short count ("10:24", "24.12.", "2 min").
fn can_be_secret(name: &str, value: &str) -> bool {
    let around = ".,;:!?()#\"'\u{201C}\u{201D}\u{201E}\u{2018}\u{2019}\u{2026}";
    let value = value.trim_matches(|c: char| around.contains(c));
    if crate::text::has_money(value) || is_address(value) {
        return false;
    }
    let length = value.chars().count();
    let digits = value.chars().filter(|c| digit(*c).is_some()).count();
    let number = digits == length;
    let word = value.chars().any(char::is_alphabetic) && !is_ordinary_word(value);
    match name {
        "cvv" | "cvc" | "cvv2" => number && (3..=4).contains(&length),
        // "Pin" is also what a button does.
        "pin" => length >= 4 && (number || (word && digits > 0)),
        _ => (4..=MAX_PASSWORD).contains(&length) && (number || word),
    }
}

/// What follows "the password is" at `from`: where the password begins ("is now swordfish"),
/// or `None` when only something is said of it ("is needed", "is not correct").
fn value_after_is(chars: &[char], from: usize) -> Option<usize> {
    let mut k = from;
    loop {
        while at(chars, k) == Some(' ') {
            k += 1;
        }
        let word: String = chars
            .iter()
            .skip(k)
            .take_while(|c| !c.is_whitespace())
            .flat_map(|c| c.to_lowercase())
            .collect();
        let bare = word.trim_end_matches(['.', ',', ';', '!', '?', ')']);
        if NO_VALUE.contains(&bare) {
            return None;
        }
        // Without a word behind it, it may be the value itself.
        let more = at(chars, k + word.chars().count()) == Some(' ');
        if !(more && matches!(word.as_str(), "not" | "now" | "still" | "already")) {
            return Some(k);
        }
        k += word.chars().count();
    }
}

/// Known key prefixes and the minimum total length for a match.
const KEY_PREFIXES: &[(&str, usize)] = &[
    ("sk-", 20),
    ("sk_live_", 16),
    ("sk_test_", 16),
    ("rk_live_", 16),
    ("pk_live_", 16),
    ("ghp_", 30),
    ("gho_", 30),
    ("ghu_", 30),
    ("ghs_", 30),
    ("ghr_", 30),
    ("github_pat_", 30),
    ("xoxb-", 20),
    ("xoxp-", 20),
    ("xoxa-", 20),
    ("xoxs-", 20),
    ("xapp-", 20),
    ("glpat-", 20),
    ("hf_", 30),
    ("npm_", 30),
    ("shpat_", 30),
    ("AKIA", 20),
    ("ASIA", 20),
    ("AIza", 35),
    ("ya29.", 30),
    ("SG.", 40),
];

/// Shannon entropy of `s` in bits per character.
fn entropy(s: &str) -> f64 {
    let mut counts = [0u32; 128];
    let mut n = 0u32;
    for b in s.bytes() {
        if let Some(c) = counts.get_mut(usize::from(b & 0x7F)) {
            *c = c.saturating_add(1);
        }
        n = n.saturating_add(1);
    }
    if n == 0 {
        return 0.0;
    }
    let total = f64::from(n);
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = f64::from(c) / total;
            -p * p.log2()
        })
        .sum()
}

/// Whether `run` begins like a key of a known kind and is long enough to be one.
fn known_key(run: &[char]) -> bool {
    KEY_PREFIXES
        .iter()
        .any(|(p, min)| run.len() >= *min && p.chars().zip(run).all(|(a, b)| a == *b))
}

/// Whether `tok` (a run of key characters) is built like a credential.
fn is_key_like(tok: &str) -> bool {
    // JSON Web Token: three base64url parts.
    if tok.starts_with("eyJ") {
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() == 3 && parts.iter().all(|p| p.len() >= 8) {
            return true;
        }
    }
    // Standard base64 (AWS secret keys contain `/` and `+`): judged whole.
    let b64 = tok.len() >= 30
        && (tok.contains('/') || tok.contains('+'))
        && !tok.contains("//")
        && !tok.starts_with('/')
        && tok
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='));
    if b64 {
        let core: String = tok.chars().filter(char::is_ascii_alphanumeric).collect();
        let mixed = core.bytes().any(|b| b.is_ascii_digit())
            && core.bytes().any(|b| b.is_ascii_lowercase())
            && core.bytes().any(|b| b.is_ascii_uppercase());
        if mixed && entropy(&core) >= 4.0 {
            return true;
        }
    }
    // Generic: one long random-looking part. Splitting on separators keeps URLs, slugs
    // (`Some-Article-2024`) and UUIDs out.
    tok.split(['-', '_', '.', '/']).any(is_random_part)
}

/// Whether one separator-free part looks random: 24+ characters mixing upper, lower and
/// digits with high entropy, or 32+ hex characters mixing letters and digits.
fn is_random_part(part: &str) -> bool {
    let core = part.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    let has_digit = core.bytes().any(|b| b.is_ascii_digit());
    let has_lower = core.bytes().any(|b| b.is_ascii_lowercase());
    let has_upper = core.bytes().any(|b| b.is_ascii_uppercase());
    let hex = core.bytes().all(|b| b.is_ascii_hexdigit());
    if hex {
        return core.len() >= 32 && has_digit && (has_lower || has_upper) && entropy(core) >= 3.0;
    }
    core.len() >= 24 && has_digit && has_lower && has_upper && entropy(core) >= 3.5
}

/// API keys and tokens.
fn key_spans(chars: &[char], spans: &mut Vec<(usize, usize, &'static str)>) {
    let is_key_char =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '/' | '=');
    let mut i = 0usize;
    while i < chars.len() {
        if !at(chars, i).is_some_and(is_key_char) {
            i += 1;
            continue;
        }
        let mut j = i;
        while at(chars, j).is_some_and(is_key_char) {
            j += 1;
        }
        // Do not swallow sentence punctuation at the end.
        let mut end = j;
        while end > i && matches!(at(chars, end - 1), Some('.' | '-' | '/')) {
            end -= 1;
        }
        let mut start = i;
        while start < end && matches!(at(chars, start), Some('.' | '/' | '=' | '+')) {
            start += 1;
        }
        if let Some(from) = key_start(chars, start, end) {
            spans.push((from, end, KEY_MASK));
        }
        i = j;
    }
}

/// Where the key begins in the run of key characters `start..end`, if it holds one: the run
/// itself, or a part of it. `=` and `/` are key characters (base64), so a key behind a name
/// or in a link (`KEY=sk-…`, `?key=AIza…`, `/ghp_…`) is one run with what stands before it.
/// A part of a path counts only when it begins like a known key (an ordinary path is long
/// and mixed too); the value after the last `=` is judged like a run of its own.
fn key_start(chars: &[char], start: usize, end: usize) -> Option<usize> {
    let run = |from: usize| chars.get(from..end).unwrap_or_default();
    let key_like = |from: usize| is_key_like(&run(from).iter().collect::<String>());
    if known_key(run(start)) || key_like(start) {
        return Some(start);
    }
    let behind = |p: usize| p.saturating_add(1);
    let known = (start..end)
        .filter(|&p| matches!(at(chars, p), Some('=' | '/')))
        .map(behind)
        .find(|&from| known_key(run(from)));
    known.or_else(|| {
        (start..end)
            .rev()
            .filter(|&p| at(chars, p) == Some('='))
            .map(behind)
            .find(|&from| run(from).first().is_some_and(|c| *c != '='))
            .filter(|&from| key_like(from))
    })
}

/// Keywords that make a nearby short number a one-time code.
const CODE_KEYWORDS: &[&str] = &[
    "code",
    "codes",
    "otp",
    "passcode",
    "password",
    "passwd",
    "verification",
    "verify",
    "pin",
    "2fa",
    "authentication",
    "auth",
    "one-time",
    "onetime",
    "login",
    "signin",
];

/// Words that, right before `code`, make it something other than a one-time code.
const CODE_EXEMPT_BEFORE: &[&str] = &[
    "zip",
    "postal",
    "post",
    "area",
    "country",
    "promo",
    "coupon",
    "discount",
    "qr",
    "bar",
    "source",
    "error",
    "status",
    "dress",
    "morse",
    "dial",
    "sort",
    "tax",
    "product",
    "style",
    "tracking",
    "gift",
    "referral",
    "invite",
    "invitation",
];

/// Words that, right before a number, say it is an identifier, not a code.
const NUMBER_LABELS: &[&str] = &[
    "order",
    "invoice",
    "ref",
    "reference",
    "account",
    "acct",
    "booking",
    "ticket",
    "flight",
    "room",
    "tracking",
    "case",
    "member",
    "customer",
    "policy",
    "serial",
    "model",
    "no",
    "number",
    "id",
    "item",
    "version",
    "build",
    "page",
    "step",
    "chapter",
    "apt",
    "suite",
    "unit",
    "route",
    "bus",
    "train",
    "gate",
    "seat",
    "table",
    "year",
];

/// Most words between a code and its keyword (within one sentence).
const CODE_WINDOW: usize = 30;

/// One word of `chars`: `(start, end, lowercase text)`.
type Word = (usize, usize, String);

/// Words for code detection: alphanumeric runs (with inner `-`), lowercase.
fn words(chars: &[char]) -> Vec<Word> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        // A mask is a word without letters: "number" in it would say that what follows is an
        // order's.
        if let Some(end) = mask_at(chars, i) {
            out.push((i, end, String::new()));
            i = end;
            continue;
        }
        if !at(chars, i).is_some_and(char::is_alphanumeric) {
            i += 1;
            continue;
        }
        let mut j = i;
        while at(chars, j).is_some_and(|c| {
            c.is_alphanumeric()
                || (c == '-'
                    && at(chars, j + 1).is_some_and(char::is_alphabetic)
                    && at(chars, j.wrapping_sub(1)).is_some_and(char::is_alphabetic))
        }) {
            j += 1;
        }
        let w: String = chars
            .get(i..j)
            .unwrap_or_default()
            .iter()
            .flat_map(|c| fold_fullwidth(*c).to_lowercase())
            .collect();
        out.push((i, j, w));
        i = j;
    }
    out
}

/// Sentence number of every word: a new sentence starts after `!`, `?`, `;`, a newline,
/// or a `.` followed by whitespace. Not at the end of a text of a row, to which a comma joins the
/// next one ("Enter the code we sent you., 482913").
fn sentences(chars: &[char], ws: &[Word]) -> Vec<usize> {
    let mut out = Vec::with_capacity(ws.len());
    let mut n = 0usize;
    let mut prev_end = 0usize;
    for (s, e, _) in ws {
        let gap = chars.get(prev_end..*s).unwrap_or_default();
        let joins = gap.windows(2).any(|w| matches!(w, ['.' | '!', ',']));
        let ends = gap.iter().any(|c| matches!(c, '!' | '?' | ';' | '\n'))
            || (gap.contains(&'.') && gap.iter().any(|c| c.is_whitespace()));
        let ends = ends && !joins;
        if ends && !out.is_empty() {
            n += 1;
        }
        out.push(n);
        prev_end = *e;
    }
    out
}

/// Whether the digits at `start..end` go on on either side: a part of a time, a date or a
/// decimal (`10:24`, `24.12.2026`, `4,829`).
fn is_part_of_more(chars: &[char], start: usize, end: usize) -> bool {
    let before = |n: usize| start.checked_sub(n).and_then(|i| at(chars, i));
    let joins = |c: Option<char>| matches!(c, Some('.' | ',' | ':' | '/'));
    let is_d = |c: Option<char>| c.and_then(digit).is_some();
    (joins(before(1)) && is_d(before(2))) || (joins(at(chars, end)) && is_d(at(chars, end + 1)))
}

/// Whether the digits at `start..end` stand alone (not part of a price, decimal, time,
/// date, percentage, copyright year, phone number or longer number).
fn standalone_number(chars: &[char], start: usize, end: usize) -> bool {
    let before = start.checked_sub(1).and_then(|i| at(chars, i));
    let before2 = start.checked_sub(2).and_then(|i| at(chars, i));
    let after = at(chars, end);
    if is_part_of_more(chars, start, end) {
        return false;
    }
    let marker = |c: Option<char>| {
        c.is_some_and(|c| {
            matches!(
                fold_fullwidth(c),
                '$' | '€' | '£' | '¥' | '₹' | '+' | '©' | '®' | ')' | '№'
            )
        })
    };
    if marker(before) || (before == Some(' ') && marker(before2)) {
        return false;
    }
    !matches!(after, Some('%'))
}

/// Month names, whole and shortened, of the languages that say "code" or "PIN" as well.
const MONTHS: &[&str] = &[
    // English
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "sept",
    "oct",
    "nov",
    "dec",
    // German, Dutch
    "januar",
    "jänner",
    "februar",
    "märz",
    "mai",
    "juni",
    "juli",
    "oktober",
    "dezember",
    "januari",
    "februari",
    "maart",
    "mei",
    "augustus",
    // French
    "janvier",
    "février",
    "mars",
    "avril",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
    // Spanish, Portuguese
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
    "janeiro",
    "fevereiro",
    "março",
    "maio",
    "junho",
    "julho",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
    // Italian
    "gennaio",
    "febbraio",
    "aprile",
    "maggio",
    "giugno",
    "luglio",
    "settembre",
    "ottobre",
    "dicembre",
];

/// Whether `w` is a year of a calendar date (1900 to 2099).
fn is_year(w: &str) -> bool {
    w.len() == 4
        && w.bytes().all(|b| b.is_ascii_digit())
        && (w.starts_with("19") || w.starts_with("20"))
}

/// Whether `w` is a day of a month.
fn is_day(w: &str) -> bool {
    w.parse::<u8>().is_ok_and(|d| (1..=31).contains(&d))
}

/// Whether the words `first..=last` are the numbers of a date in words: the year in "January
/// 2027", "January 5, 2027" and "5 de enero de 2027", or both numbers of "January 5 2027".
fn is_date_in_words(ws: &[Word], first: usize, last: usize) -> bool {
    let word = |k: usize| ws.get(k).map(|(_, _, w)| w.as_str()).unwrap_or("");
    // The word `back` places before the numbers.
    let before = |back: usize| first.checked_sub(back).map(word).unwrap_or("");
    let month = |w: &str| MONTHS.contains(&w);
    if !is_year(word(last)) {
        return false;
    }
    match last - first {
        0 => {
            month(before(1))
                || (month(before(2)) && (is_day(before(1)) || matches!(before(1), "de" | "del")))
        }
        1 => is_day(word(first)) && month(before(1)),
        _ => false,
    }
}

/// Whether `start..end` is the year and month of `2027-01-05T14:00`. (Without the time a day is
/// three groups of digits, which are no code anyway; `05T14` is no group of digits.)
fn is_iso_month(chars: &[char], start: usize, end: usize) -> bool {
    let text: String = chars.get(start..end).unwrap_or_default().iter().collect();
    let Some((year, month)) = text.split_once('-') else {
        return false;
    };
    let digit_at = |i: usize| at(chars, i).and_then(digit).is_some();
    is_year(year)
        && month.len() == 2
        && month.parse::<u8>().is_ok_and(|m| (1..=12).contains(&m))
        && at(chars, end) == Some('-')
        && digit_at(end + 1)
        && digit_at(end + 2)
        && at(chars, end + 3) == Some('T')
        && digit_at(end + 4)
}

/// Words that name the number right behind them: "code 482913", "PIN: 4821".
const CODE_NAMES: &[&str] = &["code", "codes", "otp", "passcode", "password", "pin"];

/// What may stand between such a name and the number, in the languages that say "code".
const LINKS: &[&str] = &[
    "is", "was", "are", "ist", "lautet", "luidt", "est", "es", "\u{e9}", "\u{e8}",
];

/// Abbreviations among [`NUMBER_LABELS`]: their full stop ends no sentence.
const SHORT_LABELS: &[&str] = &["no", "ref", "acct", "apt"];

/// One-time codes near a keyword in the same sentence.
///
/// Digit groups joined by single spaces or by dashes form one cluster (`48 29 13`,
/// `123-456`); a cluster is a code candidate with 4–8 digits in total. Longer clusters,
/// clusters starting with `+` (phone numbers), dash-joined clusters of three or more groups
/// (dates, phone numbers), dates with a time or in words, numbers right after an identifier
/// word (`Order 12345678`) and numbers after `#` are not.
///
/// A number said to be a code right before it (`Your code is #482913 120 seconds left`) is one
/// also after `#`, and with more digits than that: its groups up to the first of another length.
/// A time or a date beside a code is no part of it (`Your code is 482913 10:24`).
fn code_spans(chars: &[char], ws: &[Word], spans: &mut Vec<(usize, usize, &'static str)>) {
    let sent = sentences(chars, ws);
    let is_num = |w: &str| !w.is_empty() && w.chars().all(|c| digit(c).is_some());
    let word = |k: usize| ws.get(k).map(|(_, _, w)| w.as_str()).unwrap_or("");
    let before = |k: usize| k.checked_sub(1).map(word).unwrap_or("");
    let keyword_at = |k: usize| -> bool {
        // "SMS-code", "zip-code" and "sign-in" are read like the two words they are.
        let w = word(k);
        let (kind, name) = match w.rsplit_once('-') {
            Some((kind, name)) => (kind.rsplit('-').next().unwrap_or(kind), name),
            None => (before(k), w),
        };
        match name {
            "code" | "codes" => !CODE_EXEMPT_BEFORE.contains(&kind),
            "in" | "on" => matches!(kind, "sign" | "log"),
            _ => CODE_KEYWORDS.contains(&w) || CODE_KEYWORDS.contains(&name),
        }
    };
    // Whether the word before the number at `k` says that it is a code.
    let said = |k: usize| -> bool {
        let back = if LINKS.contains(&before(k)) { 2 } else { 1 };
        let Some(p) = k.checked_sub(back) else {
            return false;
        };
        let name = word(p).rsplit('-').next().unwrap_or_default();
        let gap = ws
            .get(p)
            .zip(ws.get(k))
            .and_then(|(a, b)| chars.get(a.1..b.0));
        sent.get(p) == sent.get(k)
            && CODE_NAMES.contains(&name)
            && keyword_at(p)
            && !gap.unwrap_or_default().contains(&'(')
    };
    let mut k = 0usize;
    while k < ws.len() {
        let Some((s, e, w)) = ws.get(k) else {
            break;
        };
        let day = is_day(w) && MONTHS.contains(&before(k));
        if !is_num(w) || day || is_part_of_more(chars, *s, *e) {
            k += 1;
            continue;
        }
        let (s, mut e, mut last) = (*s, *e, k);
        let mut digits = w.chars().count();
        let mut groups = 1usize;
        let mut dashed = false;
        // The end of the groups that are as long as the first one, and their digits.
        let mut even = (e, last, digits);
        while let Some((s2, e2, w2)) = ws.get(last + 1) {
            let gap = chars.get(e..*s2).unwrap_or_default();
            let dash = gap == ['-'];
            let blank = matches!(gap, [' ' | '\u{a0}' | '\u{2009}' | '\u{202F}']);
            let size = w2.chars().count();
            // `482913 10:24`, `482913 2026-12-25`: a number of its own.
            let goes_on =
                at(chars, *e2) == Some('-') && at(chars, e2 + 1).and_then(digit).is_some();
            let other = dashed || goes_on || is_part_of_more(chars, *s2, *e2);
            if !is_num(w2) || !(dash || (blank && !other)) {
                break;
            }
            dashed |= dash;
            digits += size;
            groups += 1;
            if even.1 == last && size == w.chars().count() {
                even = (*e2, last + 1, digits);
            }
            e = *e2;
            last += 1;
        }
        let named = said(k);
        let long = named && !dashed && groups > 1 && digits > 8 && even.2 >= 4;
        if long {
            (e, last, _) = even;
        }
        let hash = |n: usize| {
            s.checked_sub(n)
                .and_then(|i| at(chars, i))
                .map(fold_fullwidth)
        };
        let numbered = hash(1) == Some('#') || (hash(1) == Some(' ') && hash(2) == Some('#'));
        let labelled = k.checked_sub(1).is_some_and(|p| {
            NUMBER_LABELS.contains(&word(p))
                && (sent.get(p) == sent.get(k) || SHORT_LABELS.contains(&word(p)))
        });
        let candidate = (long || (4..=8).contains(&digits))
            && hash(1) != Some('+')
            && !(dashed && groups > 2)
            && !is_iso_month(chars, s, e)
            && !is_date_in_words(ws, k, last)
            && standalone_number(chars, s, e)
            && (named || !numbered)
            && !labelled;
        if candidate {
            let here = sent.get(k).copied();
            let lo = k.saturating_sub(CODE_WINDOW);
            let hi = last.saturating_add(CODE_WINDOW);
            let near = (lo..=hi)
                .filter(|j| *j < k || *j > last)
                .any(|j| sent.get(j).copied() == here && keyword_at(j));
            if near {
                spans.push((s, e, CODE_MASK));
            }
        }
        k = last + 1;
    }
}

/// A code in the form iOS reads to offer it in the right place, the last line of a message:
/// `@acme.example #482913` (the domain-bound format, in which a code is anything without a blank:
/// `#G-482913`). It has no keyword of its own.
fn bound_code_spans(chars: &[char], spans: &mut Vec<(usize, usize, &'static str)>) {
    let run = |mut i: usize, ok: fn(char) -> bool| {
        while at(chars, i).is_some_and(ok) {
            i += 1;
        }
        i
    };
    for (i, _) in chars.iter().enumerate().filter(|(_, c)| **c == '@') {
        let host_end = run(i + 1, |c| c.is_alphanumeric() || matches!(c, '.' | '-'));
        if !chars
            .get(i + 1..host_end)
            .is_some_and(|host| host.contains(&'.'))
        {
            continue;
        }
        let mark = run(host_end, char::is_whitespace);
        if mark == host_end || at(chars, mark) != Some('#') {
            continue;
        }
        let end = run(mark + 1, |c| c.is_alphanumeric() || c == '-');
        // A word without a digit is a hashtag.
        let code = chars.get(mark + 1..end).unwrap_or_default();
        let length = code.iter().filter(|c| **c != '-').count();
        if (4..=10).contains(&length) && code.iter().any(|c| digit(*c).is_some()) {
            spans.push((mark + 1, end, CODE_MASK));
        }
    }
}

/// The same code again elsewhere in the text, where no keyword is near it.
fn repeated_code_spans(chars: &[char], ws: &[Word], spans: &mut Vec<(usize, usize, &'static str)>) {
    let digits = |s: usize, e: usize| -> String {
        chars
            .get(s..e)
            .unwrap_or_default()
            .iter()
            .filter(|c| digit(**c).is_some())
            .collect()
    };
    let codes: Vec<String> = spans
        .iter()
        .filter(|(_, _, mask)| *mask == CODE_MASK)
        .map(|(s, e, _)| digits(*s, *e))
        .filter(|d| d.len() >= 4)
        .collect();
    for (s, e, w) in ws {
        let known = spans.iter().any(|(from, to, _)| from <= s && e <= to);
        // The year of a date is no code said again.
        let date = is_year(w) && is_part_of_more(chars, *s, *e);
        if !known && !date && codes.iter().any(|c| c == w) {
            spans.push((*s, *e, CODE_MASK));
        }
    }
}

/// Words that rarely occur in a seed phrase but often in lowercase chat.
const STOPWORDS: &[&str] = &[
    "the", "and", "you", "are", "for", "with", "that", "this", "have", "was", "but", "not", "our",
    "your", "can", "will", "just", "its", "his", "her", "they", "she", "from", "what", "when",
    "how", "been", "hey", "lol", "yes", "yeah", "okay", "did", "dont", "cant", "im", "its", "too",
    "very", "then", "there", "here", "some", "any", "like", "want", "wants", "going", "got", "get",
    "see", "let", "know", "think", "tonight", "today", "tomorrow",
];

/// Seed phrases: 12 or more consecutive lowercase ASCII words of 3–8 letters separated by
/// single spaces, with few common chat words among them.
fn seed_spans(chars: &[char], ws: &[Word], spans: &mut Vec<(usize, usize, &'static str)>) {
    let seedish = |w: &str| (3..=8).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_lowercase());
    let mut k = 0usize;
    while k < ws.len() {
        let mut last = k;
        let first_ok = ws.get(k).is_some_and(|(s, e, w)| {
            seedish(w)
                && chars
                    .get(*s..*e)
                    .is_some_and(|raw| raw.iter().all(char::is_ascii_lowercase))
        });
        if !first_ok {
            k += 1;
            continue;
        }
        while let (Some((_, e1, _)), Some((s2, e2, w2))) = (ws.get(last), ws.get(last + 1)) {
            let gap_ok = chars.get(*e1..*s2) == Some(&[' '][..]);
            let raw_ok = chars
                .get(*s2..*e2)
                .is_some_and(|raw| raw.iter().all(char::is_ascii_lowercase));
            if !(gap_ok && raw_ok && seedish(w2)) {
                break;
            }
            last += 1;
        }
        let n = last + 1 - k;
        let stop = (k..=last)
            .filter(|j| {
                ws.get(*j)
                    .is_some_and(|(_, _, w)| STOPWORDS.contains(&w.as_str()))
            })
            .count();
        if n >= 12 && stop * 6 <= n {
            if let (Some((s, _, _)), Some((_, e, _))) = (ws.get(k), ws.get(last)) {
                spans.push((*s, *e, SECRET_MASK));
            }
        }
        k = last + 1;
    }
}

/// IBAN check: ISO 13616 mod-97 over the rearranged, letter-expanded string.
fn iban_valid(compact: &[char]) -> bool {
    if !(15..=34).contains(&compact.len()) {
        return false;
    }
    let mut rem = 0u32;
    for c in compact.iter().skip(4).chain(compact.iter().take(4)) {
        let v = match c.to_digit(36) {
            Some(v) => v,
            None => return false,
        };
        rem = if v < 10 {
            (rem * 10 + v) % 97
        } else {
            (rem * 100 + v) % 97
        };
    }
    rem == 1
}

/// IBANs: two letters, two digits, then up to 30 letters/digits in optional groups.
fn iban_spans(chars: &[char], spans: &mut Vec<(usize, usize, &'static str)>) {
    let up_or_digit =
        |c: Option<char>| c.is_some_and(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    let mut i = 0usize;
    while i + 4 <= chars.len() {
        let head = at(chars, i).is_some_and(|c| c.is_ascii_uppercase())
            && at(chars, i + 1).is_some_and(|c| c.is_ascii_uppercase())
            && at(chars, i + 2).is_some_and(|c| c.is_ascii_digit())
            && at(chars, i + 3).is_some_and(|c| c.is_ascii_digit())
            && (i == 0 || !at(chars, i - 1).is_some_and(char::is_alphanumeric));
        if !head {
            i += 1;
            continue;
        }
        let mut compact: Vec<char> = chars.get(i..i + 4).unwrap_or_default().to_vec();
        // (compact length, end index) at each group boundary
        let mut ends: Vec<(usize, usize)> = Vec::new();
        let mut j = i + 4;
        loop {
            while up_or_digit(at(chars, j)) && compact.len() < 34 {
                if let Some(c) = at(chars, j) {
                    compact.push(c);
                }
                j += 1;
            }
            ends.push((compact.len(), j));
            if at(chars, j) == Some(' ') && up_or_digit(at(chars, j + 1)) && compact.len() < 34 {
                j += 1;
            } else {
                break;
            }
        }
        let found = ends
            .iter()
            .rev()
            .find(|(n, _)| compact.get(..*n).is_some_and(iban_valid));
        match found {
            Some(&(_, end)) => {
                spans.push((i, end, ACCOUNT_MASK));
                i = end;
            }
            None => i += 1,
        }
    }
}

/// A single word of 8–128 characters with lowercase, uppercase, digit and a symbol such as
/// `!#$%&*`, that is not an email address or URL.
fn is_password_like(text: &str) -> bool {
    let t = text.trim();
    let n = t.chars().count();
    if !(8..=128).contains(&n) || t.chars().any(char::is_whitespace) {
        return false;
    }
    if t.contains('@') || t.contains("://") || t.starts_with("www.") {
        return false;
    }
    let lower = t.chars().any(|c| c.is_lowercase());
    let upper = t.chars().any(|c| c.is_uppercase());
    let num = t.chars().any(|c| c.is_ascii_digit());
    // Punctuation common in ordinary words and ids (`iPhone15,2`, `Wi-Fi_2`) does not count.
    let sym = t
        .chars()
        .any(|c| !c.is_alphanumeric() && !matches!(c, ',' | '.' | '-' | '_' | '\'' | '/' | ':'));
    lower && upper && num && sym
}

#[cfg(test)]
mod differential {
    use super::*;
    use jarvis_proto::fixtures::random::{random_compact_screen, random_text, Rng};

    /// [`find_spans`] as it was, each detector reading the words of `chars` on its own (and the
    /// two detectors added since: the code line of a message, a code repeated in the text).
    fn reference_find_spans(chars: &[char]) -> Vec<(usize, usize, &'static str)> {
        let mut spans = Vec::new();
        card_spans(chars, &mut spans);
        iban_spans(chars, &mut spans);
        code_spans(chars, &words(chars), &mut spans);
        bound_code_spans(chars, &mut spans);
        repeated_code_spans(chars, &words(chars), &mut spans);
        labelled_secret_spans(chars, &mut spans);
        key_spans(chars, &mut spans);
        seed_spans(chars, &words(chars), &mut spans);
        spans.sort_by_key(|&(s, e, _)| (s, std::cmp::Reverse(e)));
        spans
    }

    /// [`redact_element`] as it was: a clone of the element with its texts replaced.
    fn reference_redact_element(el: &Element) -> Element {
        let mut out = el.clone();
        out.label = redact(&el.label);
        out.placeholder = el.placeholder.as_deref().map(redact);
        let credential_field = credential_like_field(el);
        out.value = if el.secure {
            None
        } else if credential_field {
            el.value.as_ref().map(|v| {
                if v.is_empty() {
                    String::new()
                } else {
                    SECRET_MASK.to_owned()
                }
            })
        } else {
            let name = if entry_field(&el.role) { "" } else { &el.label };
            el.value.as_deref().map(|v| redact_beside(v, name, ""))
        };
        out
    }

    const SECRETISH: &[&str] = &[
        "Your code is 482913",
        "code: 48 29 13",
        "verification code 123-456",
        "4111 1111 1111 1111",
        "4111-1111-1111-1111 exp 12/29",
        "GB82 WEST 1234 5698 7654 32",
        "password: hunter2!",
        "sk-live-4eC39HqLyjWDarjtT1zdp7dc",
        "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
        "apple banana cherry dragon eagle falcon grape hotel igloo jungle kiwi lemon",
        "Order 12345678",
        "+1 555 010 2030",
        "PIN 1234",
        "4111\u{200B}1111\u{200B}1111\u{200B}1111",
        "１２３４５６",
    ];

    /// Redaction finds the same spans and gives the same screens as before, on random
    /// texts mixing secrets, codes and card numbers with ordinary words, and on random
    /// screens (but for the values that are a secret by what stands beside them, which are
    /// hidden as well: `tests/redact_neighbours.rs`).
    #[test]
    fn redaction_matches_the_reference() {
        for seed in 0..4_000u64 {
            let mut r = Rng::new(seed);
            let mut text = String::new();
            for _ in 0..1 + r.below(6) {
                if r.chance(40) {
                    text.push_str(r.pick(SECRETISH));
                } else {
                    text.push_str(&random_text(&mut r));
                }
                text.push_str(r.pick(&[" ", ". ", "\n", ", ", "; "]));
            }
            let chars = visible_chars(&text);
            assert_eq!(
                find_spans(&chars),
                reference_find_spans(&chars),
                "seed {seed}: {text:?}"
            );
            let mut screen = random_compact_screen(seed);
            if let Some(e) = screen.elements.first_mut() {
                e.value = Some(text.clone());
            }
            let shown = redact_screen(&screen);
            let mut expected = CompactScreen {
                elements: screen
                    .elements
                    .iter()
                    .map(reference_redact_element)
                    .collect(),
                ..screen.clone()
            };
            for (e, s) in expected.elements.iter_mut().zip(&shown.elements) {
                if stands_alone(&e.label) && MASKS.iter().any(|m| s.label.contains(m)) {
                    e.label = s.label.clone();
                }
            }
            // Compared as text: a `NaN` frame is never equal to itself.
            assert_eq!(format!("{shown:?}"), format!("{expected:?}"), "seed {seed}");
        }
    }
}
