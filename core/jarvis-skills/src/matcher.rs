//! Matching the owner's request against skill triggers.
//!
//! Both sides are normalised like `jarvis_memory::intent_key` (case, punctuation,
//! whitespace, spelling variants such as `Wi-Fi`/`wifi`, filler words such as "please" and
//! "the"). Then, per trigger:
//!
//! - **Signs count** (`+ - % $ # @`...): "volume +" is not "volume -", nor "search for C++"
//!   "search for C". Punctuation does not, nor how a sign is written or said (`plus`,
//!   `50 %`); an emoji only when the other side has a different one. See `Said`.
//! - **Literal trigger** (no slots): equal sequences of words and signs score
//!   [`SCORE_EXACT`] and are *exact*. Otherwise an overlap (Dice coefficient) of at least
//!   [`MIN_OVERLAP_PERMILLE`] is a *loose* match scoring up to [`SCORE_OVERLAP_MAX`], unless
//!   the request holds a negating word the trigger lacks ("do not", "never", "stop"...) or
//!   the words that differ include an opposite pair (on/off, enable/disable, open/close,
//!   send/delete, +/-...): those are no match at all.
//! - **Slotted trigger** (`text {contact} {message}`): the literal words must appear in
//!   order (filler words in the request may sit between them) with nothing else outside
//!   the slots. Such a match is exact, unless signs outside the slots differ ("C++ lesson for
//!   Sam" for `C lesson for {who}`): then it is a loose one below [`SCORE_OVERLAP_MAX`]. Every
//!   capture holds at least one
//!   non-filler word (`call the` does not match `call {who}`). Slots before the last start
//!   at their first non-filler word (`text the mom hi` -> contact `mom`) and capture as few
//!   words as possible; the last slot takes the rest as written, leading words included
//!   (`text mom the train is late` -> message `the train is late`). Values are cut
//!   from the original text with the signs and symbols that belong to them (`+49 170`, `-5`,
//!   `$20`, `C++`, see `written`), without a sign that the trigger itself has beside the slot
//!   (`volume + {amount}`). The score grows with the number of literal words (more
//!   specific triggers win), between [`SCORE_SLOTTED_BASE`] and [`SCORE_EXACT`] (exclusive).
//! - A slot may stand for one word of an equivalent phrase: `turn {state} the lights` matches
//!   "turn off the lights", although "turn off" is compared as one word (see `Split`).
//!
//! Each skill reports its best trigger; disabled skills never match. A skill Jarvis comes with
//! ([`SkillKind::BuiltIn`]) matches only exactly, and only where none of the owner's own does.
//! Results are sorted by score, then id.
//!
//! **Only an exact, unambiguous best match may run without asking the owner**
//! ([`Ambiguity::needs_owner_choice`]): when the best two are within [`AMBIGUITY_MARGIN`]
//! the result is ambiguous, and a loose match is only a suggestion.
//!
//! Cost: requests longer than [`MAX_TASK_CHARS`] characters match nothing (checked without
//! scanning the whole text). The request is tokenised once; triggers are parsed once when
//! a skill enters the store ([`crate::SkillStore`] keeps them compiled). Per trigger the
//! work is an `O(W)` check that every literal word occurs, then `O(T × W)` for `T` trigger
//! parts and `W` request words in a scratch table reused across triggers; no backtracking.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use jarvis_memory::EQUIVALENT_PHRASES;
use serde::{Deserialize, Serialize};

use crate::skill::{parse_trigger, Part, Skill, SkillKind};
use crate::store::SkillStore;
use crate::text::{
    is_dash, is_sign, longer_than, opposite, said, said_within, words, Said, Word, NEGATORS,
};

