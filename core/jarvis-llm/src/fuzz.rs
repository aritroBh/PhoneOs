//! What the fuzz targets reach of the parts behind [`crate::LocalModel`]: a file's
//! vocabulary, the prompt built with it, and grammars. Feature `fuzz`, never in the app.

use std::path::Path;

use crate::backend::{Candidate, Token, Vocabulary};
use crate::llama::{LlamaGrammar, ModelFile, Purpose};
use crate::types::{LlmError, Template, Turn};
use crate::{gbnf, prompt, template};

/// A file opened for its vocabulary alone.
pub struct Words(ModelFile);

/// A prompt as the model gets it.
#[derive(Debug, PartialEq, Eq)]
pub struct Built {
    /// The control tokens in it, spelled out.
    pub markers: Vec<Vec<u8>>,
    /// Everything it spells.
    pub text: Vec<u8>,
    /// How many tokens it has.
    pub tokens: usize,
}

impl Words {
    /// Opens a file and reads what it says about itself.
    pub fn open(path: &Path) -> Result<Self, LlmError> {
        let file = ModelFile::open(path, Purpose::Vocabulary)?;
        file.facts()?;
        Ok(Self(file))
    }

    /// Whether the vocabulary has the control tokens of `t`.
    pub fn knows(&self, t: Template) -> bool {
        template::frame(t).is_some_and(|f| template::check(&f, &self.0).is_ok())
    }

    /// The prompt of `t` around the texts of a conversation.
    pub fn prompt(
        &self,
        t: Template,
        system: &str,
        turns: &[Turn],
        user: &str,
    ) -> Result<Built, LlmError> {
        let frame = template::frame(t).ok_or(LlmError::NotBuiltIn)?;
        let start = self.0.start();
        let p = prompt::build(&self.0, &frame, system, turns, user)?;
        let own = p.tokens.iter().skip(usize::from(start.is_some()));
        let spelled = |token: &Token| self.0.bytes(*token);
        Ok(Built {
            markers: own
                .clone()
                .filter(|token| self.0.is_protocol(**token))
                .map(spelled)
                .collect(),
            text: own.flat_map(spelled).collect(),
            tokens: p.tokens.len(),
        })
    }

    /// Parses a grammar as a request's is, then follows it with the tokens `choose` picks
    /// among those that may come next (by position in the list, which ends the reply when it
    /// is `None`). Returns the reply.
    pub fn follow(
        &self,
        grammar: &str,
        mut choose: impl FnMut(usize) -> Option<usize>,
    ) -> Result<Vec<u8>, LlmError> {
        use crate::backend::Grammar;
        gbnf::check(grammar).map_err(|reason| LlmError::BadGrammar { reason })?;
        let mut g = LlamaGrammar::new(&self.0, grammar)?;
        let mut out = Vec::new();
        let count = Token::try_from(self.0.token_count()).unwrap_or(Token::MAX);
        loop {
            let mut next: Vec<Candidate> = (0..count)
                .map(|token| Candidate { token, score: 0.0 })
                .collect();
            g.filter(&mut next)?;
            next.retain(|c| c.score > f32::NEG_INFINITY);
            let Some(chosen) = choose(next.len()).and_then(|i| next.get(i)) else {
                return Ok(out);
            };
            if self.0.is_end(chosen.token) {
                return Ok(out);
            }
            g.accept(chosen.token)?;
            out.extend(self.0.bytes(chosen.token));
        }
    }
}
