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

/// Masks card numbers, one-time codes, API keys and labelled secrets in `text`.
///
/// The masks contain no digits or trigger words, so re-redacting never alters an existing
/// mask (it can, rarely, mask a code that has moved closer to its keyword).
pub fn redact(text: &str) -> String {
    let chars = visible_chars(text);
    let spans = find_spans(&chars);
    if spans.is_empty() {
        return chars.iter().collect();
    }
    let mut out = String::with_capacity(text.len());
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
    let entry = el.role.is_text_input()
        || matches!(el.role, Role::Picker | Role::Slider)
        || matches!(&el.role, Role::Other(n) if {
            let n = n.to_lowercase();
            ["stepper", "slider", "picker", "segmented", "field"]
                .iter()
                .any(|k| n.contains(k))
        });
    let tables = [CREDENTIAL_FIELD_PHRASES, HIDDEN_FIELD_PHRASES];
    let named = |t: &str| {
        match_label(t, &tables).category != RiskCategory::None || crate::lang::names_secret(t)
    };
    entry && (named(&el.label) || el.placeholder.as_deref().is_some_and(named))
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
        el.value.as_deref().map(redact)
    };
    out
}

/// A copy of `screen` with every element passed through [`redact_element`].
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
        elements: elements.iter().map(redact_element).collect(),
        cues: cues.clone(),
    }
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
        let mut k = j;
        let bearer = word == "bearer";
        if bearer {
            if at(chars, k) != Some(' ') {
                i = j;
                continue;
            }
        } else if names_secret(&word) || VALUE_KEYWORDS.contains(&word.as_str()) {
            while at(chars, k) == Some(' ') {
                k += 1;
            }
            if matches!(at(chars, k), Some(':' | '=')) {
                k += 1;
            } else if VALUE_KEYWORDS.contains(&word.as_str()) {
                // `password is X`, or a following token that is not a plain word.
                let ns = k;
                let mut ne = k;
                while at(chars, ne).is_some_and(|c| !c.is_whitespace()) {
                    ne += 1;
                }
                let next: String = chars.get(ns..ne).unwrap_or_default().iter().collect();
                let next_l = next.to_ascii_lowercase();
                if matches!(next_l.as_str(), "is" | "was" | "are") {
                    let Some(value) = value_after_is(chars, ne) else {
                        i = j;
                        continue;
                    };
                    k = value;
                } else if next.is_empty()
                    || next
                        .trim_start_matches('(')
                        .trim_end_matches(['.', ',', ';', '!', '?', ')'])
                        .chars()
                        .all(char::is_alphabetic)
                {
                    i = j;
                    continue;
                }
            } else {
                i = j;
                continue;
            }
        } else {
            i = j;
            continue;
        }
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
        if says_something && !value.starts_with("[redacted") {
            spans.push((vs, k, SECRET_MASK));
        }
        i = k.max(j);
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
/// or a `.` followed by whitespace.
fn sentences(chars: &[char], ws: &[Word]) -> Vec<usize> {
    let mut out = Vec::with_capacity(ws.len());
    let mut n = 0usize;
    let mut prev_end = 0usize;
    for (s, e, _) in ws {
        let gap = chars.get(prev_end..*s).unwrap_or_default();
        let ends = gap.iter().any(|c| matches!(c, '!' | '?' | ';' | '\n'))
            || (gap.contains(&'.') && gap.iter().any(|c| c.is_whitespace()));
        if ends && !out.is_empty() {
            n += 1;
        }
        out.push(n);
        prev_end = *e;
    }
    out
}