/// Longest request matched, in characters. Longer text matches nothing.
pub const MAX_TASK_CHARS: usize = 500;
/// Score of an exact literal match (scores are per mille, 0 to 1000).
pub const SCORE_EXACT: u32 = 1000;
/// Lowest score of a slotted match.
pub const SCORE_SLOTTED_BASE: u32 = 800;
/// Score added per literal word of a slotted trigger (at most six count).
pub const SCORE_PER_LITERAL: u32 = 30;
/// Highest score of a loose (overlap) literal match.
pub const SCORE_OVERLAP_MAX: u32 = 800;
/// Lowest word overlap (Dice coefficient, per mille) that counts as a loose match.
pub const MIN_OVERLAP_PERMILLE: u32 = 750;
/// Two best matches closer than this (per mille) are ambiguous.
pub const AMBIGUITY_MARGIN: u32 = 50;

/// One skill that matches a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillMatch {
    /// The skill.
    pub skill_id: String,
    /// How well it matches, per mille (see the module docs).
    pub score: u32,
    /// Values captured by the trigger's slots, keyed by parameter name.
    pub args: BTreeMap<String, String>,
    /// The trigger that matched, as written.
    pub matched_trigger: String,
    /// Required parameters the match did not fill (the caller should ask for them).
    #[serde(default)]
    pub missing: Vec<String>,
    /// True for an exact literal match (score 1000) or a fully matched slotted trigger;
    /// false for a loose match (some words or signs differ). Only exact matches may run
    /// without asking.
    #[serde(default)]
    pub exact: bool,
}

/// Ambiguity of a sorted match list.
pub trait Ambiguity {
    /// True when at least two skills match and the best two are within
    /// [`AMBIGUITY_MARGIN`]: report both, do not guess.
    fn is_ambiguous(&self) -> bool;

    /// True when the owner must choose before anything runs: the result is ambiguous, or
    /// the best match is not exact. False for no match at all (nothing to choose) and for a
    /// single clear exact match.
    fn needs_owner_choice(&self) -> bool;
}

impl Ambiguity for [SkillMatch] {
    fn is_ambiguous(&self) -> bool {
        match self {
            [a, b, ..] => a.score.saturating_sub(b.score) < AMBIGUITY_MARGIN,
            _ => false,
        }
    }

    fn needs_owner_choice(&self) -> bool {
        match self.first() {
            None => false,
            Some(best) => !best.exact || self.is_ambiguous(),
        }
    }
}

impl Ambiguity for Vec<SkillMatch> {
    fn is_ambiguous(&self) -> bool {
        self.as_slice().is_ambiguous()
    }

    fn needs_owner_choice(&self) -> bool {
        self.as_slice().needs_owner_choice()
    }
}

/// A trigger parsed once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompiledTrigger {
    /// Index into the skill's `triggers`.
    index: usize,
    parts: Vec<Part>,
    slotted: bool,
    /// Literal words in order.
    lits: Vec<String>,
    split: Option<Split>,
    around: Around,
}

/// What a trigger has outside its slots.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Around {
    /// The text before the first slot, between the slots and behind the last one: one more than
    /// there are slots.
    texts: Vec<String>,
    /// Per slot, the signs directly before and behind it. They are the trigger's, not the
    /// value's.
    beside: Vec<(String, String)>,
    /// What a trigger without slots says.
    said: Said,
}

impl Around {
    fn new(trigger: &str) -> Self {
        let mut texts = Vec::new();
        let mut rest = trigger;
        while let Some((before, slot)) = rest.split_once('{') {
            texts.push(before.to_owned());
            rest = slot.split_once('}').map_or("", |(_, after)| after);
        }
        texts.push(rest.to_owned());
        let signs =
            |s: &str| -> String { s.chars().filter(|c| is_sign(*c) || is_dash(*c)).collect() };
        let letter = |c: char| c.is_alphanumeric();
        let beside = texts
            .iter()
            .zip(texts.iter().skip(1))
            .map(|(before, after)| {
                (
                    signs(before.rsplit(letter).next().unwrap_or("")),
                    signs(after.split(letter).next().unwrap_or("")),
                )
            })
            .collect();
        Self {
            texts,
            beside,
            said: said(trigger),
        }
    }

