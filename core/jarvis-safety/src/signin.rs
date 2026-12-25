//! Signing in: what iOS itself offers to fill in, the sheets that are the owner's, and the
//! question asked before a sign-in.
//!
//! **What Jarvis may do.** Put the cursor into a field and tap iOS's own suggestion for a saved
//! password, a passkey or a one-time code, after one question on the phone. Everything after
//! that — Face ID, a passcode, a sheet that buys, saves or shares something — is the owner's
//! ([`OwnerNeed`]): Jarvis recognises it, never presses anything on it, and waits.
//!
//! **What counts as iOS's own.** Never a label. A suggestion is a button in the bar the system
//! draws directly above its keyboard (`jarvis_observe`'s layout decides where that is: outside
//! every web view, in the keyboard's own window). A sheet is one of a process on a fixed list
//! ([`SHEET_OWNERS`]), whose id the runner reports as the app in front, or a system alert whose
//! structure only the system has ([`owner_sheet`]). A page that draws a suggestion or a Face ID
//! sheet draws page content: it is gated like any other control of the page.
//!
//! **What an app can still do.** Identifiers are the app's to choose, so an app's own code can
//! draw a bar that looks like the system's in the tree. What it gains is a tap on its own
//! button after a question about signing in to that very app; no password reaches it, because
//! only iOS fills one in, and the step then reports that nothing was filled in.

use jarvis_proto::{
    Action, CompactScreen, Element, OfferKind, OwnerNeed, RiskCategory, Role, Screen, UiNode,
};

use crate::actuation::{actuation, Actuation};
use crate::app::is_springboard;
use crate::evaluate::{clean, quoted};
use crate::phrases::{match_label, Phrase, CODE_FIELD_PHRASES, PASSWORD_FIELD_PHRASES};
use crate::redact::CODE_MASK;
use crate::text::tokens;

/// The processes that own a sheet only the owner may act on, by bundle id (compared ignoring
/// case), and what each asks for. The runner reports such a process as the app in front, with
/// the application node alone: nothing on the sheet is read, listed or pressed.
pub const SHEET_OWNERS: &[(&str, OwnerNeed)] = &[
    // Captured on iOS 27.2 (docs/spikes/S5-system-ui.md, *Signing in*). Each runs in the
    // foreground with a window while its sheet is up, and has no window any more afterwards.
    (
        "com.apple.LocalAuthenticationUIService",
        OwnerNeed::Identity,
    ),
    ("com.apple.AuthenticationServicesUI", OwnerNeed::Passkey),
    ("com.apple.ServicesPaymentAngel", OwnerNeed::Purchase),
    ("com.apple.PassbookUIService", OwnerNeed::ApplePay),
    // Not captured: older names, and the sheet for an Apple Account that is signed in.
    ("com.apple.CoreAuthUI", OwnerNeed::Identity),
    ("com.apple.AuthKitUIService", OwnerNeed::AppleAccount),
    ("com.apple.ios.StoreKitUIService", OwnerNeed::Purchase),
];

/// How the identifiers begin in the alert that comes when Face ID did not know the face ("Face
/// Not Recognized", *Try Face ID Again*, *Cancel*; captured on iOS 27.2). It stands in
/// SpringBoard's tree; the identifiers are the system's, in every language.
const IDENTITY_ALERT: &str = "com.apple.localauthentication.";

/// What the sheet of process `bundle_id` asks the owner for, when it is on [`SHEET_OWNERS`].
pub fn sheet_owner(bundle_id: &str) -> Option<OwnerNeed> {
    let id = bundle_id.trim();
    SHEET_OWNERS
        .iter()
        .find(|(owner, _)| owner.eq_ignore_ascii_case(id))
        .map(|(_, need)| *need)
}

/// What the screen in front asks of the owner alone, when it is a sheet of the system's own:
/// one of a process on [`SHEET_OWNERS`], or an alert of SpringBoard's that is Face ID's
/// ([`IDENTITY_ALERT`]) or holds a password field (an account's password, a passcode: no app can
/// put a field into SpringBoard's tree).
/// Everything else is not such a sheet, whatever it looks like.
pub fn owner_sheet(screen: &Screen) -> Option<OwnerNeed> {
    if let Some(need) = sheet_owner(&screen.app_bundle_id) {
        return Some(need);
    }
    if !is_springboard(&screen.app_bundle_id) {
        return None;
    }
    let alert = screen.root.iter().find(|n| n.role == Role::Alert)?;
    let id = alert.identifier.as_deref().unwrap_or_default();
    if id.to_ascii_lowercase().starts_with(IDENTITY_ALERT) {
        return Some(OwnerNeed::Identity);
    }
    alert
        .iter()
        .any(|n| n.secure || n.role == Role::SecureTextField)
        .then_some(OwnerNeed::AppleAccount)
}

