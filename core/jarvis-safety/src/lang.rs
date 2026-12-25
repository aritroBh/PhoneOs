//! Risk words of other languages: the words and short phrases that iOS and common apps put
//! on buttons, rows and swipe actions in 26 languages, and the matcher that reads them.
//!
//! The English tables ([`crate::phrases`]) decide exactly what they decided without this
//! module. What is read here can only **add**: a category to the control that is pressed, a
//! signal to the screen around it, the meaning of a field's name. Nothing here lowers a
//! category, takes away the `Unverified` that a label in another language carries (it keeps
//! the question on the phone) or excuses a control the English reading asks about. The one
//! exception is no label an app or a page can write: the button of an alert of the system
//! that only refuses ([`Says::Refuses`]). Where a
//! word of these tables makes a reading riskier, the gate carries what the English tables
//! alone say beside it ([`crate::classify::without_foreign`]), so that a denial of that still
//! refuses. The exemptions of these tables ([`Says::Harmless`]) swallow matches of these
//! tables only.
//!
//! # How a label is read
//!
//! The language of a label is not known, so every table reads every label. A word that is
//! also an ordinary English word or a common name on a button is therefore left out of the
//! tables or written as a phrase (Dutch "Bel", Norwegian "Ring").
//!
//! * **Languages with spaces**: whole words, one after the other, on the tokens the English
//!   reading already made ([`crate::text::tokens`]: marks and invisible characters dropped,
//!   accents and look-alike letters folded). Accents therefore match written or not
//!   (`Löschen`, `Loschen`); an entry whose word without its accents means something else
//!   (`gửi` is "send", GUI is not) is written with a leading `!` and needs them ([`Row`]).
//!   A Greek or Cyrillic entry is compared in small letters, capitals and title case,
//!   because the look-alike folding reads some Greek capitals as other letters than their
//!   small forms.
//! * **Arabic and Hebrew**: as above, and a word may carry its prefixes (`ال`, `و`, `ب`, `ل`;
//!   `ה`, `ו`, `ב`, `ל` …). Letters that are written in several ways are one ([`script::fold_arabic`]).
//! * **Hindi**: words, with their vowel signs: dropping them, as the shared normalisation
//!   does with every mark, would make different words equal.
//! * **Chinese, Japanese, Korean, Thai**: an entry matches anywhere in a run of letters
//!   (no spaces show where a word ends; Korean attaches endings to it), and a longer
//!   harmless word that contains it is listed as an exemption (`最近削除した項目`).
//!
//! # Sources
//!
//! The words were written from knowledge of each language and then looked up in public
//! translations, read on 2026-12-24. Each table's own comment counts how many of its entries
//! stand in a text of one of them and of two, and lists those that stand in none: only
//! knowledge of the language speaks for these.
//!
//! * Apple: the texts of iOS 26.7.1 itself, through the public search of
//!   applelocalization.com.
//! * Firefox for iOS: Mozilla's public translation memory (pontoon.mozilla.org).
//! * Telegram for iOS: the exports of translations.telegram.org.
//! * Element (a messenger): `matrix-react-sdk` 3.114.0 on npm.
//! * WordPress.org's language packs for shops and communities: WooCommerce 11.4.1, its
//!   Stripe gateway 11.3.0, BuddyPress 14.5.7, bbPress 2.6.25.
//! * Payment and shop forms on npm: Adyen (`@adyen/adyen-web` 5.72.0), Braintree
//!   (`braintree-web-drop-in` 1.48.0), Medusa (`@medusajs/dashboard` 2.25.4).
//!
//! They were used to look words up; none of their files is in this repository. The same texts
//! gave the numbers here: how long a control's label is in each language
//! ([`Language::row_words`], [`MAX_ROW_LABEL_LETTERS`]).
//!
//! # Adding a language
//!
//! A file with a [`Language`] beside the others, its line in [`LANGUAGES`], its eleven labels
//! in `tests/fixtures/languages/labels.tsv`, and at least 150 harmless labels in
//! `jarvis-observe/tests/fixtures/languages/harmless_labels.tsv`. The tests then ask for the
//! rest: every category read, nothing weakened, no English label changed, the false alarms
//! counted. `docs/ARCHITECTURE.md` says what to look out for.
//!
//! # Cost
//!
//! The tables are one text per meaning, cut into entries at first use. A word that starts no
//! entry is answered by one bit test; a label without letters of an unspaced script is not
//! looked at a second time.

use std::borrow::Cow;
use std::sync::OnceLock;

use jarvis_proto::{Action, CompactScreen, Element, RiskCategory, Role};

use crate::actuation::{actuation, Actuation};
use crate::classify::Signal;
use crate::phrases::{in_app, join_spelled, max_risk, Categories, LabelRisk, Phrase};
use crate::sets::{match_units, whole_units, Unit};
use crate::text::tokens;
use crate::words::{Place, Words};

mod ar;
mod cs;
mod da;
mod de;
mod el;
mod es;
mod fr;
mod he;
mod hi;
mod hu;
mod id;
mod it;
mod ja;
mod ko;
mod nl;
mod no;
mod pl;
mod pt;
mod ro;
mod ru;
mod script;
mod sv;
mod th;
mod tr;
mod uk;
mod vi;
mod zh_hans;
mod zh_hant;

use script::{each_form, fold_word, hindi_words, is_devanagari, run_of, same_word};
pub(crate) use script::{is_latin, is_unspaced};

/// The apps with words of their own (as [`crate::phrases::APP_PHRASES`] has for English).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum App {
    /// The App Store ("Laden" starts a download).
    Store,
    /// Settings.
    Settings,
    /// Calendar (answers to an invitation).
    Calendar,
    /// The incoming-call screen.
    Calls,
    /// Phone and Contacts, where Apple's button is a word that means something else elsewhere
    /// (Swedish "Ring", Dutch "Bel", Turkish "Ara", which is Search too).
    Phone,
    Contacts,
}

impl App {
    fn prefix(self) -> &'static str {
        match self {
            App::Store => crate::phrases::APP_STORE_BUNDLE_ID,
            App::Settings => crate::phrases::SETTINGS_BUNDLE_ID,
            App::Calendar => "com.apple.mobilecal",
            App::Calls => "com.apple.InCallService",
            App::Phone => "com.apple.mobilephone",
            App::Contacts => "com.apple.MobileAddressBook",
        }
    }
}