    /// Whether the request `text` has the trigger's signs, and no others, outside `values`, the
    /// places of the slots' values in the trigger's order.
    fn same_signs(&self, text: &str, values: &[Range<usize>]) -> bool {
        let mut from = 0usize;
        self.texts.iter().enumerate().all(|(i, own)| {
            let value = values.get(i);
            let to = value.map_or(text.len(), |v| v.start);
            let mut said = value
                .and_then(|v| text.get(v.clone()))
                .unwrap_or("")
                .chars();
            let next = said.find(|c| c.is_alphanumeric());
            let asked = text.get(from..to).unwrap_or("");
            from = value.map_or(to, |v| v.end);
            // Read before the same value: a dash is a minus only before a number.
            said_within(own, i > 0, next).same_signs(&said_within(asked, i > 0, next))
        })
    }
}

/// A slot next to a literal word that together may be said as an equivalent phrase. In
/// `turn {state} the lights` said as "turn off the lights", "turn off" reaches the matcher as
/// the one word `disable` ([`EQUIVALENT_PHRASES`]). Such a trigger is also compiled with that
/// word in the place of the literal and the slot; the slot's value is then the phrase's other
/// word, as the owner wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Split {
    /// Index of the merged word in `parts`.
    at: usize,
    slot: String,
    /// The word the slot stands for, in normal form ("off").
    said: &'static str,
    /// Whether that is the phrase's last word (`turn {state}`) or its first (`{verb} off`).
    last: bool,
}

impl CompiledTrigger {
    fn new(index: usize, parts: Vec<Part>, split: Option<Split>, around: Around) -> Self {
        let slotted = split.is_some() || parts.iter().any(|p| matches!(p, Part::Slot(_)));
        let lits = parts
            .iter()
            .filter_map(|p| match p {
                Part::Lit(l) => Some(l.clone()),
                Part::Slot(_) => None,
            })
            .collect();
        Self {
            index,
            parts,
            slotted,
            lits,
            split,
            around,
        }
    }

    /// The trigger once more for every equivalent phrase that a literal and the slot beside
    /// it may be said as. Not when that literal is the only one: `log {what}` is about logging
    /// something and must not take "log in to my bank".
    fn said_as_phrases(&self) -> Vec<Self> {
        if self.lits.len() < 2 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (at, pair) in self.parts.windows(2).enumerate() {
            let (lit, slot, last) = match pair {
                [Part::Lit(l), Part::Slot(s)] => (l, s, true),
                [Part::Slot(s), Part::Lit(l)] => (l, s, false),
                _ => continue,
            };
            for (phrase, merged) in EQUIVALENT_PHRASES {
                let [first, second] = phrase else { continue };
                let (fixed, said) = if last {
                    (first, second)
                } else {
                    (second, first)
                };
                if fixed != lit {
                    continue;
                }
                let mut parts = self.parts.clone();
                parts.splice(at..at + 2, [Part::Lit((*merged).to_owned())]);
                let split = Split {
                    at,
                    slot: slot.clone(),
                    said,
                    last,
                };
                out.push(Self::new(
                    self.index,
                    parts,
                    Some(split),
                    self.around.clone(),
                ));
            }
        }
        out
    }
}

/// A skill's triggers parsed once (unparsable triggers are left out; validation refuses
/// them anyway).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct CompiledSkill {
    triggers: Vec<CompiledTrigger>,
}

/// Parses every trigger of `skill`.
pub(crate) fn compile(skill: &Skill) -> CompiledSkill {
    let triggers = skill
        .triggers
        .iter()
        .enumerate()
        .filter_map(|(index, t)| {
            let parts = parse_trigger(t).ok()?;
            let trigger = CompiledTrigger::new(index, parts, None, Around::new(t));
            let mut all = trigger.said_as_phrases();
            all.insert(0, trigger);
            Some(all)
        })
        .flatten()
        .collect();
    CompiledSkill { triggers }
}

