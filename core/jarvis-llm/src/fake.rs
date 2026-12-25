//! A backend without a model, for the tests of everything around one.
//!
//! Its tokens are single bytes, and one token for each control text of the templates. Its
//! memory keeps the tokens it was given, so a test can say exactly what was evaluated.

use crate::backend::{Backend, Candidate, EvalError, Grammar, Token, Vocabulary};
use crate::template::Frame;
use crate::types::LlmError;

/// The control texts, from token 256 on, and whether the tokeniser recognises them even
/// when told not to: llama.cpp does that for tokens marked "user defined", and its merging
/// tokenisers may build others.
const PROTOCOL: [(&str, bool); 12] = [
    ("<bos>", false),
    ("<|im_start|>", false),
    ("<|im_end|>", true),
    ("<think>", true),
    ("</think>", true),
    ("<start_of_turn>", true),
    ("<end_of_turn>", false),
    ("<|start_header_id|>", false),
    ("<|end_header_id|>", true),
    ("<|eot_id|>", false),
    ("<|turn>", true),
    ("<turn|>", false),
];
const FIRST_PROTOCOL: Token = 256;
/// Tokens that end a turn.
const ENDS: [&str; 4] = ["<|im_end|>", "<end_of_turn>", "<|eot_id|>", "<turn|>"];

/// The token of a control text.
pub(crate) fn protocol(text: &str) -> Token {
    let at = PROTOCOL.iter().position(|(t, _)| *t == text).unwrap();
    FIRST_PROTOCOL + Token::try_from(at).unwrap()
}

/// Bytes and control texts.
#[derive(Debug, Default)]
pub(crate) struct FakeVocabulary;

impl Vocabulary for FakeVocabulary {
    fn tokenize(&self, text: &str, control: bool) -> Result<Vec<Token>, LlmError> {
        let mut rest = text;
        let mut out = Vec::new();
        'next: while let Some(first) = rest.chars().next() {
            for (t, always) in PROTOCOL {
                if (control || always) && rest.starts_with(t) {
                    out.push(protocol(t));
                    rest = &rest[t.len()..];
                    continue 'next;
                }
            }
            // One character at a time, so `rest` stays text.
            let n = first.len_utf8();
            out.extend(rest.as_bytes()[..n].iter().map(|b| Token::from(*b)));
            rest = &rest[n..];
        }
        Ok(out)
    }

    fn bytes(&self, token: Token) -> Vec<u8> {
        match u8::try_from(token) {
            Ok(b) => vec![b],
            Err(_) => PROTOCOL[usize::try_from(token - FIRST_PROTOCOL).unwrap()]
                .0
                .as_bytes()
                .to_vec(),
        }
    }

    fn is_protocol(&self, token: Token) -> bool {
        token >= FIRST_PROTOCOL
    }

    fn is_end(&self, token: Token) -> bool {
        ENDS.iter().any(|t| protocol(t) == token)
    }

    fn start(&self) -> Option<Token> {
        None
    }

    fn longest_token(&self) -> usize {
        PROTOCOL.iter().map(|(t, _)| t.len()).max().unwrap()
    }
}

/// A model that answers with the newest user text it was given. It reads that text from its own
/// memory, so a memory that holds anything but the prompt gives another answer.
#[derive(Debug)]
pub(crate) struct Fake {
    vocabulary: FakeVocabulary,
    /// The template's tokens around the user text.
    middle: Vec<Token>,
    close: Vec<Token>,
    next: Vec<Token>,
    /// Whether the memory can forget its tail.
    truncates: bool,
    /// The tokens in memory.
    memory: Vec<Token>,
    /// An evaluation was cut off: nothing may use the memory before it is put right.
    unknown: bool,
    /// The scores after the last evaluation, one for each token.
    pub scores: Vec<f32>,
    /// Tokens evaluated, over all calls.
    pub evaluated: usize,
    /// The sizes of all evaluations.
    pub pieces: Vec<usize>,
    /// Fail when this many tokens have been evaluated.
    pub fail_at: Option<usize>,
    /// States saved.
    pub saves: usize,
    /// Whether putting a state back works.
    pub restores: bool,
    /// Whether saving one works.
    pub saving: bool,
}

/// Room for one evaluation; small, so prompts take several.
pub(crate) const BATCH: usize = 16;

impl Fake {
    pub fn new(frame: &Frame, truncates: bool) -> Self {
        let v = FakeVocabulary;
        Self {
            middle: v.tokenize(frame.middle, true).unwrap(),
            close: v.tokenize(frame.close, true).unwrap(),
            next: v.tokenize(frame.next, true).unwrap(),
            vocabulary: v,
            truncates,
            memory: Vec::new(),
            unknown: false,
            scores: Vec::new(),
            evaluated: 0,
            pieces: Vec::new(),
            fail_at: None,
            saves: 0,
            restores: true,
            saving: true,
        }
    }

    /// The token the model finds likeliest after what is in memory.
    fn next(&self) -> Token {
        let find = |what: &[Token], from: usize| {
            (from..=self.memory.len().saturating_sub(what.len()))
                .find(|i| self.memory[*i..].starts_with(what))
        };
        // The newest user text: after the last exchange, or the first one.
        let mut user = find(&self.middle, 0).unwrap() + self.middle.len();
        while let Some(at) = find(&self.next, user) {
            user = at + self.next.len();
        }
        let end = find(&self.close, user).unwrap();
        let said = self.memory.len() - end - self.close.len();
        let end_of_turn = self.close.iter().find(|t| self.is_end(**t)).unwrap();
        *self.memory[user..end].get(said).unwrap_or(end_of_turn)
    }
}

