//! Review pass 41 (F1): the order a text is drawn in.
//!
//! A text is stored in the order it is written and drawn in the order the Unicode
//! Bidirectional Algorithm gives it (UAX #9, Unicode 15.1). A right-to-left letter, digit,
//! sign or mark, an Arabic digit or a direction control turns the words, numbers and signs
//! beside it around: after a right-to-left mark `|Cal` is drawn `Cal|`, `1|5` as `5|1`, and
//! `-.1` as `1.-`. What the gate reads in the stored order is then not what the owner sees.
//!
//! [`by_eye`] gives what is seen, for the gate to read as well
//! (`classify::drawn_otherwise`): a text whose drawn order says something its stored order
//! does not cannot be read. The algorithm is written out here (rules P2 to L2) and takes the
//! classes of the characters from the Unicode data ([`crate::compat::BIDI_CLASSES`]).
//!
//! The direction of a paragraph is the host's choice, so both are read. Not seen: a direction
//! the host gives a text that holds nothing that turns (`1-Cal` in a right-to-left page), and
//! where a line is wrapped.

use crate::compat::{BIDI_BRACKETS, BIDI_CLASSES};
use crate::norm::{is_mark, is_rtl};
use crate::text::{fold_digit, is_digit};

/// Bidi_Class (UAX #9, table 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// Left-to-right letters.
    L,
    /// Right-to-left letters, digits (NKo, Adlam), signs and marks, but for the Arabic ones.
    R,
    /// Arabic letters.
    Al,
    /// European digits.
    En,
    /// `+` and `-`.
    Es,
    /// Currency signs, `%`, `#`.
    Et,
    /// Arabic digits.
    An,
    /// `,` `.` `:` `/`.
    Cs,
    /// Marks written onto a letter.
    Nsm,
    /// Drawn as nothing.
    Bn,
    /// The end of a paragraph.
    B,
    /// A tab.
    S,
    /// Spaces.
    Ws,
    /// Every other sign.
    On,
    /// The explicit controls.
    Lre,
    Rle,
    Lro,
    Rlo,
    Pdf,
    Lri,
    Rli,
    Fsi,
    Pdi,
}

use Class::{
    Al, An, Bn, Cs, En, Es, Et, Fsi, Lre, Lri, Lro, Nsm, On, Pdf, Pdi, Rle, Rli, Rlo, Ws, B, L, R,
    S,
};

/// `c`'s Bidi_Class.
fn class(c: char) -> Class {
    if c.is_ascii_alphabetic() {
        return L;
    }
    let u = u32::from(c);
    match u {
        0x202A => Lre,
        0x202B => Rle,
        0x202C => Pdf,
        0x202D => Lro,
        0x202E => Rlo,
        0x2066 => Lri,
        0x2067 => Rli,
        0x2068 => Fsi,
        0x2069 => Pdi,
        _ => {
            let k = BIDI_CLASSES.partition_point(|&(_, hi, _)| hi < u);
            match BIDI_CLASSES.get(k) {
                Some(&(lo, _, class)) if lo <= u => class,
                _ if is_rtl(c) => R,
                _ if is_mark(c) => Nsm,
                _ => L,
            }
        }
    }
}

/// Whether anything in `text` can change the order it is drawn in, whatever the direction of
/// its paragraph: a character of class R, AL or AN, or a direction control.
pub(crate) fn may_turn(text: &str) -> bool {
    // The first such character is U+0590.
    text.chars().any(|c| {
        c >= '\u{590}'
            && matches!(
                class(c),
                R | Al | An | Lre | Rle | Lro | Rlo | Pdf | Lri | Rli | Fsi | Pdi
            )
    })
}

fn at<T: Copy>(v: &[T], i: usize) -> Option<T> {
    v.get(i).copied()
}

fn put<T>(v: &mut [T], i: usize, x: T) {
    if let Some(place) = v.get_mut(i) {
        *place = x;
    }
}

fn is_initiator(c: Class) -> bool {
    matches!(c, Lri | Rli | Fsi)
}

/// The direction of level `n`.
fn direction(n: u8) -> Class {
    if n.is_multiple_of(2) {
        L
    } else {
        R
    }
}