/// Whether the owner is somewhere else on the phone during a wait for them (looking a password
/// up, answering a message): another app than `waiting`, the one the wait is in, is in front,
/// and no sheet of the system's own. The session does not read such a screen and the Live view
/// keeps nothing of it, both by this one rule. `waiting` is empty when it is not known: then no
/// app is another one.
pub fn elsewhere(waiting: &str, screen: &Screen) -> bool {
    let waiting = waiting.trim();
    !waiting.is_empty()
        && !screen.app_bundle_id.trim().eq_ignore_ascii_case(waiting)
        && owner_sheet(screen).is_none()
}

/// One of iOS's own suggestions as its button reads: what it fills in, for which account and
/// which site. Never the password or the code: a code's digits are dropped here, where the
/// button is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// What it fills in.
    pub kind: OfferKind,
    /// The account's name as iOS shows it, when it shows one.
    pub account: Option<String>,
    /// The site or app the saved entry belongs to, when iOS shows it.
    pub site: Option<String>,
}

/// Longest account or site name shown of a suggestion, in characters.
const MAX_NAME_CHARS: usize = 80;
/// Longest one read: longer than any name, so that a question counts what it does not show.
const MAX_READ_NAME_CHARS: usize = 2_000;

/// The bar's buttons that open a list of everything saved instead of filling one entry in:
/// choosing there is the owner's.
const LIST_BUTTONS: &[&str] = &["password", "passwords", "autofill", "auto fill"];

impl Suggestion {
    /// The suggestion button `node` stands for, or `None` for any other button of the bar
    /// (the key that opens the list of saved passwords, a contact detail, a word). Whether
    /// `node` is in the system's bar is the caller's to decide.
    pub fn read(node: &UiNode) -> Option<Suggestion> {
        if node.role != Role::Button {
            return None;
        }
        let label = node.label.as_deref()?.trim();
        let words = tokens(label);
        if words.is_empty() || opens_the_list(label, &words) {
            return None;
        }
        let has = |w: &str| words.iter().any(|x| x == w);
        if has("passkey") {
            let (account, site) = names(label);
            return Some(Suggestion {
                kind: OfferKind::Passkey,
                account,
                site,
            });
        }
        if holds_code(label) {
            return Some(Suggestion {
                kind: OfferKind::Code,
                account: None,
                site: None,
            });
        }
        // A saved password's button carries the key symbol or says "password"; a contact detail
        // or a word prediction carries neither.
        if node.iter().any(password_key) || has("password") {
            let (account, site) = names(label);
            return Some(Suggestion {
                kind: OfferKind::Password,
                account,
                site,
            });
        }
        None
    }

    /// What the suggestion fills in, in Jarvis's words: `the saved password for
    /// alex@example.com`.
    pub fn what(&self) -> String {
        match &self.account {
            Some(a) => format!("the {} for {}", self.kind.name(), clean(a, MAX_NAME_CHARS)),
            None => format!("the {}", self.kind.name()),
        }
    }

    /// [`Self::what`] in a question to the owner: the account's name in quotes, about `max`
    /// characters of it, and how many a cut leaves out. An app that draws such a bar itself
    /// writes that name, and nothing of an app's stands among Jarvis's own words.
    pub fn asked(&self, max: usize) -> String {
        match &self.account {
            Some(a) => format!("the {} for {}", self.kind.name(), quoted(a, max)),
            None => format!("the {}", self.kind.name()),
        }
    }

    /// The label the suggestion is listed under: [`Self::what`], as a thing on the screen.
    pub fn label(&self) -> String {
        let what = self.what();
        what.strip_prefix("the ").unwrap_or(&what).to_owned()
    }
}