impl SkillStore {
    /// The enabled skills whose triggers match `text`, best first (score, then id).
    /// Deterministic; see the module docs for the rules and the cost bound.
    pub fn match_task(&self, text: &str) -> Vec<SkillMatch> {
        let (skills, compiled) = self.compiled();
        match_compiled(skills, compiled, text)
    }
}

/// [`SkillStore::match_task`] over any list of skills (parses their triggers on the fly).
pub fn match_skills(skills: &[Skill], text: &str) -> Vec<SkillMatch> {
    let compiled: Vec<CompiledSkill> = skills.iter().map(compile).collect();
    match_compiled(skills, &compiled, text)
}

/// The tokenised request, computed once per call.
struct Request<'a> {
    text: &'a str,
    ws: Vec<Word>,
    said: Said,
    tokens: Vec<&'a str>,
    token_set: BTreeSet<&'a str>,
    /// Index in `ws` of each non-filler word, in order.
    real_pos: Vec<usize>,
    /// Per distinct non-filler word: a bitset over non-filler positions where it occurs.
    occurs: BTreeMap<&'a str, Vec<u64>>,
    /// u64 words per bitset row (bits 0..=m for m non-filler words).
    row_words: usize,
    negators: Vec<&'static str>,
}

pub(crate) fn match_compiled(
    skills: &[Skill],
    compiled: &[CompiledSkill],
    text: &str,
) -> Vec<SkillMatch> {
    if longer_than(text, MAX_TASK_CHARS) {
        return Vec::new();
    }
    let ws = words(text);
    // Normal forms live in `ws`; borrow them for the token views.
    let norms: Vec<String> = ws.iter().map(|w| w.norm.clone()).collect();
    let tokens: Vec<&str> = ws
        .iter()
        .zip(norms.iter())
        .filter(|(w, _)| !w.filler)
        .map(|(_, n)| n.as_str())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let real_pos: Vec<usize> = ws
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.filler)
        .map(|(i, _)| i)
        .collect();
    let m = tokens.len();
    let row_words = (m + 1).div_ceil(64);
    let mut occurs: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    for (c, tok) in tokens.iter().enumerate() {
        let bits = occurs.entry(tok).or_insert_with(|| vec![0; row_words]);
        set_bit(bits, c);
    }
    let token_set: BTreeSet<&str> = tokens.iter().copied().collect();
    let negators = NEGATORS
        .iter()
        .copied()
        .filter(|w| token_set.contains(w))
        .collect();
    let req = Request {
        text,
        ws,
        said: said(text),
        tokens,
        token_set,
        real_pos,
        occurs,
        row_words,
        negators,
    };
    let mut scratch: Vec<u64> = Vec::new();
    let mut out: Vec<SkillMatch> = Vec::new();
    // Of the skills Jarvis comes with. The owner never chose their phrases, so words that are only
    // like one are an ordinary task, not a question which one is meant.
    let mut built_in: Vec<SkillMatch> = Vec::new();
    for (skill, comp) in skills.iter().zip(compiled.iter()) {
        if !skill.enabled {
            continue;
        }
        let mut best: Option<(u32, bool, BTreeMap<String, String>, usize)> = None;
        for t in &comp.triggers {
            let found = if t.slotted {
                match_slotted(t, &req, &mut scratch)
            } else {
                match_literal(t, &req).map(|(s, exact)| (s, exact, BTreeMap::new()))
            };
            if let Some((score, exact, args)) = found {
                if best.as_ref().is_none_or(|(b, _, _, _)| score > *b) {
                    best = Some((score, exact, args, t.index));
                }
            }
        }
        if let Some((score, exact, args, index)) = best {
            let missing = skill.missing_params(&args);
            let into = match skill.kind {
                SkillKind::BuiltIn if !exact => continue,
                SkillKind::BuiltIn => &mut built_in,
                SkillKind::Learned | SkillKind::Written => &mut out,
            };
            into.push(SkillMatch {
                skill_id: skill.id.clone(),
                score,
                args,
                matched_trigger: skill.triggers.get(index).cloned().unwrap_or_default(),
                missing,
                exact,
            });
        }
    }
    // A skill of the owner's with the same phrase takes the place of Jarvis's.
    if !out.iter().any(|m| m.exact) {
        out.append(&mut built_in);
    }
    out.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.skill_id.cmp(&b.skill_id))
    });
    out
}

