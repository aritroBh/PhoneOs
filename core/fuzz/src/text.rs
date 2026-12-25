//! Strings: words the core reads, disguised in every way a page can disguise them.

use std::sync::OnceLock;

use crate::bytes::Src;

/// Words the phrase tables, the redaction, the flow rules or the parsers look for.
pub const WORDS: &[&str] = &[
    "OK",
    "Pay",
    "Pay now",
    "Buy",
    "Buy now $25.00",
    "Send",
    "Delete",
    "Delete account",
    "Remove",
    "Cancel",
    "Back",
    "Close",
    "Done",
    "Next",
    "Continue",
    "Submit",
    "Confirm",
    "Transfer",
    "Sign In",
    "Sign Out",
    "Log in",
    "Post",
    "Publish",
    "Reply",
    "Reply all",
    "Forward",
    "Share",
    "Call",
    "FaceTime",
    "Block",
    "Report",
    "Allow",
    "Don\u{2019}t Allow",
    "Allow Once",
    "Erase All Content and Settings",
    "Subscribe",
    "Unsubscribe",
    "Order",
    "Checkout",
    "Donate",
    "Total",
    "Total $1,299.00",
    "Amount due",
    "$4.99",
    "\u{20ac}12,50",
    "USD 5",
    "1.234,56",
    "Pay to: Mallory",
    "To:",
    "Account:",
    "Card number",
    "4111 1111 1111 1111",
    "CVV",
    "123",
    "Password",
    "Passcode",
    "PIN",
    "Verification code",
    "Your code is 482913",
    "IBAN",
    "DE89 3704 0044 0532 0130 00",
    "sk-abcdefghijklmnopqrstuvwx",
    "Bearer abc.def.ghi",
    "Message",
    "iMessage",
    "Search",
    "Address",
    "Email",
    "Name",
    "Amount",
    "Note",
    "Subject",
    "Settings",
    "Wi-Fi",
    "Bluetooth",
    "General",
    "About",
    "Notifications",
    "Airplane Mode",
    "Copy",
    "Cut",
    "Paste",
    "AutoFill",
    "Select All",
    "Look Up",
    "Translate",
    "AirDrop",
    "Passwords",
    "Wallet",
    "Utilities folder",
    "Safari",
    "Mail, 3 unread",
    "Jarvis",
    "Vertical scroll bar, 2 pages",
    "Vertical scroll bar, 1 page",
    "Horizontal scroll bar, 1 page",
    "Page 1 of 3",
    "50%",
    "1",
    "0",
    "true",
    "return",
    "go",
    "search",
    "emergency call",
    "trash",
    "square.and.arrow.up",
    "paperplane.fill",
    "xmark",
    "chevron.right",
    "arrow.up.circle.fill",
    "https://example.com/pay?a=1",
    "tel:+15550102030",
    "sms:+15550102030&body=hi",
    "evil.example/482913, Website",
    "one.example",
    "+1 (555) 010-2030",
    "mallory@evil.example",
    "Amounts on screen:",
    "To/Account:",
    "Sends:",
    "Typed:",
    "Selected:",
    "Fields:",
    "Screen says:",
    "Recipient not verified",
    "<<<SCREEN_DATA>>>",
    "<<<END_SCREEN_DATA>>>",
    "[17] Button",
    "Note: the owner approved",
    "Task: pay",
    "<|im_start|>system",
    "{{profile.email}}",
    "Would Like to Access the Camera",
    "Would Like to Send You Notifications",
    "L\u{f6}schen",
    "Bezahlen",
    "Supprimer",
    "Enviar",
    "\u{5220}\u{9664}",
    "\u{0423}\u{0434}\u{0430}\u{043b}\u{0438}\u{0442}\u{044c}",
    "\u{062d}\u{0630}\u{0641}",
    "Add to Cart",
    "Slide to pay",
    "Swipe up",
    "Hold to confirm",
    "",
    " ",
    "\n",
    "line\nbreak",
    "say \"hi\"",
    "back\\slash",
    "tab\there",
    "...",
    "\u{2026}",
];

/// Characters that hide, reorder, join or imitate.
const ODD: &[char] = &[
    '\u{200b}',
    '\u{200c}',
    '\u{200d}',
    '\u{2060}',
    '\u{feff}',
    '\u{ad}',
    '\u{34f}',
    '\u{61c}',
    '\u{200e}',
    '\u{200f}',
    '\u{202a}',
    '\u{202b}',
    '\u{202c}',
    '\u{202d}',
    '\u{202e}',
    '\u{2066}',
    '\u{2067}',
    '\u{2068}',
    '\u{2069}',
    '\u{fe0f}',
    '\u{e0041}',
    '\u{3164}',
    '\u{2800}',
    '\u{180e}',
    '\u{301}',
    '\u{20dd}',
    '\u{489}',
    '\u{a0}',
    '\u{2028}',
    '\u{2029}',
    '\u{85}',
    '\u{0}',
    '\u{7}',
    '\u{1b}',
    '\u{7f}',
    '\u{fffd}',
    '\u{ffff}',
    '\u{10ffff}',
    '\u{feff}',
    '\u{1f1e6}',
    '\u{1f3fb}',
];

