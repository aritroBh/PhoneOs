//! How words of the different scripts are compared: which letters are one, which prefixes a
//! word may carry, where an unspaced text has its characters.
//!
//! The shared normalisation ([`crate::norm`]) has run on the words of spaced languages; what
//! is done here is only what it leaves apart because English does not need it.

use crate::norm::{base_of, is_mark};
use crate::text::{fold_digit, fold_fullwidth, is_apostrophe, is_invisible};

/// A letter or vowel sign of the Devanagari block.
pub(super) fn is_devanagari(c: char) -> bool {
    matches!(u32::from(c), 0x0900..=0x097F)
}

/// A letter or sign of the Thai block.
pub(super) fn is_thai(c: char) -> bool {
    matches!(u32::from(c), 0x0E01..=0x0E5B)
}

/// A character of an entry written in Latin letters: the Latin blocks with their accented
/// letters (Vietnamese ones too), and what stands between words.
pub(super) fn is_latin(c: char) -> bool {
    matches!(u32::from(c), 0x0000..=0x024F | 0x1E00..=0x1EFF | 0x2010..=0x2019)
}

/// A letter of a script whose entries match inside a run: Thai, Hangul (syllables and
/// letters), Kana (half-width too) and Han with its radicals.
pub(super) fn is_unspaced(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0E01..=0x0E5B
            | 0x1100..=0x11FF
            | 0x2E80..=0x2FDF
            | 0x3005..=0x3007
            | 0x3041..=0x30FF
            | 0x3131..=0x318E
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFF66..=0xFF9F
            | 0x20000..=0x3FFFF
    )
}

// --- Words ---------------------------------------------------------------------------------

/// The joined letter forms of Arabic (Presentation Forms-B, U+FE80..U+FEFC; Unicode 15.1,
/// their compatibility decompositions without marks) as runs: last code point of the run and
/// the letter it stands for.
const ARABIC_FORMS: &[(u32, char)] = &[
    (0xFE80, 'ء'),
    (0xFE84, 'ا'),
    (0xFE86, 'و'),
    (0xFE88, 'ا'),
    (0xFE8C, 'ي'),
    (0xFE8E, 'ا'),
    (0xFE92, 'ب'),
    (0xFE94, 'ه'),
    (0xFE98, 'ت'),
    (0xFE9C, 'ث'),
    (0xFEA0, 'ج'),
    (0xFEA4, 'ح'),
    (0xFEA8, 'خ'),
    (0xFEAA, 'د'),
    (0xFEAC, 'ذ'),
    (0xFEAE, 'ر'),
    (0xFEB0, 'ز'),
    (0xFEB4, 'س'),
    (0xFEB8, 'ش'),
    (0xFEBC, 'ص'),
    (0xFEC0, 'ض'),
    (0xFEC4, 'ط'),
    (0xFEC8, 'ظ'),
    (0xFECC, 'ع'),
    (0xFED0, 'غ'),
    (0xFED4, 'ف'),
    (0xFED8, 'ق'),
    (0xFEDC, 'ك'),
    (0xFEE0, 'ل'),
    (0xFEE4, 'م'),
    (0xFEE8, 'ن'),
    (0xFEEC, 'ه'),
    (0xFEEE, 'و'),
    (0xFEF4, 'ي'),
];

/// An Arabic word with the letters that are written in several ways made one: the joined
/// forms, the lengthening stroke dropped, final `ى` as `ي`, `ة` as `ه`, the Persian `ک` and
/// `ی`, the alef with a joining sign. (Alef with hamza lost its mark in the shared
/// normalisation.)
fn fold_arabic(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars() {
        let u = u32::from(c);
        match u {
            0x0640 => {}
            0xFEF5..=0xFEFC => out.push_str("لا"),
            0xFE80..=0xFEF4 => {
                let k = ARABIC_FORMS.partition_point(|&(last, _)| last < u);
                out.push(ARABIC_FORMS.get(k).map_or(c, |&(_, l)| l));
            }
            0x0649 | 0x06CC | 0xFBFC..=0xFBFF => out.push('ي'),
            0x0629 | 0x06C1 | 0x06BE | 0x06D5 => out.push('ه'),
            0x06A9 | 0xFB8E..=0xFB91 => out.push('ك'),
            0x0671 | 0xFB50 | 0xFB51 => out.push('ا'),
            _ => out.push(c),
        }
    }
    out
}