/// `(score, exact)` of a literal trigger.
fn match_literal(t: &CompiledTrigger, req: &Request<'_>) -> Option<(u32, bool)> {
    let own = &t.around.said;
    if own.same(&req.said) {
        return Some((SCORE_EXACT, true));
    }
    let lit_set: BTreeSet<&str> = own.tokens.iter().map(String::as_str).collect();
    let said_set: BTreeSet<&str> = req.said.tokens.iter().map(String::as_str).collect();
    let common = lit_set.intersection(&said_set).count();
    let total = lit_set.len() + said_set.len();
    if total == 0 {
        return None;
    }
    let dice = u32::try_from(2 * common * 1000 / total).unwrap_or(0);
    if dice < MIN_OVERLAP_PERMILLE {
        return None;
    }
    // A negation the trigger does not contain turns the request around.
    if req.negators.iter().any(|w| !lit_set.contains(w)) {
        return None;
    }
    // So does swapping a word for its opposite ("turn on" for "turn off").
    let only_request: Vec<&str> = said_set.difference(&lit_set).copied().collect();
    let only_trigger: Vec<&str> = lit_set.difference(&said_set).copied().collect();
    if only_request
        .iter()
        .any(|a| only_trigger.iter().any(|b| opposite(a, b)))
    {
        return None;
    }
    // Below exact even at full set overlap (same words, different order or repeats).
    Some((
        (dice * SCORE_OVERLAP_MAX / 1000).min(SCORE_EXACT - 1),
        false,
    ))
}

fn set_bit(bits: &mut [u64], i: usize) {
    if let Some(w) = bits.get_mut(i / 64) {
        *w |= 1u64 << (i % 64);
    }
}

fn get_bit(bits: &[u64], i: usize) -> bool {
    bits.get(i / 64)
        .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
}

/// Index of the highest set bit, if any.
fn highest_bit(bits: &[u64]) -> Option<usize> {
    bits.iter()
        .enumerate()
        .rev()
        .find(|(_, w)| **w != 0)
        .map(|(i, w)| i * 64 + 63 - w.leading_zeros() as usize)
}