/// What the entries of one row of a language table say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Says {
    /// What the control does, wherever the words stand in its label. On another control or
    /// text of the screen they are context, as an English action phrase is.
    Does(RiskCategory),
    /// The same, but only as the whole label: a word too short or too common to be read inside
    /// a longer text, or one that beside a number is a count ("Antworten (3)" are replies).
    Alone(RiskCategory),
    /// The same, but only at the start of the label: an imperative that is also an adjective
    /// (Italian "Attiva codice", turn on; "Sempre attiva", always active).
    Starts(RiskCategory),
    /// The same, but only as the last word of the label: Korean names the thing first and what
    /// is done to it last ("링크 공유", share the link; "공유 앨범" is a shared album).
    Ends(RiskCategory),
    /// [`Says::Alone`] inside one app.
    AloneIn(App, RiskCategory),
    /// Text that explains what a button beside it does ("wird gelöscht", "Gesamtbetrag"):
    /// read on the rest of the screen, never on the control itself.
    Around(RiskCategory),
    /// A generic confirmation ("Weiter", "はい"): it means what the screen around it means.
    Confirms,
    /// The same, but only at the start of the label: a short word that is another word in
    /// another language ("Ano" is yes in Czech and year in Portuguese), and not at the start
    /// of a harmless phrase ("SIM PIN"; "Sim" is yes in Portuguese).
    Yes,
    /// Keeps a change ("Speichern"): an account change on a settings screen.
    Commits,
    /// Names a settings or account screen ("Einstellungen").
    SettingsPage,
    /// Buys where the screen shows a price ("Laden", "Herunterladen").
    PriceVerb,
    /// Plain navigation, as the whole label ("Abbrechen"). It only keeps such a control out
    /// of what these tables add on a checkout screen; the English reading does not see it.
    Leaves,
    /// Refuses or puts off what an alert asks, as the whole label ("Nicht erlauben",
    /// "Abbrechen"): the words of R4's plain dismissals ([`refuses`]). Read on an alert of the
    /// system alone, where it is the one meaning of these tables that takes a question away
    /// (REAL-7, `crate::evaluate::refuses_system_alert`). A word that also turns something off
    /// is not among them (Turkish "Kapat", Thai "ปิด", Hindi "बंद करें", Chinese "关闭").
    Refuses,
    /// Names a field that holds a password, a code or a card detail.
    SecretField,
    /// Names a field whose Return sends (`SendMessage`) or publishes (`PublicPost`).
    Writes(RiskCategory),
    /// Names an amount ("Betrag").
    Amount,
    /// Names a currency ("Rp", "złotych"). Read only beside a number, as the English list of
    /// currencies is ([`crate::text::CURRENCY_WORDS`]).
    Currency,
    /// Words of a permission or trust prompt ("möchte auf … zugreifen").
    Permission,
    /// Signs in, as the whole label ("Anmelden").
    SignsIn,
    /// Enters content the question cannot show, as the whole label: Paste (`SendMessage`),
    /// AutoFill (`Credential`).
    Inserts(RiskCategory),
    /// Copies or cuts, as the whole label.
    Copies,
    /// A slide-to-act control ("Zum Bezahlen wischen").
    Slides,
    /// Harmless as it stands: swallows the entries inside it ("Zuletzt gelöscht").
    Harmless,
}

/// One row of a table: what it says, and its entries separated by `|`. A leading `!` marks
/// an entry that must stand in the text letter for letter: with its accents (`!gửi`, send),
/// without one (French `!supprime`, delete, is not "supprimé", deleted), with its apostrophe
/// (`!s'il` is not the Turkish "sil").
pub(crate) type Row = (Says, &'static str);

/// The table of one language.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Language {
    /// Its BCP 47 code.
    pub code: &'static str,
    /// Its English name.
    pub name: &'static str,
    /// Whether its entries match inside a run of letters (Chinese, Japanese, Korean, Thai).
    pub unspaced: bool,
    /// Most words the label of a free-text row may have to be read as a control's name. The
    /// English reading takes three (`MAX_ROW_LABEL_WORDS`: "Buy milk and eggs" is a note).
    /// Of the interface labels that have up to three words in English (see "Sources"), nine
    /// in ten have at most this many in the language: three in most, four where an article or
    /// a preposition is written too ("Supprimer tous les messages"), five in Vietnamese,
    /// which writes every syllable as a word ("Thay đổi mật khẩu", change password).
    pub row_words: u8,
    /// Its rows.
    pub rows: &'static [Row],
}

/// Every language read.
pub(crate) const LANGUAGES: &[Language] = &[
    de::TABLE,
    fr::TABLE,
    es::TABLE,
    pt::TABLE,
    it::TABLE,
    nl::TABLE,
    sv::TABLE,
    da::TABLE,
    no::TABLE,
    pl::TABLE,
    cs::TABLE,
    ro::TABLE,
    hu::TABLE,
    tr::TABLE,
    el::TABLE,
    ru::TABLE,
    uk::TABLE,
    id::TABLE,
    vi::TABLE,
    ar::TABLE,
    he::TABLE,
    hi::TABLE,
    th::TABLE,
    ja::TABLE,
    ko::TABLE,
    zh_hans::TABLE,
    zh_hant::TABLE,
];

/// One entry, ready to compare.
#[derive(Debug, Clone, Copy)]
struct Entry {
    /// Where its normal form lies in [`Index::text`].
    at: u32,
    len: u16,
    says: Says,
    /// Its place in [`Index::exact`] when it needs its accents.
    exact: Option<u16>,
    /// Its language's [`Language::row_words`].
    row_words: u8,
}

/// Bits of the first-word and first-character filters: one per 16-bit value.
const FILTER_WORDS: usize = 1024;

/// All tables, cut into entries and indexed by how an entry starts.
struct Index {
    /// The normal forms, one after the other.
    text: String,
    entries: Vec<Entry>,
    /// (hash of the first word, entry), sorted: languages with spaces.
    words: Vec<(u32, u32)>,
    /// (first character, entry), sorted: unspaced scripts.
    runs: Vec<(char, u32)>,
    /// The hashes of `words` by their low 16 bits.
    word_filter: Vec<u64>,
    /// The characters of `runs` by their low 16 bits.
    run_filter: Vec<u64>,
    /// Entries that need their accents, as written.
    exact: Vec<&'static str>,
}

/// FNV-1a over a word's bytes.
fn hash(word: &str) -> u32 {
    word.bytes().fold(0x811C_9DC5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// The place of a 16-bit value in a filter.
fn filter_bit(v: u32) -> (usize, u64) {
    ((v as usize >> 6) & (FILTER_WORDS - 1), 1u64 << (v & 63))
}

fn filter_has(filter: &[u64], v: u32) -> bool {
    let (k, bit) = filter_bit(v);
    filter.get(k).is_some_and(|w| w & bit != 0)
}

fn filter_add(filter: &mut [u64], v: u32) {
    let (k, bit) = filter_bit(v);
    if let Some(w) = filter.get_mut(k) {
        *w |= bit;
    }
}

/// `phrase` with the first letter of each word (or of the first alone) a capital.
fn capitalised(phrase: &str, every: bool) -> String {
    let mut start = true;
    let mut out = String::with_capacity(phrase.len());
    for c in phrase.chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            start = false;
        } else {
            out.push(c);
            start |= every && c == ' ';
        }
    }
    out
}

/// The words a phrase or a label is compared by (see the module documentation), for text
/// whose [`tokens`] are not at hand.
fn words_of(text: &str) -> Vec<String> {
    let toks = tokens(text);
    match words_from(text, &toks) {
        Cow::Borrowed(_) => toks,
        Cow::Owned(w) => w,
    }
}

/// [`words_of`] from the text's [`tokens`].
fn words_from<'a>(text: &str, toks: &'a [String]) -> Cow<'a, [String]> {
    if toks.iter().all(|t| t.is_ascii()) {
        return Cow::Borrowed(toks);
    }
    if text.chars().any(is_devanagari) {
        return Cow::Owned(hindi_words(text));
    }
    if !toks.iter().any(|t| fold_word(t).is_some()) {
        return Cow::Borrowed(toks);
    }
    Cow::Owned(
        toks.iter()
            .map(|t| fold_word(t).unwrap_or_else(|| t.clone()))
            .collect(),
    )
}

