//! What the engine needs from an inference library.
//!
//! The engine (`engine.rs`) holds every decision: what is evaluated, what is reused, when a
//! reply ends. A backend only carries out single steps. llama.cpp is one (`llama/`); the
//! tests have another that needs no model (`fake.rs`).

use crate::types::LlmError;

/// A token id.
pub(crate) type Token = i32;

/// A candidate for the next token: its id and score. A score of minus infinity is refused.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Candidate {
    pub token: Token,
    pub score: f32,
}

/// The model's vocabulary.
pub(crate) trait Vocabulary {
    /// Tokens of `text`. With `control` the control tokens spelled in it are recognised;
    /// without it they should not be, but a tokeniser may still produce some (`prompt.rs`
    /// takes them out).
    fn tokenize(&self, text: &str, control: bool) -> Result<Vec<Token>, LlmError>;

    /// The bytes a token stands for, control tokens included.
    fn bytes(&self, token: Token) -> Vec<u8>;

    /// Whether a token is part of the model's protocol and not of ordinary text: a control
    /// token, or a token added to the vocabulary to mark something (`<think>`).
    fn is_protocol(&self, token: Token) -> bool;

    /// Whether a token ends the model's turn.
    fn is_end(&self, token: Token) -> bool;

    /// The token every prompt starts with, when the model wants one.
    fn start(&self) -> Option<Token>;

    /// The most bytes one token stands for.
    fn longest_token(&self) -> usize;
}

/// Why an evaluation stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EvalError {
    /// The `cancelled` question was answered with yes. What was evaluated of this call is
    /// unknown.
    Cancelled,
    /// The library failed.
    Failed(String),
}

/// A model with its memory (the attention cache, or a recurrent state) for one sequence of
/// tokens.
pub(crate) trait Backend: Vocabulary {
    /// A saved memory.
    type State;
    /// A grammar at some point of a reply.
    type Grammar: Grammar;

    /// The most tokens one [`Self::evaluate`] takes.
    fn batch_tokens(&self) -> usize;

    /// Appends `tokens` to the memory, which holds `at` tokens. `scores` asks for the scores
    /// of the token after the last one. Asks `cancelled` often enough to stop within a
    /// fraction of a second.
    fn evaluate(
        &mut self,
        tokens: &[Token],
        at: usize,
        scores: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), EvalError>;

    /// One score per token of the vocabulary, from the last evaluation that asked for them.
    fn scores(&self) -> Result<&[f32], LlmError>;

    /// Forgets everything after the first `keep` tokens. False when the memory cannot do
    /// that; it is then unchanged.
    fn truncate(&mut self, keep: usize) -> bool;

    /// Forgets everything.
    fn clear(&mut self);

    /// Saves the memory as it is now.
    fn save(&mut self) -> Result<Self::State, LlmError>;

    /// Puts the memory back to `state`, which was saved when it held `tokens` tokens. False
    /// when that failed; the memory is then undefined and has to be cleared.
    fn restore(&mut self, state: &Self::State, tokens: usize) -> bool;

    /// Parses a grammar that `Forced::of_request` let through.
    fn grammar(&self, text: &str) -> Result<Self::Grammar, LlmError>;
}

/// A grammar at some point of a reply.
pub(crate) trait Grammar {
    /// Sets the score of every candidate that cannot follow to minus infinity. A token that
    /// ends the turn is allowed only where the grammar may end.
    fn filter(&mut self, candidates: &mut [Candidate]) -> Result<(), LlmError>;

    /// Moves on by a token the grammar allows. Never called with a token that ends the turn.
    fn accept(&mut self, token: Token) -> Result<(), LlmError>;

    /// Whether nothing can follow any more. May be false for a grammar where that cannot be
    /// told; the model then ends the turn itself.
    fn is_complete(&mut self) -> Result<bool, LlmError>;
}