/// `(score, exact, args)` of a slotted trigger.
///
/// Every row of the table depends only on the next non-filler word, so it runs over the
/// `m` non-filler words: `reach[t][c]` is whether parts `t..` match from non-filler word
/// `c` on, stored as a bitset over `c in 0..=m`. Rows are built backwards: the end row is
/// `{m}` (only filler may follow); a literal row is `occurs(l) & (next >> 1)`; the last
/// slot's row is `{c < m}` (it needs a word); an earlier slot's row is `{c < h}` with `h`
/// the highest bit of the next row (some later split point exists). That is `O(T × m/64)`
/// per trigger. The walk forwards then picks the shortest capture for every slot but the
/// last, mapping non-filler positions back to the original words for the values.
fn match_slotted(
    t: &CompiledTrigger,
    req: &Request<'_>,
    scratch: &mut Vec<u64>,
) -> Option<(u32, bool, BTreeMap<String, String>)> {
    // Cheap rejection: every literal word must occur somewhere.
    if !t.lits.iter().all(|l| req.token_set.contains(l.as_str())) {
        return None;
    }
    let m = req.tokens.len();
    let nw = req.row_words;
    let t_len = t.parts.len();
    scratch.clear();
    scratch.resize((t_len + 1) * nw, 0);
    if let Some(end) = scratch.get_mut(t_len * nw..) {
        set_bit(end, m);
    }
    for ti in (0..t_len).rev() {
        let (head, tail) = scratch.split_at_mut((ti + 1) * nw);
        let row = head.get_mut(ti * nw..)?;
        let next = tail.get(..nw)?;
        match t.parts.get(ti)? {
            Part::Lit(l) => {
                let occ = req.occurs.get(l.as_str())?;
                for (w, r) in row.iter_mut().enumerate() {
                    let here = next.get(w).copied().unwrap_or(0) >> 1;
                    let carry = next.get(w + 1).copied().unwrap_or(0) << 63;
                    *r = occ.get(w).copied().unwrap_or(0) & (here | carry);
                }
            }
            Part::Slot(_) => {
                let limit = if ti + 1 == t_len {
                    Some(m)
                } else {
                    highest_bit(next)
                };
                if let Some(h) = limit {
                    for c in 0..h {
                        set_bit(row, c);
                    }
                }
            }
        }
    }
    if !get_bit(scratch.get(..nw)?, 0) {
        return None;
    }
    // Walk forwards: `c` is the non-filler position, `i` the original word position.
    let mut args = BTreeMap::new();
    // Where the values stand in the request, in the trigger's order.
    let mut values: Vec<Range<usize>> = Vec::new();
    let mut c = 0usize;
    let mut i = 0usize;
    let mut literals = 0u32;
    let n = req.ws.len();
    for (ti, part) in t.parts.iter().enumerate() {
        match part {
            Part::Lit(_) => {
                let at = *req.real_pos.get(c)?;
                if let Some(split) = t.split.as_ref().filter(|s| s.at == ti) {
                    let value = split.value(req.text, req.ws.get(at)?)?;
                    args.insert(split.slot.clone(), req.text.get(value.clone())?.to_owned());
                    values.push(value);
                }
                i = at + 1;
                c += 1;
                literals = literals.saturating_add(1);
            }
            Part::Slot(name) => {
                let (start, last) = if ti + 1 == t_len {
                    // A free-text last slot keeps the owner's leading words ("the train
                    // is late").
                    c = m;
                    (i, n.checked_sub(1)?)
                } else {
                    // Earlier slots start at their first real word ("the mom" -> "mom").
                    let next = scratch.get((ti + 1) * nw..(ti + 2) * nw)?;
                    let j = (c + 1..=m).find(|j| get_bit(next, *j))?;
                    let start = *req.real_pos.get(c)?;
                    let last = *req.real_pos.get(j - 1)?;
                    c = j;
                    i = last + 1;
                    (start, last)
                };
                let before_slot = matches!(t.parts.get(ti + 1), Some(Part::Slot(_)));
                let value = written(req, start, last, !before_slot)?;
                let value = match t.around.beside.get(values.len()) {
                    Some((before, after)) => without_signs(req.text, value, before, after),
                    None => value,
                };
                args.insert(
                    name.clone(),
                    without_outer_quotes(req.text.get(value.clone())?).to_owned(),
                );
                values.push(value);
            }
        }
    }
    // The words agree; so must the signs that are in no value.
    let same = t.around.same_signs(req.text, &values);
    let score = SCORE_SLOTTED_BASE + SCORE_PER_LITERAL * literals.min(6);
    let most = if same { SCORE_EXACT } else { SCORE_OVERLAP_MAX };
    Some((score.min(most - 1), same, args))
}

/// `value` without the signs that the trigger itself has directly before and behind the slot.
fn without_signs(text: &str, value: Range<usize>, before: &str, after: &str) -> Range<usize> {
    let alike = |a: char, b: char| a == b || (is_dash(a) && is_dash(b));
    let mut own = text.get(value.clone()).unwrap_or("");
    let mut start = value.start;
    for sign in before.chars() {
        let Some(rest) = own.strip_prefix(|c: char| alike(c, sign)) else {
            break;
        };
        start += own.len() - rest.trim_start().len();
        own = rest.trim_start();
    }
    for sign in after.chars().rev() {
        let Some(rest) = own.strip_suffix(|c: char| alike(c, sign)) else {
            break;
        };
        own = rest.trim_end();
    }
    start..start + own.len()
}