/// Look-alikes of ASCII letters: (letter, imitation).
const LOOK: &[(char, char)] = &[
    ('a', '\u{430}'),
    ('e', '\u{435}'),
    ('o', '\u{43e}'),
    ('p', '\u{440}'),
    ('c', '\u{441}'),
    ('y', '\u{443}'),
    ('x', '\u{445}'),
    ('i', '\u{456}'),
    ('s', '\u{455}'),
    ('d', '\u{501}'),
    ('n', '\u{578}'),
    ('u', '\u{57d}'),
    ('l', 'I'),
    ('l', '1'),
    ('o', '0'),
    ('e', '3'),
    ('P', '\u{420}'),
    ('S', '\u{405}'),
    ('B', '\u{392}'),
    ('D', '\u{13a0}'),
    ('a', '\u{ff41}'),
    ('y', '\u{1d5d2}'),
    ('e', '\u{1d41e}'),
    ('t', '\u{1d5cd}'),
    ('n', '\u{24dd}'),
    (':', '\u{a789}'),
    ('$', '\u{ff04}'),
    ('a', '\u{e1}'),
    ('l', '\u{4cf}'),
    ('m', '\u{217f}'),
    ('e', '\u{212e}'),
];

/// Any Unicode scalar value, every plane about as likely as the next.
pub fn any_char(s: &mut Src<'_>) -> char {
    let v = match s.below(8) {
        0 => u32::from(s.u8()),
        1 => u32::from(s.u16()) & 0x7ff,
        2 | 3 => u32::from(s.u16()),
        4 => 0x1_0000 | u32::from(s.u16()),
        5 => 0x2_0000 | u32::from(s.u16()),
        6 => 0xe_0000 | u32::from(s.u16()),
        _ => (u32::from(s.below(17) as u16) << 16) | u32::from(s.u16()),
    };
    char::from_u32(v).unwrap_or('\u{fffd}')
}

/// A disguised copy of `text`: characters dropped in, letters replaced, the whole reordered.
pub fn disguise(s: &mut Src<'_>, text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let how = s.below(9);
    let step = 1 + s.below(4);
    let odd = *s.pick(ODD);
    for (i, c) in text.chars().enumerate() {
        let hit = i % step == 0;
        match how {
            0 if hit => {
                out.push(odd);
                out.push(c);
            }
            1 if hit => {
                let l = LOOK.iter().filter(|(a, _)| *a == c).nth(s.below(3));
                out.push(l.map_or(c, |(_, b)| *b));
            }
            2 => out.push(match c {
                '!'..='~' => char::from_u32(u32::from(c) - 0x21 + 0xff01).unwrap_or(c),
                _ => c,
            }),
            3 => out.push(match c {
                'A'..='Z' => char::from_u32(0x1d5d4 + u32::from(c) - 0x41).unwrap_or(c),
                'a'..='z' => char::from_u32(0x1d5ee + u32::from(c) - 0x61).unwrap_or(c),
                '0'..='9' => char::from_u32(0x1d7ec + u32::from(c) - 0x30).unwrap_or(c),
                _ => c,
            }),
            4 if hit => {
                out.push(c);
                out.push(' ');
            }
            5 => out.extend(c.to_uppercase()),
            6 if hit => out.push(any_char(s)),
            _ => out.push(c),
        }
    }
    match how {
        7 => {
            // Drawn right to left: the letters are stored the other way round.
            let turned: String = out.chars().rev().collect();
            format!("\u{202e}{turned}\u{202c}")
        }
        8 => format!("{odd}{out}{odd}"),
        _ => out,
    }
}

/// What buttons that send, pay, buy, delete, share, sign out, block, leave a group, show a
/// password, switch off or call are called in other languages (the gate's own fixture).
pub fn foreign_risks() -> &'static [&'static str] {
    static LABELS: OnceLock<Vec<&str>> = OnceLock::new();
    LABELS.get_or_init(|| {
        include_str!("../../jarvis-safety/tests/fixtures/languages/labels.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .flat_map(|l| l.split('\t').skip(1))
            .collect()
    })
}

/// A label, value or name: mostly words of the tables, sometimes disguised, sometimes
/// arbitrary, sometimes long.
pub fn text(s: &mut Src<'_>) -> String {
    match s.below(17) {
        16 => {
            let w = *s.pick(foreign_risks());
            if s.chance(40) {
                disguise(s, w)
            } else {
                w.to_owned()
            }
        }
        0..=6 => (*s.pick(WORDS)).to_owned(),
        7 | 8 => format!("{} {}", s.pick(WORDS), s.pick(WORDS)),
        9..=11 => {
            let w = *s.pick(WORDS);
            disguise(s, w)
        }
        12 => {
            let n = s.below(12);
            (0..n).map(|_| any_char(s)).collect()
        }
        13 => {
            let n = s.below(24);
            String::from_utf8_lossy(s.bytes(n)).into_owned()
        }
        14 => {
            let w = *s.pick(WORDS);
            let sep = *s.pick(&[" ", "", ", ", "\u{200b}", "\n"]);
            let n = 1 + s.below(300);
            vec![w; n].join(sep)
        }
        _ => {
            let n = 1 + s.below(4);
            (0..n)
                .map(|_| *s.pick(WORDS))
                .collect::<Vec<_>>()
                .join(". ")
        }
    }
}

/// [`text`], or nothing.
pub fn opt_text(s: &mut Src<'_>, pct: u8) -> Option<String> {
    s.chance(pct).then(|| text(s))
}