/// Whether `label` (its [`tokens`] are `words`) is as a whole the button that opens the list of
/// everything saved ([`LIST_BUTTONS`]), also on a phone in another language.
fn opens_the_list(label: &str, words: &[String]) -> bool {
    LIST_BUTTONS.contains(&words.join(" ").as_str())
        || crate::lang::inserts(label, words).is_some()
        || (words.len() == 1 && crate::lang::names_secret(label))
}

/// Whether `node` is the key iOS draws on a button that fills in a saved password (`Image
/// id=kb-autofill-key`), by its identifier.
pub fn password_key(node: &UiNode) -> bool {
    node.identifier
        .as_deref()
        .is_some_and(|i| i.to_lowercase().contains("autofill-key"))
}

/// The suggestion of iOS's own (`ScreenCues::offers`) that `action` would press or drag,
/// whichever way it names it (its element, a point on it, a swipe that starts on it).
pub fn offer_touched(action: &Action, screen: &CompactScreen) -> Option<u32> {
    match actuation(action, screen) {
        Actuation::Press(e) | Actuation::Drag(e) => screen.cues.offer_of(e.index).map(|_| e.index),
        _ => None,
    }
}

/// The account and the site a suggestion's label names: `alex@example.com for acme.example`,
/// `alex@example.com, acme.example`, `alex@example.com, Passkey`.
fn names(label: &str) -> (Option<String>, Option<String>) {
    let cut = |s: &str| -> Option<String> {
        let s: String = s.trim().chars().take(MAX_READ_NAME_CHARS).collect();
        let w = tokens(&s).join(" ");
        (!w.is_empty() && !matches!(w.as_str(), "passkey" | "password" | "saved password"))
            .then_some(s)
    };
    let parts: Vec<&str> = match label.split_once(" for ") {
        Some((a, b)) => vec![a, b],
        None => label.split([',', '\n']).collect(),
    };
    let mut found = parts.into_iter().filter_map(cut);
    (found.next(), found.next())
}

/// How iOS begins the entry of a one-time code: with the message it came in.
const CODE_SOURCES: &[&str] = &["messages", "mail"];

/// Whether `label` is a one-time code's: it says which message the code came in, or holds a
/// number of the length codes have (4 to 8 digits, a space or a dash between groups allowed) as
/// words of its own. The digits in an account's name (`alex1985@example.com`) are none.
fn holds_code(label: &str) -> bool {
    let words = tokens(label);
    if matches!(words.as_slice(), [from, source, ..]
        if from == "from" && CODE_SOURCES.contains(&source.as_str()))
    {
        return true;
    }
    let digits = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        let n = w.bytes().filter(u8::is_ascii_digit).count();
        (n > 0 && w.bytes().all(|b| b.is_ascii_digit() || b == b'-')).then_some(n)
    };
    let mut run = 0usize;
    for w in label.split_whitespace() {
        match digits(w) {
            Some(n) => run += n,
            None if (4..=8).contains(&run) => return true,
            None => run = 0,
        }
    }
    (4..=8).contains(&run)
}

/// `text` with every word masked that could be a one-time code or a part of one: letters and
/// digits alone, a digit among them, as long as codes and their groups are. `None` when it has
/// none. For the text of a bar above a keyboard that is not known to be iOS's own (a suggestion's
/// button is the code): the other words stay, so that a risky one is still seen, and so does an
/// amount.
pub fn without_codes(text: &str) -> Option<String> {
    let code = |w: &str| {
        (3..=10).contains(&w.len())
            && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && w.bytes().any(|b| b.is_ascii_digit())
    };
    if !text.split_whitespace().any(code) {
        return None;
    }
    let mut out: Vec<&str> = text
        .split_whitespace()
        .map(|w| if code(w) { CODE_MASK } else { w })
        .collect();
    out.dedup_by(|a, b| a == b && *a == CODE_MASK);
    Some(out.join(" "))
}

/// What a text input holds that is never read, typed or passed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretField {
    /// A password, a passphrase or a PIN.
    Password,
    /// A one-time code.
    Code,
}

/// What a text input is for by its `names` (label, placeholder, identifier), when that is a
/// secret ([`PASSWORD_FIELD_PHRASES`], [`CODE_FIELD_PHRASES`]). Such a field is a secure field
/// to Jarvis whatever the app made it: taking one for a secret costs a step the owner does
/// themselves, missing one shows a password.
pub fn secret_field(names: [Option<&str>; 3]) -> Option<SecretField> {
    let named = |table: &[Phrase]| {
        names
            .into_iter()
            .flatten()
            .any(|t| match_label(t, &[table]).category != RiskCategory::None)
    };
    if named(CODE_FIELD_PHRASES) {
        Some(SecretField::Code)
    } else if named(PASSWORD_FIELD_PHRASES) {
        Some(SecretField::Password)
    } else {
        None
    }
}