/// For each isolate initiator of `t` where its isolate ends, and which of the ends belong to
/// one (BD9).
fn isolates(t: &[Class]) -> (Vec<Option<usize>>, Vec<bool>) {
    let (mut end, mut ends) = (vec![None; t.len()], vec![false; t.len()]);
    let mut open = Vec::new();
    for (i, &c) in t.iter().enumerate() {
        if is_initiator(c) {
            open.push(i);
        } else if c == Pdi {
            if let Some(o) = open.pop() {
                put(&mut end, o, Some(i));
                put(&mut ends, i, true);
            }
        }
    }
    (end, ends)
}

/// Whether the first strong character of `t[from..to]` outside its isolates is a
/// right-to-left one (P2, P3); `None` without one.
fn first_strong(t: &[Class], end: &[Option<usize>], from: usize, to: usize) -> Option<bool> {
    let mut i = from;
    while i < to {
        match at(t, i)? {
            L => return Some(false),
            R | Al => return Some(true),
            c if is_initiator(c) => i = at(end, i)??,
            _ => {}
        }
        i += 1;
    }
    None
}

/// The deepest embedding there is (BD2).
const MAX_DEPTH: u8 = 125;

/// The levels the direction controls give (X1 to X9): `None` for the characters they take
/// out. An override gives its characters its class in `t`.
fn explicit(t: &mut [Class], base: u8, end: &[Option<usize>]) -> Vec<Option<u8>> {
    let mut level = vec![None; t.len()];
    // (level, what an override makes of each character, an isolate's)
    let mut open: Vec<(u8, Option<Class>, bool)> = Vec::new();
    let (mut isolates_over, mut embeddings_over, mut isolates) = (0usize, 0usize, 0usize);
    for i in 0..t.len() {
        let Some(c) = at(t, i) else { break };
        let (now, over, isolate) = open.last().copied().unwrap_or((base, None, false));
        // The next deeper level of a direction, when there is one.
        let deeper = |rtl: bool| {
            let n = now + 1;
            let n = if n.is_multiple_of(2) == rtl { n + 1 } else { n };
            (n <= MAX_DEPTH && isolates_over == 0 && embeddings_over == 0).then_some(n)
        };
        match c {
            Rle | Lre | Rlo | Lro => match deeper(matches!(c, Rle | Rlo)) {
                Some(n) => {
                    let over = match c {
                        Rlo => Some(R),
                        Lro => Some(L),
                        _ => None,
                    };
                    open.push((n, over, false));
                }
                None if isolates_over == 0 => embeddings_over += 1,
                None => {}
            },
            Rli | Lri | Fsi => {
                put(&mut level, i, Some(now));
                let rtl = match c {
                    Fsi => {
                        let to = at(end, i).flatten().unwrap_or(t.len());
                        first_strong(t, end, i + 1, to).unwrap_or(false)
                    }
                    c => c == Rli,
                };
                match deeper(rtl) {
                    Some(n) => {
                        isolates += 1;
                        open.push((n, None, true));
                    }
                    None => isolates_over += 1,
                }
                if let Some(o) = over {
                    put(t, i, o);
                }
            }
            Pdi => {
                if isolates_over > 0 {
                    isolates_over -= 1;
                } else if isolates > 0 {
                    embeddings_over = 0;
                    while open.last().is_some_and(|o| !o.2) {
                        open.pop();
                    }
                    open.pop();
                    isolates -= 1;
                }
                let (now, over, _) = open.last().copied().unwrap_or((base, None, false));
                put(&mut level, i, Some(now));
                if let Some(o) = over {
                    put(t, i, o);
                }
            }
            Pdf => {
                if isolates_over == 0 {
                    if embeddings_over > 0 {
                        embeddings_over -= 1;
                    } else if !isolate {
                        open.pop();
                    }
                }
            }
            Bn => {}
            B => put(&mut level, i, Some(base)),
            _ => {
                put(&mut level, i, Some(now));
                if let Some(o) = over {
                    put(t, i, o);
                }
            }
        }
    }
    level
}

/// One isolating run sequence (BD13): its characters, and the directions that stand before
/// and after it (X10).
struct Sequence {
    at: Vec<usize>,
    before: Class,
    after: Class,
}