/// Whether the digits at `start..end` stand alone (not part of a price, decimal, time,
/// date, percentage, copyright year, phone number or longer number).
fn standalone_number(chars: &[char], start: usize, end: usize) -> bool {
    let before = start.checked_sub(1).and_then(|i| at(chars, i));
    let before2 = start.checked_sub(2).and_then(|i| at(chars, i));
    let after = at(chars, end);
    let after2 = at(chars, end + 1);
    let joins = |c: Option<char>| matches!(c, Some('.' | ',' | ':' | '/'));
    let is_d = |c: Option<char>| c.and_then(digit).is_some();
    if (joins(before) && is_d(before2)) || (joins(after) && is_d(after2)) {
        return false;
    }
    let marker = |c: Option<char>| {
        c.is_some_and(|c| {
            matches!(
                fold_fullwidth(c),
                '$' | '€' | '£' | '¥' | '₹' | '#' | '+' | '©' | '®' | ')' | '№'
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

/// One-time codes near a keyword in the same sentence.
///
/// Digit groups joined by single spaces or dashes form one cluster (`48 29 13`,
/// `123-456`); a cluster is a code candidate with 4–8 digits in total. Longer clusters,
/// clusters starting with `+` (phone numbers), dash-joined clusters of three or more groups
/// (dates, phone numbers), dates with a time or in words and numbers right after an
/// identifier word (`Order 12345678`) are not.
fn code_spans(chars: &[char], ws: &[Word], spans: &mut Vec<(usize, usize, &'static str)>) {
    let sent = sentences(chars, ws);
    let is_num = |w: &str| !w.is_empty() && w.chars().all(|c| digit(c).is_some());
    let word = |k: usize| ws.get(k).map(|(_, _, w)| w.as_str()).unwrap_or("");
    let keyword_at = |k: usize| -> bool {
        let w = word(k);
        let next = word(k + 1);
        if (w == "sign" || w == "log") && (next == "in" || next == "on") {
            return true;
        }
        if !CODE_KEYWORDS.contains(&w) {
            return false;
        }
        if w == "code" || w == "codes" {
            let prev = k.checked_sub(1).map(word).unwrap_or("");
            if CODE_EXEMPT_BEFORE.contains(&prev) {
                return false;
            }
        }
        true
    };
    let mut k = 0usize;
    while k < ws.len() {
        let Some((s, e, w)) = ws.get(k) else {
            break;
        };
        if !is_num(w) {
            k += 1;
            continue;
        }
        let (s, mut e, mut last) = (*s, *e, k);
        let mut digits = w.chars().count();
        let mut groups = 1usize;
        let mut dashed = false;
        while let Some((s2, e2, w2)) = ws.get(last + 1) {
            let gap = chars.get(e..*s2).unwrap_or_default();
            let joined = matches!(gap, [' ' | '-' | '\u{a0}' | '\u{2009}' | '\u{202F}']);
            if !(is_num(w2) && joined) {
                break;
            }
            dashed |= gap == ['-'];
            digits += w2.chars().count();
            groups += 1;
            e = *e2;
            last += 1;
        }
        let before = s.checked_sub(1).and_then(|i| at(chars, i));
        let candidate = (4..=8).contains(&digits)
            && before != Some('+')
            && !(dashed && groups > 2)
            && !is_iso_month(chars, s, e)
            && !is_date_in_words(ws, k, last)
            && standalone_number(chars, s, e)
            && !k
                .checked_sub(1)
                .is_some_and(|p| NUMBER_LABELS.contains(&word(p)));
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
/// `@acme.example #482913` (the domain-bound format; letters are allowed in the code). It has no
/// keyword of its own, and `#` before a number means anything but a code elsewhere.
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
        let end = run(mark + 1, char::is_alphanumeric);
        // A word without a digit is a hashtag.
        let code = chars.get(mark + 1..end).unwrap_or_default();
        if (4..=10).contains(&code.len()) && code.iter().any(|c| digit(*c).is_some()) {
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
        if !known && codes.iter().any(|c| c == w) {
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
            el.value.as_deref().map(redact)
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
    /// screens.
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
            let expected = CompactScreen {
                elements: screen
                    .elements
                    .iter()
                    .map(reference_redact_element)
                    .collect(),
                ..screen.clone()
            };
            // Compared as text: a `NaN` frame is never equal to itself.
            assert_eq!(
                format!("{:?}", redact_screen(&screen)),
                format!("{expected:?}"),
                "seed {seed}"
            );
        }
    }
}