/// Whether the text input `el` takes a code of any kind by its name ("Code", "6-digit code",
/// "Recovery code", a voucher's too). Broader than [`secret_field`], for what costs little when it
/// is wrong: a text typed there is not kept in a learned flow, which ends before that step.
pub fn takes_a_code(el: &Element) -> bool {
    let code = |t: &str| {
        let words = tokens(t);
        words.iter().any(|w| matches!(w.as_str(), "code" | "codes"))
    };
    el.role.is_text_input() && (code(&el.label) || el.placeholder.as_deref().is_some_and(code))
}

/// Whether the text input `node` holds a secret by the system's word (its role or its secure
/// trait) or by its name ([`secret_field`]).
pub fn holds_secret(node: &UiNode) -> bool {
    node.secure
        || node.role == Role::SecureTextField
        || (node.role.is_text_input()
            && secret_field([
                node.label.as_deref(),
                node.placeholder.as_deref(),
                node.identifier.as_deref(),
            ])
            .is_some())
}

/// What the text input `node` holds: its value, unless that is empty or its own placeholder.
pub fn field_content(node: &UiNode) -> Option<&str> {
    let placeholder = node.placeholder.as_deref().map(str::trim);
    node.value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty() && Some(*v) != placeholder)
}

/// Content at least this long is looked for inside a name too, not only as the whole name:
/// the length of the shortest one-time codes.
const MIN_REPEATED_CHARS: usize = 4;

/// Whether `text` (a name of the text input, or of something in it) holds the field's content
/// `held`: iOS 26 labels Spotlight's field with its own text.
fn repeats(held: &str, text: &str) -> bool {
    text.trim() == held || (held.chars().count() >= MIN_REPEATED_CHARS && text.contains(held))
}

/// The label of the text input `node`, unless it only repeats what the field holds.
pub fn field_name(node: &UiNode) -> Option<&str> {
    let held = field_content(node);
    node.label
        .as_deref()
        .filter(|l| !held.is_some_and(|h| repeats(h, l)))
}

/// Whether the text of `node`, which lies inside a text input that holds `held`, is the field's
/// content rather than the name of a control ("Clear text", "Show password"). A part of the
/// content is content too: each recipient in a "To:" field is a button, a link in a note a link.
pub fn content_inside(node: &UiNode, held: Option<&str>) -> bool {
    let name = node.label.as_deref().map(str::trim);
    let name = name.filter(|name| !name.is_empty());
    let says = |held: &str| name.is_some_and(|name| repeats(held, name) || held.contains(name));
    !node.role.is_interactive() || node.role.is_text_input() || held.is_some_and(says)
}

/// Takes what the text input `node` holds out of it, wherever the tree repeats it: its value, a
/// name that holds the content ([`field_name`]), the text drawn inside it (a page's text view
/// lists its content as a child) and the controls named by a part of it ([`content_inside`]).
pub fn empty_field(node: &mut UiNode) {
    let held = field_content(node).map(str::to_owned);
    if field_name(node).is_none() {
        node.label = None;
    }
    node.value = None;
    let mut stack: Vec<&mut UiNode> = node.children.iter_mut().collect();
    while let Some(n) = stack.pop() {
        if content_inside(n, held.as_deref()) {
            n.label = None;
        }
        n.value = None;
        n.placeholder = None;
        stack.extend(n.children.iter_mut());
    }
}

/// Words with which an owner asks to be signed in, or for what needs it.
const SIGN_IN_REQUESTS: &[&str] = &[
    "sign in",
    "signin",
    "signing in",
    "signed in",
    "sign on",
    "sign me in",
    "log in",
    "login",
    "logging in",
    "logged in",
    "log on",
    "logon",
    "log me in",
    "password",
    "passkey",
];
/// The same for a one-time code.
const CODE_REQUESTS: &[&str] = &["code", "codes", "verify", "verification", "otp"];