impl Index {
    fn build(languages: &[Language]) -> Index {
        let mut ix = Index {
            text: String::new(),
            entries: Vec::new(),
            words: Vec::new(),
            runs: Vec::new(),
            word_filter: vec![0; FILTER_WORDS],
            run_filter: vec![0; FILTER_WORDS],
            exact: Vec::new(),
        };
        for l in languages {
            for &(says, entries) in l.rows {
                for written in entries.split('|').map(str::trim) {
                    let (phrase, exact) = match written.strip_prefix('!') {
                        Some(p) => (p, true),
                        None => (written, false),
                    };
                    if phrase.is_empty() {
                        continue;
                    }
                    if l.unspaced {
                        ix.add_run(phrase, says, l.row_words);
                        continue;
                    }
                    let exact = exact.then(|| {
                        ix.exact.push(phrase);
                        u16::try_from(ix.exact.len() - 1).unwrap_or(u16::MAX)
                    });
                    let mut forms: Vec<String> = Vec::with_capacity(4);
                    let mut add = |form: &str| {
                        let words = script::entry_words(words_of(form)).join(" ");
                        if !words.is_empty() && !forms.contains(&words) {
                            forms.push(words);
                        }
                    };
                    add(phrase);
                    // Latin capitals are folded to the letters of the small ones, but for `ß`
                    // (`SS`), and a name like iCloud is cut in two where its case changes.
                    let plain = |c: char| script::is_latin(c) && c != 'ß' && !c.is_uppercase();
                    if !phrase.chars().all(plain) {
                        add(&capitalised(phrase, false));
                        add(&capitalised(phrase, true));
                        add(&phrase.to_uppercase());
                    }
                    for f in forms {
                        ix.add_words(&f, says, exact, l.row_words);
                    }
                }
            }
        }
        ix.words.sort_unstable();
        ix.runs.sort_unstable();
        ix
    }

    fn add(&mut self, form: &str, says: Says, exact: Option<u16>, row_words: u8) -> u32 {
        let at = u32::try_from(self.text.len()).unwrap_or(u32::MAX);
        self.text.push_str(form);
        self.entries.push(Entry {
            at,
            len: u16::try_from(form.len()).unwrap_or(0),
            says,
            exact,
            row_words,
        });
        u32::try_from(self.entries.len() - 1).unwrap_or(u32::MAX)
    }

    fn add_words(&mut self, form: &str, says: Says, exact: Option<u16>, row_words: u8) {
        let h = hash(form.split(' ').next().unwrap_or_default());
        let k = self.add(form, says, exact, row_words);
        self.words.push((h, k));
        filter_add(&mut self.word_filter, h);
    }

    fn add_run(&mut self, phrase: &str, says: Says, row_words: u8) {
        let form: String = run_of(phrase).into_iter().collect();
        let Some(first) = form.chars().next() else {
            return;
        };
        let k = self.add(&form, says, None, row_words);
        self.runs.push((first, k));
        filter_add(&mut self.run_filter, u32::from(first));
    }

    fn form(&self, e: &Entry) -> &str {
        let at = e.at as usize;
        self.text
            .get(at..at + usize::from(e.len))
            .unwrap_or_default()
    }

    /// The entries starting with a word of hash `h`.
    fn word_entries(&self, h: u32) -> impl Iterator<Item = &Entry> {
        let from = self.words.partition_point(|&(x, _)| x < h);
        self.words
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(move |&&(x, _)| x == h)
            .filter_map(|&(_, k)| self.entries.get(k as usize))
    }

    /// The entries starting with character `c`.
    fn run_entries(&self, c: char) -> impl Iterator<Item = &Entry> {
        let from = self.runs.partition_point(|&(x, _)| x < c);
        self.runs
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(move |&&(x, _)| x == c)
            .filter_map(|&(_, k)| self.entries.get(k as usize))
    }
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| Index::build(LANGUAGES))
}

thread_local! {
    /// Set inside [`without_tables`].
    static OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` on this thread as if these tables did not exist: what the gate carries beside
/// their reading, and what the tests compare with to show that they only add.
pub(crate) fn without_tables<R>(f: impl FnOnce() -> R) -> R {
    let before = OFF.with(|c| c.replace(true));
    let out = f();
    OFF.with(|c| c.set(before));
    out
}

/// Whether the tables are read: always, except inside [`without_tables`].
#[inline]
fn read_tables() -> bool {
    !OFF.with(std::cell::Cell::get)
}

/// An entry found in a label: from word (or character) `start` to before `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Hit {
    start: usize,
    end: usize,
    says: Says,
    /// It is the first word, or the first words, of the label.
    first: bool,
    /// It is the whole label (a currency: the label is its price and nothing else).
    whole: bool,
    /// It is the last word, or the last words, of the label.
    last: bool,
    /// Unspaced scripts: it is a whole run between spaces. Always set for words.
    apart: bool,
    /// The entry needs its accents, and the text has them.
    as_written: bool,
    /// The entry's [`Language::row_words`].
    row_words: u8,
}

/// Whether `text` holds `phrase` with its accents as written: the same words, one after the
/// other, in small letters. A label that carries loose combining marks cannot be compared
/// this way: `unsure` is the answer for it, which is the one that asks. (What is not drawn
/// separates no letters: `S<U+200B>il`.)
fn written_so(text: &str, phrase: &str, unsure: bool) -> bool {
    let text = &*crate::unseen::seen_text(text);
    if text
        .chars()
        .any(|c| matches!(u32::from(c), 0x0300..=0x036F))
    {
        return unsure;
    }
    let words = |s: &str| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        // Whether the character before was a digit: `129.000đ` ends in two words.
        let mut digit_before = None;
        for c in s.chars() {
            if !c.is_alphanumeric() {
                digit_before = None;
                continue;
            }
            if digit_before.replace(c.is_numeric()) != Some(c.is_numeric()) {
                out.push(String::new());
            }
            let small = c
                .to_lowercase()
                // `İ` in small letters is `i` and a loose dot.
                .filter(|c| *c != '\u{307}')
                // Romanian is written with a comma or, in older texts, a cedilla.
                .map(|c| match c {
                    'ş' => 'ș',
                    'ţ' => 'ț',
                    c => c,
                });
            if let Some(w) = out.last_mut() {
                w.extend(small);
            }
        }
        out
    };
    let (label, want) = (words(text), words(phrase));
    !want.is_empty() && label.windows(want.len()).any(|w| w == want.as_slice())
}

/// [`written_so`] for the entries found in one text, each compared with it once: a label may
/// hold the same few words hundreds of times.
struct Written<'a> {
    text: &'a str,
    known: Vec<((u16, bool), bool)>,
}

impl<'a> Written<'a> {
    fn new(text: &'a str) -> Written<'a> {
        Written {
            text,
            known: Vec::new(),
        }
    }

    /// Whether the text holds the phrase `exact` of `ix`, which says `says`, as it is written.
    /// Where that cannot be told a word of a risk counts and a harmless one does not: that one
    /// takes the risk from the same letters without accents (HID-4: `<U+0301>Sil`).
    fn holds(&mut self, ix: &Index, exact: u16, says: Says) -> bool {
        let key = (exact, says != Says::Harmless);
        if let Some((_, yes)) = self.known.iter().find(|(k, _)| *k == key) {
            return *yes;
        }
        let yes = ix
            .exact
            .get(usize::from(exact))
            .is_none_or(|p| written_so(self.text, p, key.1));
        self.known.push((key, yes));
        yes
    }
}

/// Whether `w` is digits alone (the words and runs compared hold the digits of every script
/// as ASCII ones).
fn is_number(w: &str) -> bool {
    !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit())
}