/// The sequences of a paragraph with classes `t` and `level`s.
fn sequences(
    t: &[Class],
    level: &[Option<u8>],
    base: u8,
    end: &[Option<usize>],
    ends: &[bool],
) -> Vec<Sequence> {
    let kept: Vec<(usize, u8)> = level
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.map(|l| (i, l)))
        .collect();
    let runs: Vec<&[(usize, u8)]> = kept.chunk_by(|a, b| a.1 == b.1).collect();
    let mut out = Vec::new();
    let mut from = 0usize;
    let mut starts = Vec::with_capacity(runs.len());
    for run in &runs {
        starts.push(from);
        from += run.len();
    }
    for (run, &start) in runs.iter().zip(&starts) {
        let Some(&(first, l)) = run.first() else {
            continue;
        };
        if at(t, first) == Some(Pdi) && at(ends, first) == Some(true) {
            // Continues the sequence its isolate interrupted.
            continue;
        }
        let mut seq: Vec<usize> = run.iter().map(|r| r.0).collect();
        // Where the sequence goes on in `kept`.
        let mut next = start + run.len();
        while let Some(&last) = seq.last() {
            if !at(t, last).is_some_and(is_initiator) {
                break;
            }
            let Some(closing) = at(end, last).flatten() else {
                break;
            };
            let Some(k) = runs
                .iter()
                .position(|r| r.first().is_some_and(|f| f.0 == closing))
            else {
                break;
            };
            seq.extend(runs.get(k).into_iter().flat_map(|r| r.iter().map(|x| x.0)));
            next = at(&starts, k).unwrap_or(0) + runs.get(k).map_or(0, |r| r.len());
        }
        let level_at = |k: Option<usize>| k.and_then(|k| at(&kept, k)).map_or(base, |x| x.1);
        let unclosed = seq
            .last()
            .is_some_and(|&i| at(t, i).is_some_and(is_initiator));
        out.push(Sequence {
            before: direction(l.max(level_at(start.checked_sub(1)))),
            after: direction(l.max(if unclosed { base } else { level_at(Some(next)) })),
            at: seq,
        });
    }
    out
}

/// L for a left-to-right character, R for a right-to-left one or a number, else nothing.
fn strong(c: Class) -> Option<Class> {
    match c {
        L => Some(L),
        R | En | An => Some(R),
        _ => None,
    }
}

/// The weak classes of a sequence (W1 to W7).
fn weak(s: &mut [Class], before: Class) {
    let mut last = before;
    for c in s.iter_mut() {
        if *c == Nsm {
            *c = if is_initiator(last) || last == Pdi {
                On
            } else {
                last
            };
        }
        last = *c;
    }
    let mut last = before;
    for c in s.iter_mut() {
        match *c {
            L | R | Al => last = *c,
            En if last == Al => *c = An,
            _ => {}
        }
    }
    for c in s.iter_mut().filter(|c| **c == Al) {
        *c = R;
    }
    // One separator between two numbers.
    for i in 1..s.len().saturating_sub(1) {
        let (Some(a), Some(c), Some(b)) = (at(s, i - 1), at(s, i), at(s, i + 1)) else {
            break;
        };
        if a == b && ((c == Es && a == En) || (c == Cs && matches!(a, En | An))) {
            put(s, i, a);
        }
    }
    // Signs that go with the number beside them.
    let mut i = 0;
    while i < s.len() {
        let n = s.iter().skip(i).take_while(|c| **c == Et).count();
        let beside =
            i.checked_sub(1).and_then(|k| at(s, k)) == Some(En) || at(s, i + n) == Some(En);
        if n > 0 && beside {
            s.iter_mut().skip(i).take(n).for_each(|c| *c = En);
        }
        i += n.max(1);
    }
    let mut last = before;
    for c in s.iter_mut() {
        match *c {
            Es | Et | Cs => *c = On,
            L | R => last = *c,
            En if last == L => *c = L,
            _ => {}
        }
    }
}

/// The closing bracket `c` opens, if it opens one (the two forms of `〈` are one).
fn closes(c: char) -> Option<u32> {
    let u = match u32::from(c) {
        0x2329 => 0x3008,
        u => u,
    };
    let k = BIDI_BRACKETS.partition_point(|b| b.0 < u);
    BIDI_BRACKETS.get(k).filter(|b| b.0 == u).map(|b| b.1)
}

/// The most brackets open at once that are paired (BD16).
const MAX_BRACKETS: usize = 63;