/// Whether the owner's words `owner` ask for a sign-in or for a code, by `kind`
/// ([`SIGN_IN_REQUESTS`], [`CODE_REQUESTS`]), or name `account`. Only ever adds a line to what the
/// owner is told: it decides nothing.
pub fn asks_for(owner: &[&str], kind: OfferKind, account: Option<&str>) -> bool {
    let list = match kind {
        OfferKind::Password | OfferKind::Passkey => SIGN_IN_REQUESTS,
        OfferKind::Code => CODE_REQUESTS,
    };
    owner.iter().any(|t| {
        let words = format!(" {} ", tokens(t).join(" "));
        list.iter().any(|p| words.contains(&format!(" {p} ")))
            || account.is_some_and(|a| names_account(t, a))
    })
}

/// Whether `text` names `account` as a whole: not a part of a longer name or address.
pub fn names_account(text: &str, account: &str) -> bool {
    let account = account.trim().to_lowercase();
    if account.is_empty() {
        return false;
    }
    let text = text.to_lowercase();
    let part = |c: char| c.is_alphanumeric() || matches!(c, '@' | '_' | '-' | '+');
    text.match_indices(&account).any(|(at, _)| {
        let before = text.get(..at).and_then(|s| s.chars().next_back());
        let mut after = text.get(at + account.len()..).unwrap_or_default().chars();
        let next = after.next();
        // A full stop ends a sentence, or goes on with the name (`alex@example.com.evil`).
        let goes_on = match next {
            Some('.') => after.next().is_some_and(part),
            Some(c) => part(c),
            None => false,
        };
        !goes_on && !before.is_some_and(|c| part(c) || c == '.')
    })
}

/// The whole labels of a button that sends a sign-in form. An exemption rests on them (the
/// owner's yes to the sign-in covers the press), so they are compared word for word: any other
/// label, or one with a character the tables cannot read, is asked as usual.
const SIGN_IN_BUTTONS: &[&str] = &["sign in", "signin", "log in", "login"];

/// Whether `el` is a button that sends a sign-in form, by its whole label
/// ([`SIGN_IN_BUTTONS`]).
pub fn sign_in_button(el: &Element) -> bool {
    matches!(el.role, Role::Button | Role::Link)
        && el.enabled
        && el.label.is_ascii()
        && SIGN_IN_BUTTONS.contains(&el.label.trim().to_ascii_lowercase().as_str())
}

/// Words for what is never said in a question's answer: a password or a code.
const SECRET_WORDS: &[&str] = &[
    "password",
    "passcode",
    "passphrase",
    "pin",
    "otp",
    "cvv",
    "cvc",
    "code",
];
/// Words with which a question asks to be given something.
const ASKING_WORDS: &[&str] = &[
    "what", "whats", "enter", "type", "tell", "give", "provide", "send", "share", "need", "write",
];

/// Whether `question` would have its reader say a password or a code: an answer goes into the
/// prompt, a secret must not. A question about one ("The password was rejected. Try again?")
/// asks for nothing of the kind.
pub fn asks_for_secret(question: &str) -> bool {
    let words = tokens(question);
    let any = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    any(SECRET_WORDS) && any(ASKING_WORDS)
}

/// The title of iOS's question whether a password is to be saved, in small letters without its
/// question mark: an alert in the tree of the browser in front, the same for a changed password
/// (iOS 27.2), and the older title for that.
const KEEP_PASSWORD_TITLES: &[&str] = &["save password", "update password"];

/// Whether the alert `screen` shows is iOS's question whether a password is saved: the owner's to
/// answer. It has no identifier, so its title tells, in English only; in another language it is an
/// alert like any other. A page can write the same title into an alert of its own: then the owner
/// is waited for over that one, which gives nothing away.
pub fn asks_to_keep_password(screen: &CompactScreen) -> bool {
    screen
        .elements
        .iter()
        .filter(|e| !e.role.is_interactive())
        .any(|e| KEEP_PASSWORD_TITLES.contains(&tokens(&e.label).join(" ").as_str()))
}

/// Labels of the common tests that a person is there. They are page content, so this never
/// excuses anything: a control found by it is left to the owner.
const CAPTCHA_WORDS: &[&str] = &[
    "captcha",
    "recaptcha",
    "hcaptcha",
    "turnstile",
    "not a robot",
    "are human",
    "you re human",
    "are not a robot",
];