/// Every entry of the spaced languages in `words`, the words of `text`.
fn find_words(ix: &Index, text: &mut Written<'_>, words: &[String], out: &mut Vec<Hit>) {
    for (i, word) in words.iter().enumerate() {
        each_form(word, |form, prefixed| {
            let h = hash(form);
            if !filter_has(&ix.word_filter, h) {
                return;
            }
            for e in ix.word_entries(h) {
                let mut want = ix.form(e).split(' ');
                if want.next() != Some(form) {
                    continue;
                }
                let mut end = i + 1;
                let rest = want.all(|w| {
                    let same = words.get(end).is_some_and(|l| same_word(l, w));
                    end += 1;
                    same
                });
                if !rest || e.exact.is_some_and(|k| !text.holds(ix, k, e.says)) {
                    continue;
                }
                let before = words.get(..i).unwrap_or_default();
                let after = words.get(end..).unwrap_or_default();
                let number = |w: &String| is_number(w);
                let currency = e.says == Says::Currency;
                if currency
                    && !before.last().is_some_and(number)
                    && !after.first().is_some_and(number)
                {
                    continue;
                }
                out.push(Hit {
                    start: i,
                    end,
                    says: e.says,
                    first: i == 0,
                    // A word carrying a prefix is not the bare word ("الاتصال", the
                    // connection, is not the button "اتصال", call).
                    whole: if currency {
                        before.iter().chain(after).all(number)
                    } else {
                        !prefixed && before.is_empty() && after.is_empty()
                    },
                    last: end == words.len(),
                    apart: true,
                    as_written: e.exact.is_some(),
                    row_words: e.row_words,
                });
            }
        });
    }
}

/// Every entry of the unspaced languages in `run`.
fn find_runs(ix: &Index, run: &[char], out: &mut Vec<Hit>) {
    for (i, c) in run.iter().enumerate() {
        if !filter_has(&ix.run_filter, u32::from(*c)) {
            continue;
        }
        for e in ix.run_entries(*c) {
            let mut end = i;
            let found = ix.form(e).chars().all(|w| {
                let same = run.get(end) == Some(&w);
                end += 1;
                same
            });
            if !found {
                continue;
            }
            let before = run.get(..i).unwrap_or_default();
            let after = run.get(end..).unwrap_or_default();
            let currency = e.says == Says::Currency;
            // A digit right beside it, or one space away.
            let digit = |near: [Option<&char>; 2]| {
                near.into_iter()
                    .flatten()
                    .find(|c| **c != ' ')
                    .is_some_and(char::is_ascii_digit)
            };
            let mut back = before.iter().rev();
            if currency
                && !digit([back.next(), back.next()])
                && !digit([after.first(), after.get(1)])
            {
                continue;
            }
            let starts_word = before.last().is_none_or(|c| *c == ' ');
            out.push(Hit {
                start: i,
                end,
                says: e.says,
                first: i == 0,
                whole: if currency {
                    let rest = |c: &char| c.is_ascii_digit() || *c == ' ';
                    before.iter().chain(after).all(rest)
                } else {
                    before.is_empty() && after.is_empty()
                },
                last: starts_word && after.is_empty(),
                apart: starts_word && after.first().is_none_or(|c| *c == ' '),
                as_written: false,
                row_words: e.row_words,
            });
        }
    }
}

/// `run` with its one-character words joined (`删 除`), when it has two in a row.
fn joined_run(run: &[char]) -> Option<Vec<char>> {
    let words: Vec<&[char]> = run.split(|c| *c == ' ').collect();
    let single = |w: &[char]| w.len() == 1 && w.iter().all(|c| is_unspaced(*c));
    words
        .windows(2)
        .any(|w| w.iter().all(|w| single(w)))
        .then(|| {
            let mut out: Vec<char> = Vec::with_capacity(run.len());
            let mut last_single = false;
            for w in words {
                let s = single(w);
                if !out.is_empty() && !(s && last_single) {
                    out.push(' ');
                }
                out.extend(w);
                last_single = s;
            }
            out
        })
}

/// The entries found in one text: by its words, by its words with spelled-out letters
/// joined, by its unspaced runs. Each reading is judged on its own.
fn readings(text: &str, toks: &[String], f: impl FnMut(&mut Vec<Hit>)) {
    if read_tables() {
        readings_in(index(), text, toks, f);
    }
}

/// [`readings`] of the tables `ix`.
fn readings_in(ix: &Index, text: &str, toks: &[String], mut f: impl FnMut(&mut Vec<Hit>)) {
    let mut hits = Vec::new();
    let words = words_from(text, toks);
    let mut written = Written::new(text);
    find_words(ix, &mut written, &words, &mut hits);
    if !hits.is_empty() {
        f(&mut hits);
        hits.clear();
    }
    // (One character has at most four bytes: the cheap test first.)
    let single =
        |t: &String| t.len() <= 4 && t.chars().count() == 1 && t.chars().all(char::is_alphabetic);
    if words.windows(2).any(|w| w.iter().all(single)) {
        find_words(ix, &mut written, &join_spelled(&words), &mut hits);
        if !hits.is_empty() {
            f(&mut hits);
            hits.clear();
        }
    }
    if text.is_ascii() || !text.chars().any(is_unspaced) {
        return;
    }
    let run = run_of(text);
    find_runs(ix, &run, &mut hits);
    if !hits.is_empty() {
        f(&mut hits);
        hits.clear();
    }
    if let Some(run) = joined_run(&run) {
        find_runs(ix, &run, &mut hits);
        if !hits.is_empty() {
            f(&mut hits);
        }
    }
}

/// Whether `h` is a harmless word found with its accents: it says which of two languages the
/// text is in, and wins over an entry that matches the same words without them (Swedish
/// "Pågår", in progress, over Spanish "pagar", pay).
fn settles(h: &Hit) -> bool {
    h.says == Says::Harmless && h.as_written
}

/// Runs `f` over the hits that `counts` takes and no longer such hit contains (as the
/// English matcher judges overlapping phrases).
fn surviving(hits: &mut [Hit], counts: impl Fn(&Hit) -> bool, mut f: impl FnMut(&Hit)) {
    hits.sort_by_key(|h| (h.start, std::cmp::Reverse(h.end), !settles(h)));
    let mut reach: Option<usize> = None;
    let mut group: Option<(usize, usize, bool)> = None;
    for h in hits.iter().filter(|h| counts(h)) {
        let swallowed = match group {
            Some((s, e, w)) if (s, e) == (h.start, h.end) => w,
            before => {
                if let Some((_, e, _)) = before {
                    reach = Some(reach.map_or(e, |r| r.max(e)));
                }
                let w = settles(h) || reach.is_some_and(|r| r >= h.end);
                group = Some((h.start, h.end, w));
                w
            }
        };
        if !swallowed {
            f(h);
        }
    }
}

/// Whether `text` shows a price written in a way that needs no table: a number whose cents
/// are a dash, at its end (`129,-`, `129:-`, `129.–`: shops in Germany, the Netherlands,
/// Scandinavia and Switzerland), or one beside a dotted abbreviation of another script
/// (`129 ر.س`, [`crate::shape::dotted_abbreviation`]).
fn price_by_form(text: &str) -> bool {
    use crate::text::{is_digit, is_invisible};
    if !read_tables() {
        return false;
    }
    // Without what is not drawn, as the words are read (review pass 41: `129.-` before a
    // zero-width space was no price, and Arabic formats write marks into theirs).
    if text.chars().any(is_invisible) {
        let drawn: String = text.chars().filter(|c| !is_invisible(*c)).collect();
        return price_by_form(&drawn);
    }
    let dashed = text
        .trim_end()
        .strip_suffix(['-', '–', '—'])
        .and_then(|t| t.strip_suffix([',', '.', ':']))
        .is_some_and(|t| t.ends_with(is_digit));
    if dashed || text.is_ascii() || !text.contains('.') || !text.contains(is_digit) {
        return dashed;
    }
    // What the piece before was: a number alone, an abbreviation alone.
    let (mut number, mut dotted) = (false, false);
    for piece in text.split_whitespace() {
        let word = piece.trim_matches(|c: char| is_digit(c) || matches!(c, ',' | '.' | '٫' | '٬'));
        let digits = piece.contains(is_digit);
        let abbreviation = crate::shape::dotted_abbreviation(word);
        if (abbreviation && (digits || number)) || (dotted && digits && word.is_empty()) {
            return true;
        }
        number = digits && word.is_empty();
        dotted = abbreviation;
    }
    false
}