/// The bracket pairs of a sequence (BD16), in the order of their opening ones.
fn pairs(s: &[Class], chars: &[char]) -> Vec<(usize, usize)> {
    let mut open: Vec<(u32, usize)> = Vec::new();
    let mut out = Vec::new();
    for (k, (&class, &c)) in s.iter().zip(chars).enumerate() {
        if class != On {
            continue;
        }
        if let Some(close) = closes(c) {
            if open.len() == MAX_BRACKETS {
                break;
            }
            open.push((close, k));
            continue;
        }
        let u = match u32::from(c) {
            0x232A => 0x3009,
            u => u,
        };
        if let Some(p) = open.iter().rposition(|o| o.0 == u) {
            if let Some(&(_, from)) = open.get(p) {
                out.push((from, k));
            }
            open.truncate(p);
        }
    }
    out.sort_unstable();
    out
}

/// The brackets and the neutral characters of a sequence of level `l` (N0 to N2). `marks`:
/// which of its characters were marks before [`weak`].
fn neutral(s: &mut [Class], chars: &[char], marks: &[bool], l: u8, before: Class, after: Class) {
    let own = direction(l);
    for (o, c) in pairs(s, chars) {
        let inside = || s.iter().take(c).skip(o + 1).filter_map(|&x| strong(x));
        let to = if inside().any(|d| d == own) {
            Some(own)
        } else if let Some(other) = inside().next() {
            let context = s.iter().take(o).rev().find_map(|&x| strong(x));
            Some(if context.unwrap_or(before) == other {
                other
            } else {
                own
            })
        } else {
            None
        };
        if let Some(d) = to {
            for k in [o, c] {
                put(s, k, d);
                let more = marks.iter().skip(k + 1).take_while(|m| **m).count();
                s.iter_mut().skip(k + 1).take(more).for_each(|x| *x = d);
            }
        }
    }
    // What stands between two characters of one direction takes it, else the level's.
    let is_neutral = |c: &Class| matches!(c, B | S | Ws | On | Fsi | Lri | Rli | Pdi);
    let mut i = 0;
    while i < s.len() {
        let n = s.iter().skip(i).take_while(|c| is_neutral(c)).count();
        if n > 0 {
            let left = i.checked_sub(1).and_then(|k| at(s, k)).and_then(strong);
            let right = at(s, i + n).and_then(strong);
            let (left, right) = (left.unwrap_or(before), right.unwrap_or(after));
            let d = if left == right { left } else { own };
            s.iter_mut().skip(i).take(n).for_each(|c| *c = d);
        }
        i += n.max(1);
    }
}

/// The level of each character of a paragraph of level `base` (X1 to L1, as if it were one
/// line); `None` for those the algorithm takes out. `first`: their classes.
fn levels(chars: &[char], first: &[Class], base: u8) -> Vec<Option<u8>> {
    let mut t = first.to_vec();
    let controls = |c: &Class| {
        matches!(
            c,
            Bn | B | Lre | Rle | Lro | Rlo | Pdf | Lri | Rli | Fsi | Pdi
        )
    };
    let (mut level, all) = if first.iter().any(controls) {
        let (end, ends) = isolates(first);
        let level = explicit(&mut t, base, &end);
        let all = sequences(first, &level, base, &end, &ends);
        (level, all)
    } else {
        // Nothing but its own direction: one sequence.
        let whole = Sequence {
            at: (0..first.len()).collect(),
            before: direction(base),
            after: direction(base),
        };
        (vec![Some(base); first.len()], vec![whole])
    };
    for seq in all {
        let l = seq.at.first().and_then(|&i| at(&level, i)).flatten();
        let l = l.unwrap_or(base);
        let mut s: Vec<Class> = seq.at.iter().filter_map(|&i| at(&t, i)).collect();
        let here: Vec<char> = seq.at.iter().filter_map(|&i| at(chars, i)).collect();
        let marks: Vec<bool> = s.iter().map(|c| *c == Nsm).collect();
        weak(&mut s, seq.before);
        neutral(&mut s, &here, &marks, l, seq.before, seq.after);
        for (&i, c) in seq.at.iter().zip(&s) {
            let more = match (l.is_multiple_of(2), c) {
                (true, R) | (false, L | En | An) => 1,
                (true, En | An) => 2,
                _ => 0,
            };
            put(&mut level, i, Some(l + more));
        }
    }
    // L1: spaces before a tab or at the end are of the paragraph's direction.
    let mut trailing = true;
    for (l, c) in level.iter_mut().zip(first).rev() {
        match c {
            B | S => trailing = true,
            Ws | Fsi | Lri | Rli | Pdi => {}
            // Taken out: neither here nor there.
            Bn | Rle | Lre | Rlo | Lro | Pdf => continue,
            _ => trailing = false,
        }
        if trailing {
            *l = Some(base);
        }
    }
    level
}