/// A Greek word with the letters the shared folding reads differently as capitals and as
/// small letters made one (`Η` is folded to `h`, `η` to `n`), and final sigma as sigma.
fn fold_greek(word: &str) -> String {
    word.chars()
        .map(|c| match c {
            'h' | 'v' => 'n',
            'u' => 'y',
            'μ' => 'm',
            'ζ' => 'z',
            'ς' => 'σ',
            c => c,
        })
        .collect()
}

/// The wide letter forms of Hebrew (U+FB20..U+FB28), in code point order.
const HEBREW_WIDE: [char; 9] = ['ע', 'א', 'ד', 'ה', 'כ', 'ל', 'ם', 'ר', 'ת'];

fn fold_hebrew(word: &str) -> String {
    word.chars()
        .map(|c| {
            u32::from(c)
                .checked_sub(0xFB20)
                .and_then(|k| HEBREW_WIDE.get(k as usize))
                .copied()
                .unwrap_or(c)
        })
        .collect()
}

fn is_arabic(c: char) -> bool {
    matches!(u32::from(c), 0x0620..=0x06FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFE)
}

fn is_hebrew(c: char) -> bool {
    matches!(u32::from(c), 0x05D0..=0x05EA | 0xFB1D..=0xFB4F)
}

/// `word` (one of [`crate::text::tokens`]) with its script's own folding, when that is
/// Greek, Arabic or Hebrew; `None` for every other word, which is compared as it is.
pub(super) fn fold_word(word: &str) -> Option<String> {
    let c = word.chars().find(|c| !c.is_ascii())?;
    if matches!(u32::from(c), 0x0370..=0x03FF) {
        Some(fold_greek(word))
    } else if is_arabic(c) {
        Some(fold_arabic(word))
    } else if is_hebrew(c) {
        Some(fold_hebrew(word))
    } else {
        None
    }
}