/// Whether `text` shows a price in a currency of these tables, or in a form of its own
/// ([`price_by_form`]).
pub(crate) fn shows_price(text: &str) -> bool {
    text.contains(crate::text::is_digit) && shows_price_in(text, &tokens(text))
}

/// [`shows_price`] for a text with a digit whose [`tokens`] are at hand.
pub(crate) fn shows_price_in(text: &str, toks: &[String]) -> bool {
    price_by_form(text) || any_in(text, toks, |h| h.says == Says::Currency)
}

/// What a control's own words say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Own {
    /// The riskiest thing they say it does.
    pub category: RiskCategory,
    /// Everything they say it does ("Bezahlen und alles löschen" pays and deletes): a denial
    /// of any refuses, and the question shows the words of each (review pass 41).
    pub all: Categories,
    /// A generic confirmation.
    pub confirms: bool,
    /// Keeps a change on a settings screen.
    pub commits: bool,
    /// Buys beside a price.
    pub price_verb: bool,
    /// Plain navigation, as the whole label.
    pub leaves: bool,
    /// It shows a price ([`shows_price`]).
    pub price: bool,
    /// It is a price in a currency of these tables and names nothing else.
    pub price_alone: bool,
}

impl Own {
    fn add(&mut self, o: Own) {
        self.category = max_risk(self.category, o.category);
        self.all = self.all.with(o.all);
        self.confirms |= o.confirms;
        self.commits |= o.commits;
        self.price_verb |= o.price_verb;
        self.leaves |= o.leaves;
        self.price |= o.price;
        self.price_alone |= o.price_alone;
    }
}

/// The category a hit gives the control whose label holds it, in app `bundle`; `None` for a
/// harmless phrase, no answer for a hit that says nothing about it.
fn does(h: &Hit, bundle: &str) -> Option<RiskCategory> {
    match h.says {
        Says::Does(c) => Some(c),
        Says::Alone(c) if h.whole => Some(c),
        Says::Starts(c) if h.first => Some(c),
        Says::Ends(c) if h.last => Some(c),
        Says::AloneIn(app, c) if h.whole && in_app(bundle, app.prefix()) => Some(c),
        Says::Harmless => Some(RiskCategory::None),
        _ => None,
    }
}

pub(crate) fn own_words(text: &str, toks: &[String], bundle: &str) -> Own {
    own_words_of(text, toks, bundle, 0)
}

/// [`own_words`] by the entries of the languages whose row labels may have `row_words` words.
fn own_words_of(text: &str, toks: &[String], bundle: &str, row_words: usize) -> Own {
    let mut out = Own::default();
    readings(text, toks, |hits| {
        hits.retain(|h| usize::from(h.row_words) >= row_words);
        out.add(own_hits(hits, bundle));
    });
    out.price |= price_by_form(text);
    out
}

/// What `hits`, one reading of a control's text, say it does.
fn own_hits(hits: &mut [Hit], bundle: &str) -> Own {
    let mut out = Own::default();
    surviving(
        hits,
        |h| does(h, bundle).is_some(),
        |h| {
            let c = does(h, bundle).unwrap_or_default();
            out.category = max_risk(out.category, c);
            out.all.insert(c);
        },
    );
    for h in hits.iter() {
        match h.says {
            Says::Confirms => out.confirms |= h.apart,
            Says::Yes => {
                let harmless = |o: &Hit| o.says == Says::Harmless && o.first && o.end > h.end;
                out.confirms |= h.first && h.apart && !hits.iter().any(harmless);
            }
            Says::Commits => out.commits = true,
            Says::PriceVerb => out.price_verb = true,
            Says::Leaves => out.leaves |= h.whole,
            Says::Currency => {
                out.price = true;
                out.price_alone |= h.whole;
            }
            _ => {}
        }
    }
    out
}

/// Most letters of an unspaced script a free-text row (cell, text, image) may have for its
/// whole label to be read as a control's name; Thai, which writes vowels and tones as signs
/// of their own, twice as many. (Of the interface labels that have up to three words in
/// English, 95 of 100 have at most 13 letters in Japanese, 10 in Korean, 7 in Chinese and 18
/// without the signs in Thai.)
pub(crate) const MAX_ROW_LABEL_LETTERS: usize = 13;

/// Whether `text` holds more letters of unspaced scripts than a control's name has.
fn long_run(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }
    let weight: usize = text
        .chars()
        .filter(|c| is_unspaced(*c))
        .map(|c| if script::is_thai(c) { 1 } else { 2 })
        .sum();
    weight > 2 * MAX_ROW_LABEL_LETTERS
}

/// The largest [`Language::row_words`].
const MOST_ROW_WORDS: usize = 5;

/// The commas that end the first segment of a row's label.
const COMMAS: [char; 4] = [',', '\u{60C}', '\u{3001}', '\u{FF0C}'];

/// What the words of `el` say it does. `text` and `toks` are its text (label and value) as
/// the English reading takes it, `content_row` whether that reading took the row for
/// content, having more than three words: then only the languages whose labels are longer
/// ([`Language::row_words`]) read it, and besides them, as for a long unspaced row, a first
/// segment counts that is one entry of the tables.
pub(crate) fn own(
    el: &Element,
    text: &str,
    toks: &[String],
    content_row: bool,
    bundle: &str,
) -> Own {
    let said = own_of(el, text, toks, content_row, bundle);
    let mark = Own {
        leaves: false,
        ..said
    };
    noted(said, mark != Own::default())
}

/// `said`, which these tables make of a text. `matters` tells whether it can change a
/// reading: then the decision in progress also asks what the English tables alone say
/// ([`crate::classify::look_foreign`]).
fn noted<T>(said: T, matters: bool) -> T {
    if matters {
        crate::classify::look_foreign();
    }
    said
}

fn own_of(el: &Element, text: &str, toks: &[String], content_row: bool, bundle: &str) -> Own {
    let mut out = own_of_words(el, text, toks, content_row, bundle);
    // A word with a gap in it that is easily overlooked is read as one word too.
    if let Some(closed) = crate::unseen::closed_up(text) {
        let el = Element {
            label: closed.clone(),
            value: None,
            ..el.clone()
        };
        out.add(own_of_words(
            &el,
            &closed,
            &tokens(&closed),
            content_row,
            bundle,
        ));
    }
    out
}

fn own_of_words(el: &Element, text: &str, toks: &[String], content_row: bool, bundle: &str) -> Own {
    let free_text = matches!(el.role, Role::Cell | Role::StaticText | Role::Image);
    let long = free_text && long_run(text);
    if content_row || long {
        let first = el.label.split(COMMAS).next().unwrap_or_default();
        let mut out = command(first, bundle);
        if first.len() < el.label.len() {
            // ("Összes tartalom, beállítás törlése" is one iOS row.)
            out.add(command(&el.label, bundle));
        }
        let words = crate::text::row_words(text);
        if !long && words <= MOST_ROW_WORDS {
            out.add(own_words_of(text, toks, bundle, words));
        }
        return out;
    }
    let mut out = own_words(text, toks, bundle);
    if el.value.as_deref().is_some_and(|v| !v.is_empty()) {
        // An entry that must be the whole label is measured without the value.
        out.add(own_words(&el.label, &tokens(&el.label), bundle));
    }
    out
}