/// The characters of one line, from left to right as they are drawn (L2).
fn visual(level: &[Option<u8>]) -> Vec<(usize, u8)> {
    let mut out: Vec<(usize, u8)> = level
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.map(|l| (i, l)))
        .collect();
    let top = out.iter().map(|x| x.1).max().unwrap_or(0);
    for l in (1..=top).rev() {
        let mut rest: &mut [(usize, u8)] = &mut out;
        while !rest.is_empty() {
            let n = rest.iter().take_while(|x| x.1 >= l).count();
            let (run, more) = rest.split_at_mut(n);
            run.reverse();
            let skip = more.iter().take_while(|x| x.1 < l).count();
            rest = more.split_at_mut(skip).1;
        }
    }
    out
}

/// What stands for a word of the letters the reader does not know: a letter no table reads
/// (Bengali KA), often enough that no such word passes for the short name of a currency in
/// another script ([`crate::shape::dotted_abbreviation`]).
const HIDDEN: &str = "\u{995}\u{995}\u{995}\u{995}\u{995}";

/// `line` as someone who reads the letters of one direction sees it: each word of the other
/// one as [`HIDDEN`] (`a.m.` is one word).
fn seen(line: impl Iterator<Item = char>, right_to_left: bool) -> String {
    let mut out = String::new();
    for c in line {
        if is_digit(c) {
            out.push(fold_digit(c));
        } else if c.is_alphabetic() && is_rtl(c) != right_to_left {
            let word = out.trim_end_matches('.');
            if word.ends_with(HIDDEN) {
                out.truncate(word.len());
            } else {
                out.push_str(HIDDEN);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether two orders of one text can say nothing different: the same stretches between the
/// hidden words, each glued to one or apart from it as before, and the same at the start and
/// at the end, where a word can say more than elsewhere ([`crate::lang`]). A number alone says
/// nothing anywhere: most texts that turn are a sentence in a right-to-left language with a
/// number in it.
fn says_the_same(a: &str, b: &str) -> bool {
    let stretches = |s: &str| -> Vec<String> {
        let last = s.matches(HIDDEN).count();
        let apart = |c: Option<char>| c.is_none_or(char::is_whitespace);
        s.split(HIDDEN)
            .enumerate()
            .map(|(i, part)| {
                let text = part.trim();
                let before = i > 0 && !apart(part.chars().next());
                let after = i < last && !apart(part.chars().next_back());
                match text {
                    "" => String::new(),
                    text => format!(
                        "{}{text}{}",
                        if before { "<" } else { "" },
                        if after { ">" } else { "" }
                    ),
                }
            })
            .collect()
    };
    let number = |s: &str| {
        let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        let within = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | ':');
        s.chars().all(within) && digit(s.chars().next()) && digit(s.chars().next_back())
    };
    let (mut a, mut b) = (stretches(a), stretches(b));
    let edges = |s: &[String]| {
        [s.first(), s.last()].map(|e| e.filter(|e| !number(e)).cloned().unwrap_or_default())
    };
    if edges(&a) != edges(&b) {
        return false;
    }
    for s in [&mut a, &mut b] {
        s.retain(|p| !p.is_empty());
        s.sort_unstable();
    }
    a == b
}

/// Whether `c`, of class `class`, ends a line: of a paragraph (class B), or within one.
fn ends_line(c: char, class: Class) -> bool {
    matches!(c, '\u{B}' | '\u{C}' | '\u{2028}') || class == B
}

/// Whether anything is drawn for `c`, of class `class`: not for what the algorithm takes out,
/// nor for a control or mark that only turns things.
fn is_drawn(c: char, class: Class) -> bool {
    !matches!(c, '\u{200E}' | '\u{200F}' | '\u{61C}')
        && !matches!(
            class,
            Bn | Lre | Rle | Lro | Rlo | Pdf | Lri | Rli | Fsi | Pdi
        )
}

/// What the owner sees of `text`, for each direction its paragraphs may have: what is drawn,
/// from left to right, with the right-to-left letters as letters nobody reads; and from right
/// to left, numbers as they stand, with the left-to-right letters so. Without the texts that
/// say the same as the stored order does ([`says_the_same`]).
pub(crate) fn by_eye(text: &str) -> Vec<String> {
    let text: Vec<(char, Class)> = text.chars().map(|c| (c, class(c))).collect();
    // The characters of each line as they are stored, and with their levels from left to right
    // as they are drawn, by the paragraph's direction.
    let mut stored: Vec<Vec<char>> = Vec::new();
    let mut drawn: [Vec<Vec<(char, u8)>>; 2] = [Vec::new(), Vec::new()];
    for paragraph in text.split_inclusive(|x| x.1 == B) {
        let (chars, first): (Vec<char>, Vec<Class>) = paragraph.iter().copied().unzip();
        let shown = |x: &(char, Class)| is_drawn(x.0, x.1) && !ends_line(x.0, x.1);
        let lines = || paragraph.split_inclusive(|x| ends_line(x.0, x.1));
        stored.extend(lines().map(|l| l.iter().copied().filter(shown).map(|x| x.0).collect()));
        for (base, drawn) in [0, 1].into_iter().zip(&mut drawn) {
            let level = levels(&chars, &first, base);
            let mut from = 0usize;
            for line in lines() {
                let here = level.get(from..from + line.len()).unwrap_or_default();
                let line_drawn = visual(here)
                    .into_iter()
                    .filter_map(|(i, l)| at(line, i).filter(shown).map(|x| (x.0, l)));
                drawn.push(line_drawn.collect());
                from += line.len();
            }
        }
    }
    let mut out: Vec<String> = Vec::new();
    for right_to_left in [false, true] {
        let stored = stored
            .iter()
            .map(|line| seen(line.iter().copied(), right_to_left))
            .collect::<Vec<String>>()
            .join("\n");
        for lines in &mut drawn {
            let drawn = lines
                .iter_mut()
                .map(|line| {
                    if right_to_left {
                        line.reverse();
                        turn_words(line);
                    }
                    seen(line.iter().map(|x| x.0), right_to_left)
                })
                .collect::<Vec<String>>()
                .join("\n");
            if !says_the_same(&drawn, &stored) && !out.contains(&drawn) {
                out.push(drawn);
            }
        }
    }
    out
}

/// `line`, read from right to left, with each number and each word of the other direction the
/// way it is read: a stretch of even levels, but for the spaces and full stops at its ends.
fn turn_words(line: &mut [(char, u8)]) {
    let edge = |c: char| c.is_whitespace() || matches!(c, '.' | ',' | ':' | '!' | '?' | '(' | ')');
    let word = |x: &(char, u8)| x.1.is_multiple_of(2) && !edge(x.0);
    let mut rest = line;
    while let Some(from) = rest.iter().position(word) {
        let stretch = rest.iter().skip(from);
        let last = stretch
            .take_while(|x| x.1.is_multiple_of(2))
            .collect::<Vec<_>>()
            .iter()
            .rposition(|x| word(x))
            .map_or(1, |k| k + 1);
        let (here, more) = rest.split_at_mut(from + last);
        if let Some(stretch) = here.get_mut(from..) {
            stretch.reverse();
        }
        rest = more;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// `text` as it is drawn from left to right in a paragraph of level `base`.
    fn drawn(text: &str, base: u8) -> String {
        let chars: Vec<char> = text.chars().collect();
        let first: Vec<Class> = chars.iter().map(|&c| class(c)).collect();
        visual(&levels(&chars, &first, base))
            .iter()
            .map(|&(i, _)| chars[i])
            .collect()
    }

    #[test]
    fn what_a_right_to_left_character_turns_around() {
        for (text, base, want) in [
            ("De\u{7C3}1te", 0, "De1\u{7C3}te"),
            ("\u{200F}|Cal", 1, "Cal|\u{200F}"),
            ("\u{200F}1-Cal", 1, "Cal-1\u{200F}"),
            ("$\u{5BE}5", 0, "$5\u{5BE}"),
            ("-.\u{7C1}", 1, "\u{7C1}.-"),
            // Two Arabic numbers without any letter.
            ("\u{661}|\u{665}", 0, "\u{665}|\u{661}"),
            // A Hebrew sentence keeps its number's digits.
            ("\u{5D0}\u{5D1} 10:41", 1, "10:41 \u{5D1}\u{5D0}"),
            // Brackets with a word of the other direction in them.
            ("car (\u{5D0}\u{5D1}) x", 0, "car (\u{5D1}\u{5D0}) x"),
            // A right-to-left isolate turns what is in it, and an override the letters.
            ("a \u{2067}1|5\u{2069} b", 0, "a \u{2067}5|1\u{2069} b"),
            ("\u{202E}eteleD\u{202C}", 0, "Delete"),
            ("Delete Account", 1, "Delete Account"),
        ] {
            assert_eq!(drawn(text, base), want, "{text:?}");
        }
    }

    /// What is seen where it is not what is stored, letters of the other direction hidden.
    #[test]
    fn what_is_seen_of_a_text_that_turns() {
        let has = |text: &str, want: &str| by_eye(text).iter().any(|s| s == want);
        assert!(has("\u{200F}|Cal", "Cal|"));
        // Halves of a Russian word, each side of a mark, and a Hebrew word whose letters
        // left-to-right marks keep in the order they are stored in.
        let halves = "\u{43B}\u{438}\u{442}\u{44C}\u{200F}\u{423}\u{434}\u{430}";
        assert!(has(
            halves,
            "\u{423}\u{434}\u{430}\u{43B}\u{438}\u{442}\u{44C}"
        ));
        let letters = "\u{5E7}\u{200E}\u{5D7}\u{200E}\u{5DE}";
        assert!(has(letters, "\u{5DE}\u{5D7}\u{5E7}"));
        // Nothing new in a sentence of one direction, with a number, in its own paragraph.
        for text in [
            "\u{5DE}\u{5D7}\u{5E7} 15:30",
            "\u{5DE}\u{5D7}\u{5E7}!",
            "Delete 5",
        ] {
            let seen = by_eye(text);
            assert!(!seen.iter().any(|s| s == text), "{text:?}: {seen:?}");
        }
        assert!(!may_turn(
            "Delete 5 (caf\u{E9}) \u{524A}\u{9664} \u{200E}iPhone"
        ));
        assert!(may_turn("\u{661}") && may_turn("a\u{2068}b") && may_turn("\u{5D0}"));
    }

    /// The Unicode Consortium's own examples: `BIDI_CHARACTER_TEST` names the file
    /// `BidiCharacterTest.txt` (https://www.unicode.org/Public/15.1.0/ucd/, 91,707 of them; not
    /// in this repository). Each gives a text, the direction of its paragraph, the level of
    /// each character and the order they are drawn in.
    #[test]
    fn the_unicode_examples_are_drawn_as_the_standard_says() {
        let Ok(path) = std::env::var("BIDI_CHARACTER_TEST") else {
            return;
        };
        let file = std::fs::read_to_string(path).unwrap();
        let (mut n, mut wrong) = (0usize, Vec::new());
        for line in file
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let cell: Vec<&str> = line.split(';').collect();
            let chars: Vec<char> = cell[0]
                .split(' ')
                .map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap())
                .collect();
            let t: Vec<Class> = chars.iter().map(|&c| class(c)).collect();
            let auto = first_strong(&t, &isolates(&t).0, 0, t.len()).unwrap_or(false);
            let base = match cell[1] {
                "0" => 0,
                "1" => 1,
                _ => u8::from(auto),
            };
            let level = levels(&chars, &t, base);
            let shown: Vec<String> = level
                .iter()
                .map(|l| l.map_or("x".to_owned(), |l| l.to_string()))
                .collect();
            let order: Vec<String> = visual(&level).iter().map(|x| x.0.to_string()).collect();
            let got = (base.to_string(), shown.join(" "), order.join(" "));
            if (got.0.as_str(), got.1.as_str(), got.2.as_str()) != (cell[2], cell[3], cell[4]) {
                wrong.push(format!("{line}\n  got {got:?}"));
            }
            n += 1;
        }
        println!("{n} examples, {} wrong", wrong.len());
        assert!(n > 90_000, "{n}");
        assert!(
            wrong.is_empty(),
            "{}",
            wrong[..wrong.len().min(10)].join("\n")
        );
    }
}