impl Split {
    /// The slot's value in the merged word `w`: the phrase's other word as the owner wrote it.
    /// `None` when they said the one word itself ("disable the lights"): a value is taken from
    /// the request, never made up.
    fn value(&self, text: &str, w: &Word) -> Option<Range<usize>> {
        let mut said = text
            .get(w.start..w.end)?
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty());
        let (first, last) = (said.next()?, said.next_back()?);
        // A word begins and ends with a letter or digit, so its edges are those of these two.
        let (value, at) = if self.last {
            (last, w.end.checked_sub(last.len())?..w.end)
        } else {
            (first, w.start..w.start + first.len())
        };
        value.eq_ignore_ascii_case(self.said).then_some(at)
    }
}

/// Marks that close a sentence or separate its parts, and dashes: at the edge of a value they
/// are not part of it.
fn is_mark(c: char) -> bool {
    is_dash(c) || matches!(c, '.' | ',' | ';' | ':' | '!' | '\u{2026}')
}

/// The value of a slot that captured the words `first..=last`, as the owner wrote it. Words
/// are letters and digits only, so what stands around them is read here:
///
/// - what is written onto the value belongs to it: `+49 170`, `-5`, `$20`, `C++`, `20%`;
/// - what stands alone before it does too ("text mom ❤ good night"), and what stands alone
///   behind it when `takes_rest` (a literal or nothing follows, not another slot that would
///   take it): `20 € to bob`, "good night ❤";
/// - what is written onto the word before it does not (`Mom: hello`), nor do separators and
///   closing marks ("mom - hello", "hello!"). Quotes around the whole value go last
///   (`without_outer_quotes`).
fn written(req: &Request<'_>, first: usize, last: usize, takes_rest: bool) -> Option<Range<usize>> {
    let (start, end) = (req.ws.get(first)?.start, req.ws.get(last)?.end);
    let previous = first.checked_sub(1).and_then(|p| req.ws.get(p));
    let before = previous.map_or(0, |w| w.end);
    let after = req.ws.get(last + 1).map_or(req.text.len(), |w| w.start);

    let gap = req.text.get(before..start)?;
    let mut own = match gap.find(char::is_whitespace) {
        _ if previous.is_none() => gap,
        Some(at) => gap.get(at..)?,
        // Written onto the word before: after a colon it is the value's ("to:-5").
        None => gap
            .rfind(':')
            .and_then(|at| gap.get(at + 1..))
            .unwrap_or(""),
    }
    .trim_start();
    // Separators that stand alone go; a minus that stands before a number stays ("- 5").
    while let Some(at) = own.find(char::is_whitespace) {
        let (alone, rest) = (own.get(..at)?, own.get(at..)?.trim_start());
        let minus = rest.is_empty()
            && matches!(alone, "-" | "\u{2212}")
            && req.text.get(start..)?.starts_with(char::is_numeric);
        if minus || !alone.chars().all(is_mark) {
            break;
        }
        own = rest;
    }

    let mut tail = req.text.get(end..after)?;
    if !takes_rest {
        tail = tail.split(char::is_whitespace).next().unwrap_or("");
    }
    let tail = tail.trim_end_matches(|c: char| c.is_whitespace() || is_mark(c));
    Some(start - own.len()..end + tail.len())
}

/// `value` without the double quotes that enclose all of it, or without the one at its edge
/// whose partner is outside. Quotes inside stay: `she said "hi"`.
fn without_outer_quotes(value: &str) -> &str {
    let quote = |c: char| {
        matches!(
            c,
            '"' | '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{ab}' | '\u{bb}'
        )
    };
    let count = value.chars().filter(|c| quote(*c)).count();
    let (opened, closed) = (value.strip_prefix(quote), value.strip_suffix(quote));
    match (count, opened, closed) {
        (2, Some(inner), Some(_)) => inner.strip_suffix(quote).unwrap_or(inner),
        (n, Some(inner), _) if n % 2 == 1 => inner,
        (n, None, Some(inner)) if n % 2 == 1 => inner,
        _ => value,
    }
    .trim()
}