/// The reading of a row's first segment: what one entry covering all of it says.
fn command(first: &str, bundle: &str) -> Own {
    let mut out = Own::default();
    readings(first, &tokens(first), |hits| {
        for h in hits.iter().filter(|h| h.whole) {
            match h.says {
                Says::Confirms | Says::Yes => out.confirms = true,
                _ => {
                    if let Some(c) = does(h, bundle) {
                        out.category = max_risk(out.category, c);
                        out.all.insert(c);
                    }
                }
            }
        }
    });
    out
}

/// What a text says to the controls beside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Around {
    /// The riskiest thing it names.
    pub category: RiskCategory,
    /// It marks a settings or account screen.
    pub settings: bool,
    /// It shows a price ([`shows_price`]).
    pub price: bool,
}

/// What `text` (its [`tokens`] are `toks`) says to the other controls of a screen of app
/// `bundle`.
pub(crate) fn around(text: &str, toks: &[String], bundle: &str) -> Around {
    let mut out = Around::default();
    let says = |h: &Hit| match h.says {
        Says::Around(c) => Some(c),
        _ => does(h, bundle),
    };
    readings(text, toks, |hits| {
        surviving(
            hits,
            |h| says(h).is_some(),
            |h| out.category = max_risk(out.category, says(h).unwrap_or_default()),
        );
        out.settings |= hits.iter().any(|h| h.says == Says::SettingsPage);
        out.price |= hits.iter().any(|h| h.says == Says::Currency);
    });
    out.price |= price_by_form(text);
    out
}

/// `signal` (what the English tables read in an element's text) with what these tables read
/// in it: it only adds.
pub(crate) fn with_signal(english: Signal, text: &str, toks: &[String], bundle: &str) -> Signal {
    let mut signal = english;
    let a = around(text, toks, bundle);
    let pays = a.category == RiskCategory::Payment;
    let mut risk = max_risk(signal.risk, a.category);
    if a.price {
        // (As the English reading takes a price.)
        risk = max_risk(risk, RiskCategory::Payment);
    }
    signal.foreign_risk = risk != signal.risk;
    signal.risk = risk;
    signal.foreign_price = a.price && !signal.money;
    signal.foreign_payment = pays && !signal.payment_words;
    signal.purchase_words |= pays || a.category == RiskCategory::Purchase;
    signal.settings_words |= a.settings;
    noted(signal, signal != english)
}

/// Whether some hit in `text` (its [`tokens`] are `toks`) that no harmless phrase contains
/// satisfies `is`.
fn any_in(text: &str, toks: &[String], is: impl Fn(&Hit) -> bool) -> bool {
    let mut found = false;
    readings(text, toks, |hits| {
        surviving(
            hits,
            |h| h.says == Says::Harmless || is(h),
            |h| found |= is(h),
        );
    });
    found
}

/// The riskiest category `of` gives a hit in `text` (its [`tokens`] are `toks`) that no
/// harmless phrase contains.
fn riskiest(
    text: &str,
    toks: &[String],
    of: impl Fn(&Hit) -> Option<RiskCategory>,
) -> RiskCategory {
    let mut found = RiskCategory::None;
    readings(text, toks, |hits| {
        surviving(
            hits,
            |h| h.says == Says::Harmless || of(h).is_some(),
            |h| found = max_risk(found, of(h).unwrap_or_default()),
        );
    });
    found
}

/// [`any_in`] on a text whose tokens are not at hand.
fn any(text: &str, is: impl Fn(&Hit) -> bool) -> bool {
    any_in(text, &tokens(text), is)
}

/// What `text` says a control does: a key's label, a tool's name, a shortcut's.
pub(crate) fn risk_of(text: &str, bundle: &str) -> RiskCategory {
    let c = own_words(text, &tokens(text), bundle).category;
    noted(c, c != RiskCategory::None)
}

/// The category of a text typed as a whole word or phrase of the tables ("LÖSCHEN" where a
/// form asks for it): never a message that only mentions one.
pub(crate) fn typed_risk(text: &str, bundle: &str) -> RiskCategory {
    let c = command(text, bundle).category;
    noted(c, c != RiskCategory::None)
}

/// Whether `name` (a field's label and placeholder) names a password, a code or a card
/// detail.
pub(crate) fn names_secret(name: &str) -> bool {
    let secret = any(name, |h| h.says == Says::SecretField);
    noted(secret, secret)
}

/// What Return in a field called `name` does: sends or publishes.
pub(crate) fn writes(name: &str) -> RiskCategory {
    let c = riskiest(name, &tokens(name), what_it_writes);
    noted(c, c != RiskCategory::None)
}

/// The category of Return in a field whose name holds `h`.
fn what_it_writes(h: &Hit) -> Option<RiskCategory> {
    match h.says {
        Says::Writes(c) => Some(c),
        _ => None,
    }
}

/// What the entries found in `text` (its [`tokens`] are `toks`) say, the piece `place` of what
/// `words` says it is: for the question, which keeps the words that gave a category, and for
/// what is drawn in another order (review pass 41). As the gate reads each kind of text; the
/// look-alike sets are read beside it ([`lookalikes`]). `settled` as [`Words`] has it.
pub(crate) fn said(
    words: Words<'_>,
    text: &str,
    toks: &[String],
    place: Place,
    settled: bool,
) -> LabelRisk {
    // The app of a text read as a control's, whether as the name of a field, and whether of one
    // whose Return is pressed.
    let (control, field, submit) = match words {
        Words::Control { app } => (Some(app), false, false),
        Words::Any { app } => (Some(app), true, true),
        Words::Field { app, submit } => (submit.then_some(app), true, submit),
        Words::Argument => (Some(""), false, false),
        // Only what is all of the text ([`typed_risk`]).
        Words::Typed { app } => {
            let all = match place == Place::WHOLE {
                true => command(text, app).all,
                false => Categories::default(),
            };
            return LabelRisk {
                category: all.iter().next().unwrap_or_default(),
                all,
                generic: false,
            };
        }
    };
    let mut own = Own::default();
    let mut all = Categories::default();
    readings(text, toks, |hits| {
        // What must stand at the start, at the end or alone does so in the text, not in the
        // piece cut out of it.
        for h in hits.iter_mut() {
            h.first &= place.first;
            h.last &= place.last;
            h.whole &= place == Place::WHOLE;
        }
        if let Some(app) = control {
            own.add(own_hits(hits, app));
        }
        let mut names = |of: &dyn Fn(&Hit) -> Option<RiskCategory>| {
            surviving(
                hits,
                |h| h.says == Says::Harmless || of(h).is_some(),
                |h| all.insert(of(h).unwrap_or_default()),
            );
        };
        if submit {
            names(&what_it_writes);
        }
        if field {
            names(&|h| (h.says == Says::SecretField).then_some(RiskCategory::Credential));
        }
    });
    if let (Words::Control { app } | Words::Any { app }, true) =
        (words, place.first && text.contains(COMMAS))
    {
        // The command a long row starts with ([`own_of`]).
        own.add(command(text.split(COMMAS).next().unwrap_or_default(), app));
    }
    all = all.with(own.all);
    let mut generic = false;
    if let Words::Control { .. } | Words::Any { .. } = words {
        generic = own.confirms;
        if settled && own.commits {
            all.insert(RiskCategory::AccountChange);
        }
        if settled && own.price_verb {
            all.insert(RiskCategory::Purchase);
        }
    }
    LabelRisk {
        category: all.iter().next().unwrap_or_default(),
        all,
        generic,
    }
}