impl Vocabulary for Fake {
    fn tokenize(&self, text: &str, control: bool) -> Result<Vec<Token>, LlmError> {
        self.vocabulary.tokenize(text, control)
    }
    fn bytes(&self, token: Token) -> Vec<u8> {
        self.vocabulary.bytes(token)
    }
    fn is_protocol(&self, token: Token) -> bool {
        self.vocabulary.is_protocol(token)
    }
    fn is_end(&self, token: Token) -> bool {
        self.vocabulary.is_end(token)
    }
    fn start(&self) -> Option<Token> {
        self.vocabulary.start()
    }
    fn longest_token(&self) -> usize {
        self.vocabulary.longest_token()
    }
}

impl Backend for Fake {
    type State = Vec<Token>;
    type Grammar = OneOf;

    fn batch_tokens(&self) -> usize {
        BATCH
    }

    fn evaluate(
        &mut self,
        tokens: &[Token],
        at: usize,
        scores: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), EvalError> {
        assert!(!self.unknown, "evaluated on top of an unknown memory");
        assert_eq!(at, self.memory.len(), "the engine lost count");
        assert!(!tokens.is_empty() && tokens.len() <= BATCH);
        self.pieces.push(tokens.len());
        for t in tokens {
            if cancelled() {
                self.unknown = true;
                return Err(EvalError::Cancelled);
            }
            if self.fail_at == Some(self.evaluated) {
                self.unknown = true;
                return Err(EvalError::Failed("out of order".to_owned()));
            }
            self.memory.push(*t);
            self.evaluated += 1;
        }
        self.scores.clear();
        if scores {
            // Every other token is possible too, lower ids first.
            let size = FIRST_PROTOCOL as usize + PROTOCOL.len();
            self.scores = (0..size).map(|t| -1.0 - t as f32).collect();
            let next = self.next() as usize;
            self.scores[next] = 1.0;
        }
        Ok(())
    }

    fn scores(&self) -> Result<&[f32], LlmError> {
        assert!(!self.scores.is_empty(), "no scores were asked for");
        Ok(&self.scores)
    }

    fn truncate(&mut self, keep: usize) -> bool {
        if !self.truncates {
            return false;
        }
        assert!(keep <= self.memory.len());
        self.memory.truncate(keep);
        self.unknown = false;
        true
    }

    fn clear(&mut self) {
        self.memory.clear();
        self.unknown = false;
    }

    fn save(&mut self) -> Result<Vec<Token>, LlmError> {
        assert!(!self.unknown);
        if !self.saving {
            return Err(LlmError::Failed {
                reason: "no room for a state".to_owned(),
            });
        }
        self.saves += 1;
        Ok(self.memory.clone())
    }

    /// Like a hybrid model's: the state holds only part of the memory, the rest must still
    /// be there.
    fn restore(&mut self, state: &Vec<Token>, tokens: usize) -> bool {
        assert_eq!(state.len(), tokens);
        if !self.restores || !self.memory.starts_with(state) {
            self.unknown = true;
            return false;
        }
        self.memory.truncate(tokens);
        self.unknown = false;
        true
    }

    fn grammar(&self, text: &str) -> Result<OneOf, LlmError> {
        if text.contains('(') {
            return Err(LlmError::BadGrammar {
                reason: "expecting ')'".to_owned(),
            });
        }
        // In llama.cpp's notation (`root ::= "yes" | "no"`) the engine can read them as well.
        let words = text.strip_prefix("root ::= ").unwrap_or(text).split('|');
        Ok(OneOf {
            words: words
                .map(|w| w.trim().trim_matches('"').as_bytes().to_vec())
                .collect(),
            said: Vec::new(),
            checked: 0,
        })
    }
}

/// A grammar that allows a few words: `yes|no`, or `root ::= "yes" | "no"`.
#[derive(Debug)]
pub(crate) struct OneOf {
    words: Vec<Vec<u8>>,
    said: Vec<u8>,
    /// How many candidates it has looked at.
    pub checked: usize,
}

impl OneOf {
    fn may_follow(&self) -> impl Iterator<Item = Option<u8>> + '_ {
        self.words
            .iter()
            .filter(|w| w.starts_with(&self.said))
            .map(|w| w.get(self.said.len()).copied())
    }
}

impl Grammar for OneOf {
    fn filter(&mut self, candidates: &mut [Candidate]) -> Result<(), LlmError> {
        self.checked += candidates.len();
        for c in candidates {
            let next = u8::try_from(c.token).ok();
            // `None` on the left: the word is complete, the turn may end.
            let ends = next.is_none() && FakeVocabulary.is_end(c.token);
            if !(next.is_some() || ends) || !self.may_follow().any(|n| n == next) {
                c.score = f32::NEG_INFINITY;
            }
        }
        Ok(())
    }

    fn accept(&mut self, token: Token) -> Result<(), LlmError> {
        self.said.push(u8::try_from(token).unwrap());
        assert!(self.may_follow().next().is_some(), "{:?}", self.said);
        Ok(())
    }

    fn is_complete(&mut self) -> Result<bool, LlmError> {
        Ok(self.may_follow().all(|n| n.is_none()))
    }
}