/// The Hindi words of `text`: letters with their vowel signs. Dropped: invisible characters,
/// the dot that marks borrowed sounds (written or not), marks of other scripts; the two
/// signs for a nasal vowel are one.
pub(super) fn hindi_words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    for raw in text.chars() {
        let c = match raw {
            '\u{0901}' => '\u{0902}',
            '\u{0958}'..='\u{095F}' => base_of(raw),
            _ => fold_digit(fold_fullwidth(raw)),
        };
        let dropped = is_invisible(c)
            || is_apostrophe(c)
            || c == '\u{093C}'
            || (is_mark(c) && !is_devanagari(c));
        if dropped {
            continue;
        }
        if c.is_alphanumeric() || (is_mark(c) && is_devanagari(c)) {
            if let Some(w) = out.last_mut() {
                w.extend(c.to_lowercase());
            }
        } else if out.last().is_some_and(|w| !w.is_empty()) {
            out.push(String::new());
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

/// What an Arabic word may start with that is not part of it: and, with, to, so, like, and
/// the article, alone or together; longest first.
const ARABIC_PREFIXES: &[&str] = &[
    "وال", "بال", "فال", "كال", "ولل", "لل", "ال", "و", "ف", "ب", "ل", "ك",
];
/// The same for Hebrew: the, and, in, to, from, as, that, alone or together.
const HEBREW_PREFIXES: &[&str] = &[
    "וה", "ול", "וב", "שה", "מה", "בה", "לה", "ה", "ו", "ב", "ל", "מ", "כ", "ש",
];
/// Fewest letters left of a word for a start to be read as a prefix.
const MIN_STEM_LETTERS: usize = 3;

/// Calls `f` with `word`, then with it without each prefix it may carry (`true`).
pub(super) fn each_form<'a>(word: &'a str, mut f: impl FnMut(&'a str, bool)) {
    f(word, false);
    if word.is_ascii() {
        return;
    }
    let prefixes = match word.chars().next() {
        Some(c) if is_arabic(c) => ARABIC_PREFIXES,
        Some(c) if is_hebrew(c) => HEBREW_PREFIXES,
        _ => return,
    };
    for p in prefixes {
        if let Some(stem) = word.strip_prefix(p) {
            if stem.chars().count() >= MIN_STEM_LETTERS {
                f(stem, true);
            }
        }
    }
}

/// Whether the word `label` of a label is the word `entry` of a table's phrase (after its
/// first): the same, or the same with a prefix.
pub(super) fn same_word(label: &str, entry: &str) -> bool {
    let mut same = false;
    each_form(label, |form, _| same |= form == entry);
    same
}

/// The words of a table's phrase as they are kept: an Arabic word after the first without
/// its article (`حذف الحساب`, `حذف حساب`), which a label may or may not write.
pub(super) fn entry_words(mut words: Vec<String>) -> Vec<String> {
    for w in words.iter_mut().skip(1) {
        let stem = w
            .strip_prefix("ال")
            .filter(|s| s.chars().count() >= MIN_STEM_LETTERS)
            .map(str::to_owned);
        if let Some(s) = stem {
            *w = s;
        }
    }
    words
}

// --- Runs ----------------------------------------------------------------------------------

/// Half-width katakana (U+FF66..U+FF9D) in full width, in code point order.
const WIDE_KANA: &str = "ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";
/// The Kangxi radicals (U+2F00..U+2FD5) as the characters they are drawn like, in code point
/// order (Unicode 15.1, their compatibility decompositions).
const RADICALS: &str = "一丨丶丿乙亅二亠人儿入八冂冖冫几凵刀力勹匕匚匸十卜卩厂厶又口囗土士夂夊夕大女子宀寸小尢尸屮山巛工己巾干幺广廴廾弋弓彐彡彳心戈戶手支攴文斗斤方无日曰月木欠止歹殳毋比毛氏气水火爪父爻爿片牙牛犬玄玉瓜瓦甘生用田疋疒癶白皮皿目矛矢石示禸禾穴立竹米糸缶网羊羽老而耒耳聿肉臣自至臼舌舛舟艮色艸虍虫血行衣襾見角言谷豆豕豸貝赤走足身車辛辰辵邑酉釆里金長門阜隶隹雨靑非面革韋韭音頁風飛食首香馬骨高髟鬥鬯鬲鬼魚鳥鹵鹿麥麻黃黍黑黹黽鼎鼓鼠鼻齊齒龍龜龠";

/// `c` as the character it is drawn like, for the forms the shared normalisation keeps.
fn plain_form(c: char) -> char {
    let of = |list: &str, first: u32| {
        u32::from(c)
            .checked_sub(first)
            .and_then(|k| list.chars().nth(k as usize))
            .unwrap_or(c)
    };
    match u32::from(c) {
        0xFF66..=0xFF9D => of(WIDE_KANA, 0xFF66),
        0x2F00..=0x2FD5 => of(RADICALS, 0x2F00),
        0xF900..=0xFAFF | 0x2F800..=0x2FA1F => base_of(c),
        _ => c,
    }
}

/// The kana `c` with a sound mark after it (`か` and U+3099 is `が`): the voiced kana follows
/// the plain one in Unicode, the half-voiced one that.
fn voiced(c: char, half: bool) -> Option<char> {
    let u = u32::from(c);
    let takes = match u {
        0x3046 | 0x30A6 => return (!half).then_some(if u == 0x3046 { 'ゔ' } else { 'ヴ' }),
        0x304B..=0x3062 | 0x30AB..=0x30C2 => (u & 1) == 1 && !half,
        0x3064 | 0x3066 | 0x3068 | 0x30C4 | 0x30C6 | 0x30C8 => !half,
        0x306F..=0x307D | 0x30CF..=0x30DD => (u - 0x306F) % 0x60 % 3 == 0,
        _ => false,
    };
    takes
        .then(|| char::from_u32(u + if half { 2 } else { 1 }))
        .flatten()
}

/// The Hangul syllable that `c` closes when it follows `before`: a leading and a vowel
/// letter, or an open syllable and a trailing letter (Unicode's arithmetic composition).
fn syllable(before: char, c: char) -> Option<char> {
    let (a, b) = (u32::from(before), u32::from(c));
    match (a, b) {
        (0x1100..=0x1112, 0x1161..=0x1175) => {
            char::from_u32(0xAC00 + ((a - 0x1100) * 21 + (b - 0x1161)) * 28)
        }
        (0xAC00..=0xD7A3, 0x11A8..=0x11C2) if (a - 0xAC00).is_multiple_of(28) => {
            char::from_u32(a + (b - 0x11A7))
        }
        _ => None,
    }
}

/// The characters of `text` as unspaced entries are compared: small letters, full-width
/// forms and digits as ASCII, half-width kana, radicals and compatibility forms as the
/// characters they are drawn like, kana with loose sound marks and Hangul letters composed,
/// invisible characters and marks of other scripts dropped, everything between words one
/// space.
pub(super) fn run_of(text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::with_capacity(text.len() / 3 + 1);
    for raw in text.chars() {
        let c = fold_digit(fold_fullwidth(plain_form(raw)));
        if is_invisible(c) {
            continue;
        }
        if let '\u{3099}' | '\u{309A}' | '\u{FF9E}' | '\u{FF9F}' = c {
            let half = matches!(c, '\u{309A}' | '\u{FF9F}');
            if let Some(last) = out.last_mut() {
                *last = voiced(*last, half).unwrap_or(*last);
            }
            continue;
        }
        if c == '\u{0E33}' {
            // Thai "am" is a sign over the letter and an "aa": some keyboards write both.
            out.extend(['\u{0E4D}', '\u{0E32}']);
        } else if is_mark(c) {
            if is_thai(c) {
                out.push(c);
            }
        } else if c.is_alphanumeric() {
            match out.last().and_then(|b| syllable(*b, c)) {
                Some(s) => {
                    out.pop();
                    out.push(s);
                }
                None => out.extend(c.to_lowercase()),
            }
        } else if out.last().is_some_and(|l| *l != ' ') {
            out.push(' ');
        }
    }
    if out.last() == Some(&' ') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_text(text: &str) -> String {
        run_of(text).into_iter().collect()
    }

    #[test]
    fn runs_read_every_way_of_writing_a_character() {
        for (a, b) in [
            // Half-width kana with sound marks, loose sound marks.
            ("ﾌﾞﾛｯｸ", "ブロック"),
            ("フ\u{3099}ロック", "ブロック"),
            ("ハ\u{309A}スワート\u{3099}", "パスワード"),
            // A radical for the character it is drawn like; a compatibility ideograph.
            ("⽀払う", "支払う"),
            ("\u{F9C7}", "\u{5289}"),
            // Hangul letters for a syllable.
            ("\u{1109}\u{1161}\u{11A8}\u{110C}\u{1166}", "삭제"),
            // Invisible characters, a stray accent, full-width letters, punctuation.
            ("削\u{200B}除", "削除"),
            ("削\u{301}除", "削除"),
            ("ＡＢ・削除…", "ab 削除"),
            ("น\u{E4D}\u{E32}", "น\u{E33}"),
        ] {
            assert_eq!(run_text(a), run_text(b), "{a:?}");
        }
        assert_eq!(run_text("  写真 (3)、削除 "), "写真 3 削除");
        // Every kana that takes a sound mark composes to the precomposed one.
        for (u, half) in (0x3041..=0x30FFu32).flat_map(|u| [(u, false), (u, true)]) {
            let Some(c) = char::from_u32(u) else { continue };
            if let Some(v) = voiced(c, half) {
                assert_eq!(base_of(v), c, "{c} {half}");
                assert_ne!(v, c);
            }
        }
        assert_eq!(voiced('は', true), Some('ぱ'));
        assert_eq!(voiced('ツ', false), Some('ヅ'));
        assert_eq!(voiced('ナ', false), None);
        assert_eq!(voiced('カ', true), None);
    }

    #[test]
    fn the_lists_have_one_character_per_code_point() {
        assert_eq!(WIDE_KANA.chars().count(), 0xFF9D - 0xFF66 + 1);
        assert_eq!(RADICALS.chars().count(), 0x2FD5 - 0x2F00 + 1);
        assert!(ARABIC_FORMS
            .windows(2)
            .all(|w| matches!(w, [a, b] if a.0 < b.0)));
    }

    #[test]
    fn arabic_and_hebrew_words_match_with_their_prefixes() {
        let forms = |w: &str| {
            let mut out = Vec::new();
            each_form(w, |f, _| out.push(f.to_owned()));
            out
        };
        assert!(forms("والحذف").contains(&"حذف".to_owned()));
        assert!(forms("למחיקה").contains(&"מחיקה".to_owned()));
        // Two letters are too few to be a word behind a prefix.
        assert_eq!(forms("برد"), ["برد"]);
        assert_eq!(forms("delete"), ["delete"]);
        assert_eq!(fold_arabic("حـــذف"), "حذف");
        assert_eq!(fold_arabic("\u{FEA3}\u{FEAC}\u{FED1}"), "حذف");
        assert_eq!(fold_arabic("ﻻ"), "لا");
    }

    #[test]
    fn hindi_words_keep_their_vowel_signs() {
        assert_eq!(hindi_words("हटाएँ"), hindi_words("हटाएं"));
        assert_eq!(hindi_words("ख़रीदें"), hindi_words("खरीदें"));
        assert_ne!(hindi_words("भेजें"), hindi_words("भज"));
        assert_eq!(hindi_words("संदेश भेजें (3)").len(), 3);
    }
}