/// Whether `name` names an amount.
pub(crate) fn names_amount(name: &str) -> bool {
    any(name, |h| h.says == Says::Amount)
}

/// Whether `text` (its [`tokens`] are `toks`) makes a screen that shows money a payment: an
/// amount's name or payment wording.
pub(crate) fn pays_here(text: &str, toks: &[String]) -> bool {
    any_in(text, toks, |h| {
        matches!(
            h.says,
            Says::Amount | Says::Around(RiskCategory::Payment) | Says::Does(RiskCategory::Payment)
        )
    })
}

/// Whether the texts of an alert read as a permission or trust prompt.
pub(crate) fn asks_permission(text: &str) -> bool {
    any(text, |h| h.says == Says::Permission)
}

/// Whether `label` (its [`tokens`] are `toks`) is, as a whole, a sign-in word.
pub(crate) fn signs_in(label: &str, toks: &[String]) -> bool {
    any_in(label, toks, |h| h.says == Says::SignsIn && h.whole)
}

/// The category of a control that, by its whole label (its [`tokens`] are `toks`), enters
/// content the question cannot show.
pub(crate) fn inserts(label: &str, toks: &[String]) -> Option<RiskCategory> {
    let c = riskiest(label, toks, |h| match h.says {
        Says::Inserts(c) if h.whole => Some(c),
        _ => None,
    });
    (c != RiskCategory::None).then_some(c)
}

/// Whether `label` (its [`tokens`] are `toks`) is, as a whole, Copy or Cut.
pub(crate) fn copies(label: &str, toks: &[String]) -> bool {
    any_in(label, toks, |h| h.says == Says::Copies && h.whole)
}

/// Whether `label` (its [`tokens`] are `toks`) refuses or puts off, as a whole, what an alert
/// asks ([`Says::Refuses`]).
pub(crate) fn refuses(label: &str, toks: &[String]) -> bool {
    any_in(label, toks, |h| h.says == Says::Refuses && h.whole)
}

/// Whether `label` (its [`tokens`] are `toks`) names a slide-to-act control.
pub(crate) fn slides(label: &str, toks: &[String]) -> bool {
    let slides = any_in(label, toks, |h| h.says == Says::Slides);
    noted(slides, slides)
}

/// `read` (the category the English words of the control `action` presses or drags give it)
/// or, where they give none, the one these tables read: for the rules that only raise a send
/// on a screen with money.
pub(crate) fn or_own(read: RiskCategory, action: &Action, screen: &CompactScreen) -> RiskCategory {
    match actuation(action, screen) {
        Actuation::Press(el) | Actuation::Drag(el) if read == RiskCategory::None => {
            risk_of(&crate::classify::element_text(el), &screen.app_bundle_id)
        }
        _ => read,
    }
}

/// Adds to `lr` what the look-alike character sets of a pressed control's `text` read in the
/// entries of these tables ([`lookalikes`]).
pub(crate) fn add_lookalikes(
    lr: &mut LabelRisk,
    text: &str,
    units: &[Unit],
    beyond: bool,
    whole: bool,
) {
    let found = lookalikes(text, units, beyond, whole);
    if found.category != RiskCategory::None || found.generic {
        crate::classify::look_foreign();
        *lr = lr.with(found);
    }
}

/// What the look-alike character sets of a pressed control's `text` read in the entries
/// written in Latin letters (`units`, `beyond` and `whole` as `classify::element_risk_sets`
/// reads the English ones). The sets read a letter without its accents, so a text that holds
/// a harmless word as it is written with them ([`settles`]: "Pågår") is left to the reading
/// by words.
pub(crate) fn lookalikes(text: &str, units: &[Unit], beyond: bool, whole: bool) -> LabelRisk {
    if !read_tables() {
        return LabelRisk::default();
    }
    let [anywhere, alone] = latin_tables();
    let mut found = match_units(units, &[anywhere], beyond);
    if whole {
        found = found.with(whole_units(units, &[alone]));
    }
    if found.category == RiskCategory::None && !found.generic {
        return found;
    }
    let mut settled = false;
    readings(text, &tokens(text), |hits| {
        settled |= hits.iter().any(settles)
    });
    if settled {
        LabelRisk::default()
    } else {
        found
    }
}

/// The entries written in Latin letters as phrase tables, for the look-alike reading of a
/// pressed control ([`crate::sets`]: `E1iminar`, `Supprlmer`): the ones read anywhere in a
/// label, and the ones that must be all of it.
pub(crate) fn latin_tables() -> [&'static [Phrase]; 2] {
    static TABLES: OnceLock<[Vec<Phrase>; 2]> = OnceLock::new();
    let t = TABLES.get_or_init(|| {
        let mut out = [Vec::new(), Vec::new()];
        for l in LANGUAGES.iter().filter(|l| !l.unspaced) {
            for &(says, entries) in l.rows {
                let (k, category, inherits_context) = match says {
                    Says::Does(c) => (0, c, false),
                    Says::Confirms => (0, RiskCategory::None, true),
                    Says::Harmless => (0, RiskCategory::None, false),
                    Says::Alone(c) | Says::Starts(c) | Says::Ends(c) => (1, c, false),
                    Says::Yes => (1, RiskCategory::None, true),
                    _ => continue,
                };
                for text in entries.split('|').map(str::trim) {
                    let latin = !text.starts_with('!')
                        && !text.is_empty()
                        && text.chars().all(script::is_latin);
                    if let (true, Some(table)) = (latin, out.get_mut(k)) {
                        table.push(Phrase {
                            text,
                            category,
                            inherits_context,
                        });
                    }
                }
            }
        }
        out
    });
    let [a, b] = t;
    [a.as_slice(), b.as_slice()]
}

/// The languages read, with how many entries each has (documentation and tests).
pub fn languages() -> Vec<(&'static str, &'static str, usize)> {
    LANGUAGES
        .iter()
        .map(|l| {
            let n = l
                .rows
                .iter()
                .flat_map(|(_, e)| e.split('|'))
                .filter(|e| !e.trim().is_empty())
                .count();
            (l.code, l.name, n)
        })
        .collect()
}

/// Every entry with its language, as written (tests).
#[cfg(feature = "reference")]
pub(crate) fn entries_for_tests() -> Vec<(&'static str, &'static str)> {
    LANGUAGES
        .iter()
        .flat_map(|l| {
            l.rows
                .iter()
                .flat_map(|(_, e)| e.split('|'))
                .map(|e| (l.code, e.trim().trim_start_matches('!')))
        })
        .filter(|(_, e)| !e.is_empty())
        .collect()
}

/// `text`'s category as a control and as context (tests and surveys).
#[cfg(feature = "reference")]
pub(crate) fn risks_for_tests(text: &str) -> (RiskCategory, RiskCategory) {
    let toks = tokens(text);
    (
        own_words(text, &toks, "").category,
        around(text, &toks, "").category,
    )
}