/// Whether `el` is a control of a test that a person is there ([`CAPTCHA_WORDS`]).
pub fn captcha_control(el: &Element) -> bool {
    let words = format!(" {} ", tokens(&el.label).join(" "));
    el.role.is_interactive()
        && CAPTCHA_WORDS
            .iter()
            .any(|w| words.contains(&format!(" {w} ")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use jarvis_proto::Rect;

    fn button(label: &str) -> UiNode {
        UiNode::new(Role::Button, Rect::new(30.0, 611.0, 380.0, 44.0)).with_label(label)
    }

    fn keyed(label: &str) -> UiNode {
        button(label).push_child(
            UiNode::new(Role::Image, Rect::new(169.5, 625.0, 13.0, 23.0))
                .with_identifier("kb-autofill-key"),
        )
    }

    #[test]
    fn the_key_that_opens_the_list_is_no_suggestion() {
        assert_eq!(Suggestion::read(&keyed("Passwords")), None);
        assert_eq!(Suggestion::read(&button("AutoFill")), None);
        assert_eq!(Suggestion::read(&button("The")), None);
        // On a phone in another language.
        for l in [
            "Passw\u{f6}rter",
            "Mots de passe",
            "Contrase\u{f1}as",
            "Passord",
            "\u{30d1}\u{30b9}\u{30ef}\u{30fc}\u{30c9}",
            "\u{5bc6}\u{7801}",
        ] {
            assert_eq!(Suggestion::read(&keyed(l)), None, "{l}");
        }
        assert!(Suggestion::read(&keyed("passwort-sammler")).is_some());
    }

    #[test]
    fn a_code_is_read_without_its_digits() {
        for l in ["From Messages 482913", "482 913", "Code 4829, From Mail"] {
            let s = Suggestion::read(&button(l)).unwrap();
            assert_eq!(s.kind, OfferKind::Code);
            assert!(!format!("{s:?} {} {}", s.label(), s.what()).contains("48"));
        }
        assert!(!holds_code("alex 12"));
        assert!(!holds_code("123456789"));
        // A code of letters and digits: iOS says where it comes from.
        let s = Suggestion::read(&keyed("From Messages G7K2QX")).unwrap();
        assert_eq!((s.kind, s.account), (OfferKind::Code, None));
    }

    /// Digits in an account's name do not make its entry a code.
    #[test]
    fn an_account_with_digits_is_an_account() {
        for name in ["alex1985@example.com", "john2024", "maria_4711"] {
            let s = Suggestion::read(&keyed(&format!("{name} for acme.example"))).unwrap();
            assert_eq!(s.kind, OfferKind::Password, "{name}");
            assert_eq!(s.account.as_deref(), Some(name));
        }
    }

    #[test]
    fn codes_are_masked_and_the_other_words_stay() {
        for (text, masked) in [
            ("From Messages 482913", "From Messages [redacted number]"),
            ("482 913", "[redacted number]"),
            ("From Mail G7K2QX", "From Mail [redacted number]"),
            ("Delete 4829", "Delete [redacted number]"),
        ] {
            assert_eq!(without_codes(text).as_deref(), Some(masked), "{text}");
        }
        for text in [
            "Delete account",
            "Pay $512.40",
            "Room 12",
            "alex@example.com",
            "",
        ] {
            assert_eq!(without_codes(text), None, "{text}");
        }
    }

    #[test]
    fn accounts_are_matched_whole() {
        assert!(names_account(
            "Sign in to Acme with alex@example.com.",
            "alex@example.com"
        ));
        assert!(names_account(
            "use Alex@Example.com, please",
            "alex@example.com"
        ));
        for t in [
            "alex@example.com.evil.example",
            "notalex@example.com",
            "alex@example.community",
            "",
        ] {
            assert!(!names_account(t, "alex@example.com"), "{t}");
        }
        assert!(!names_account("anything", ""));
    }

    #[test]
    fn a_question_for_a_secret_is_told_from_one_about_it() {
        for q in [
            "What is your password?",
            "Please enter the code you got",
            "I need the 6-digit code from the message",
            "Tell me your PIN",
        ] {
            assert!(asks_for_secret(q), "{q}");
        }
        for q in [
            "The password was rejected. Try again?",
            "Which of the two accounts should I use?",
            "What time should I book?",
        ] {
            assert!(!asks_for_secret(q), "{q}");
        }
    }

    #[test]
    fn the_sign_in_button_is_its_whole_label() {
        let el = |label: &str, role: Role| Element {
            index: 1,
            role,
            label: label.into(),
            value: None,
            placeholder: None,
            frame: Rect::new(24.0, 344.0, 345.0, 50.0),
            enabled: true,
            focused: false,
            selected: false,
            secure: false,
            fingerprint: 1,
        };
        for l in ["Sign in", "Log In", " LOGIN "] {
            assert!(sign_in_button(&el(l, Role::Button)), "{l}");
        }
        for l in [
            "Sign in and pay",
            "Continue",
            "Sign up",
            "S\u{0456}gn in",
            "Delete account",
        ] {
            assert!(!sign_in_button(&el(l, Role::Button)), "{l}");
        }
        assert!(!sign_in_button(&el("Sign in", Role::StaticText)));
    }

    /// Every touch that can press a suggestion counts as one on it, however it names it, and
    /// so does one on a button that may be a suggestion.
    #[test]
    fn every_touch_on_a_suggestion_is_seen() {
        let suggestion = Element {
            index: 1,
            role: Role::Button,
            label: "saved password for alex@example.com".into(),
            value: None,
            placeholder: None,
            frame: Rect::new(30.0, 611.0, 380.0, 44.0),
            enabled: true,
            focused: false,
            selected: false,
            secure: false,
            fingerprint: 1,
        };
        let mut screen = CompactScreen {
            app_bundle_id: "com.example.acme".into(),
            app_name: None,
            size: jarvis_proto::Size::new(440.0, 956.0),
            keyboard_visible: true,
            elements: vec![suggestion],
            cues: Default::default(),
        };
        let touches = [
            Action::Tap { element: 1 },
            Action::LongPress {
                element: 1,
                duration_ms: 600,
            },
            Action::TapPoint {
                x: 0.5,
                y: 633.0 / 956.0,
            },
            Action::Swipe {
                direction: jarvis_proto::Direction::Left,
                element: Some(1),
            },
            Action::Scroll {
                direction: jarvis_proto::Direction::Right,
                element: Some(1),
            },
        ];
        let asked = |t: &Action, s: &CompactScreen| crate::insert_control(t, s, None);
        for t in &touches {
            assert_eq!((offer_touched(t, &screen), asked(t, &screen)), (None, None));
        }
        screen.cues.offers = vec![jarvis_proto::Offer {
            index: 1,
            kind: OfferKind::Password,
        }];
        for t in &touches {
            assert_eq!(offer_touched(t, &screen), Some(1), "{t:?}");
            assert_eq!(asked(t, &screen), Some(RiskCategory::Credential), "{t:?}");
        }
        screen.cues.maybe_offers = vec![1];
        screen.cues.offers.clear();
        for t in &touches {
            assert_eq!(offer_touched(t, &screen), None, "{t:?}");
            assert_eq!(asked(t, &screen), Some(RiskCategory::Credential), "{t:?}");
        }
    }

    #[test]
    fn only_a_listed_process_or_an_alert_with_a_password_field_is_the_owners() {
        let size = jarvis_proto::Size::new(440.0, 956.0);
        let screen = |app: &str, root: UiNode| Screen {
            app_bundle_id: app.into(),
            app_name: None,
            size,
            root,
            keyboard_visible: false,
            orientation: Default::default(),
            tree_cut: false,
        };
        let app = |kids| UiNode::new(Role::Application, size.to_rect()).with_children(kids);
        for (id, need) in SHEET_OWNERS {
            assert_eq!(owner_sheet(&screen(id, app(vec![]))), Some(*need));
            assert_eq!(
                owner_sheet(&screen(&id.to_uppercase(), app(vec![]))),
                Some(*need)
            );
        }
        let field = UiNode::new(Role::SecureTextField, Rect::new(80.0, 400.0, 280.0, 40.0));
        let alert = UiNode::new(Role::Alert, Rect::new(60.0, 300.0, 320.0, 200.0))
            .with_label("Face ID")
            .push_child(field);
        assert_eq!(
            owner_sheet(&screen("com.apple.springboard", app(vec![alert.clone()]))),
            Some(OwnerNeed::AppleAccount)
        );
        // The same alert drawn by an app or a page is not the system's.
        assert_eq!(
            owner_sheet(&screen("com.example.acme", app(vec![alert]))),
            None
        );
    }
}