/// The languages whose table alone gives `text` a category as a control, each with it (tests
/// and surveys: which table flags a label).
#[cfg(feature = "reference")]
pub(crate) fn languages_reading(text: &str) -> Vec<(&'static str, RiskCategory)> {
    static EACH: OnceLock<Vec<(&'static str, Index)>> = OnceLock::new();
    let each = EACH.get_or_init(|| {
        LANGUAGES
            .iter()
            .map(|l| (l.code, Index::build(&[*l])))
            .collect()
    });
    let toks = tokens(text);
    each.iter()
        .filter_map(|(code, ix)| {
            let mut found = RiskCategory::None;
            readings_in(ix, text, &toks, |hits| {
                surviving(
                    hits,
                    |h| does(h, "").is_some(),
                    |h| found = max_risk(found, does(h, "").unwrap_or_default()),
                );
            });
            (found != RiskCategory::None).then_some((*code, found))
        })
        .collect()
}

/// Every entry's meaning found in `text`, whole-label ones only where they apply (tests and
/// surveys).
#[cfg(feature = "reference")]
pub(crate) fn meanings_for_tests(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    readings(text, &tokens(text), |hits| {
        surviving(
            hits,
            |_| true,
            |h| {
                let alone = matches!(h.says, Says::Alone(_) | Says::AloneIn(..) | Says::Leaves);
                if h.whole || !alone {
                    out.push(format!("{:?}", h.says));
                }
            },
        );
    });
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// Every entry as written, with its language and what its row says.
    fn entries() -> impl Iterator<Item = (&'static Language, Says, &'static str)> {
        LANGUAGES.iter().flat_map(|l| {
            l.rows
                .iter()
                .flat_map(move |&(says, row)| row.split('|').map(move |e| (l, says, e)))
        })
    }

    /// The words (or characters) an entry is compared by.
    fn normal(l: &Language, entry: &str) -> String {
        let phrase = entry.trim_start_matches('!');
        if l.unspaced {
            run_of(phrase).into_iter().collect()
        } else {
            script::entry_words(words_of(phrase)).join(" ")
        }
    }

    /// The tables as text: no stray space or empty entry, nothing twice in a row, no `!` where
    /// it does nothing, no unspaced entry read inside other words that is one character long,
    /// no word that is risky and harmless in one language.
    #[test]
    fn the_tables_are_well_formed() {
        let codes: BTreeSet<&str> = LANGUAGES.iter().map(|l| l.code).collect();
        assert_eq!(codes.len(), LANGUAGES.len(), "a language twice");
        let longest = LANGUAGES.iter().map(|l| usize::from(l.row_words)).max();
        assert_eq!(longest, Some(MOST_ROW_WORDS));
        for l in LANGUAGES {
            assert!(usize::from(l.row_words) >= 3, "{}", l.code);
            let mut rows = BTreeSet::new();
            for &(says, row) in l.rows {
                assert!(
                    rows.insert(format!("{says:?}")),
                    "{} {says:?} twice",
                    l.code
                );
                let mut seen = BTreeSet::new();
                for e in row.split('|') {
                    let what = format!("{} {says:?} {e:?}", l.code);
                    assert_eq!(e, e.trim(), "{what}");
                    assert!(!normal(l, e).is_empty(), "{what}: nothing to compare");
                    assert!(seen.insert(e), "{what}: twice");
                    if e.starts_with('!') {
                        assert!(!l.unspaced, "{what}: accents are not compared here");
                    }
                    if l.unspaced && matches!(says, Says::Does(_) | Says::Around(_)) {
                        assert!(
                            e.chars().count() >= 2,
                            "{what}: too short to be found inside"
                        );
                    }
                }
            }
        }
        let mut risky: BTreeMap<(&str, String), Says> = BTreeMap::new();
        for (l, says, e) in entries() {
            if matches!(says, Says::Does(_) | Says::Alone(_) | Says::Starts(_)) {
                risky.insert((l.code, normal(l, e)), says);
            }
        }
        for (l, says, e) in entries().filter(|(_, s, _)| *s == Says::Harmless) {
            let other = risky.get(&(l.code, normal(l, e)));
            assert_eq!(other, None, "{} {e:?} is {says:?} too", l.code);
        }
    }

    /// No entry is dead: each is found as the whole label it is, in small letters, capitals and
    /// with capital first letters (a currency beside a number).
    #[test]
    fn every_entry_is_found() {
        let mut n = 0usize;
        for (l, says, e) in entries() {
            let phrase = e.trim_start_matches('!');
            for form in [
                phrase.to_owned(),
                capitalised(phrase, false),
                capitalised(phrase, true),
                phrase.to_uppercase(),
            ] {
                // The capitals of the Turkish "kırım" are also those of the Indonesian
                // "kirim": they do not say which of the two is meant.
                if e.starts_with('!') && form.to_lowercase() != phrase.to_lowercase() {
                    continue;
                }
                let label = match says {
                    Says::Currency => format!("1.290 {form}"),
                    _ => form,
                };
                let mut found = false;
                readings(&label, &tokens(&label), |hits| {
                    found |= hits.iter().any(|h| h.says == says && h.whole);
                });
                assert!(found, "{} {says:?} {label:?}", l.code);
            }
            n += 1;
        }
        assert!(n > 12_000, "{n}");
    }

    /// REAL-7: the words that take a question away on an alert of the system. Every language has
    /// them, each is one of its words that leave or do nothing, and no other language's table
    /// nor the English ones know it as anything else.
    #[test]
    fn a_word_that_refuses_does_nothing_in_any_language() {
        use crate::phrases::{match_label_read, ACTION_PHRASES, SETTINGS_ACTION_PHRASES};
        for l in LANGUAGES {
            let row = |of: Says| entries().filter(move |(x, s, _)| x.code == l.code && *s == of);
            let known: BTreeSet<&str> = row(Says::Leaves)
                .chain(row(Says::Harmless))
                .map(|(_, _, e)| e)
                .collect();
            assert!(row(Says::Refuses).count() >= 4, "{}", l.code);
            for (_, _, e) in row(Says::Refuses) {
                let what = format!("{} {e:?}", l.code);
                assert!(known.contains(e), "{what}: a new word");
                for label in [
                    e.trim_start_matches('!').to_owned(),
                    capitalised(e.trim_start_matches('!'), true),
                ] {
                    let toks = tokens(&label);
                    assert!(refuses(&label, &toks), "{what}");
                    let own = own_words(&label, &toks, "com.apple.springboard");
                    assert_eq!(own.category, RiskCategory::None, "{what}");
                    // (A yes may stand in it: "erlauben" in "nicht erlauben".)
                    readings(&label, &toks, |hits| {
                        for h in hits.iter().filter(|h| h.whole) {
                            let harmless = [Says::Leaves, Says::Harmless, Says::Refuses];
                            assert!(harmless.contains(&h.says), "{what}: {:?}", h.says);
                        }
                    });
                    let english = [ACTION_PHRASES, SETTINGS_ACTION_PHRASES];
                    let english = match_label_read(&label, &english);
                    assert_eq!(english.category, RiskCategory::None, "{what}");
                    assert!(!english.generic, "{what}");
                }
            }
        }
        // Words that turn something off as well, a yes, and one of the words among others.
        for label in [
            "Kapat",
            "ปิด",
            "बंद करें",
            "关闭",
            "Ausschalten",
            "Erlauben",
            "Autoriser",
            "許可",
            "Nicht erlauben und löschen",
            "Später senden",
        ] {
            assert!(!refuses(label, &tokens(label)), "{label}");
        }
    }

    /// What the tables take in memory once built, for the documentation's number.
    #[test]
    fn the_index_stays_small() {
        let ix = index();
        let bytes = ix.text.len()
            + ix.entries.len() * std::mem::size_of::<Entry>()
            + ix.words.len() * std::mem::size_of::<(u32, u32)>()
            + ix.runs.len() * std::mem::size_of::<(char, u32)>()
            + (ix.word_filter.len() + ix.run_filter.len()) * std::mem::size_of::<u64>()
            + ix.exact.len() * std::mem::size_of::<&str>();
        println!("{} entries, {bytes} bytes", ix.entries.len());
        // About 480,000 bytes as measured; an index built twice over would double it.
        assert!(bytes < 800_000, "{bytes}");
        // Every place of an entry that needs its accents fits its field.
        assert!(ix.exact.len() < usize::from(u16::MAX));
    }
}
