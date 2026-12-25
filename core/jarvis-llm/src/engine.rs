//! One model answering requests: what is evaluated, what is reused, when a reply ends.
//!
//! A step's prompt starts with the same long system prompt as the step before. Evaluating a
//! prompt is most of the time a step takes on a phone, so that part is evaluated once:
//!
//! * [`PrefixReuse::Truncate`]: the model's memory can forget its tail. Everything up to the
//!   first token that differs from the last call stays, whatever it is.
//! * [`PrefixReuse::SavedState`]: it cannot (a recurrent state has no tail to cut off, and a
//!   sliding window has already dropped what is needed). The state right after the system
//!   prompt is saved once and put back for every call that does not go on from the last.
//!
//! A request that goes on from the last one ([`Request::turns`]) takes nothing back: the
//! memory holds that prompt and its reply, token for token, and only the new user text is
//! evaluated, whatever kind of memory it is. The reply's tokens are remembered for that: the
//! same text read by the tokeniser can come out as other tokens than the model wrote.

use std::time::Instant;

use crate::backend::{Backend, EvalError, Grammar, Token};
use crate::forced::Forced;
use crate::gbnf;
use crate::pace::{millis, Control};
use crate::prompt::{self, Prompt};
use crate::sampler::{self, Sampler};
use crate::template::Frame;
use crate::types::{LlmError, Phase, PrefixReuse, Reply, Request, Stop, Turn};

/// The state saved after a system prompt.
struct Saved<S> {
    /// The tokens it stands for.
    tokens: Vec<Token>,
    state: S,
}

/// The last request that was answered.
struct Answered {
    system: String,
    /// Everything that was said, this exchange included.
    turns: Vec<Turn>,
    /// Its prompt with the tokens of the reply behind it.
    said: Prompt,
}

/// A reply while it is written.
struct Writing<G> {
    grammar: Option<G>,
    /// The same grammar, asked for what has to come next.
    ahead: Option<Forced>,
    bytes: Vec<u8>,
    /// Tokens so far.
    count: u32,
    most: u32,
    /// The grammar allows nothing more.
    complete: bool,
}

impl<G: Grammar> Writing<G> {
    fn new<B: Backend<Grammar = G>>(backend: &B, request: &Request) -> Result<Self, LlmError> {
        let (grammar, ahead) = match &request.grammar {
            Some(text) => {
                let bad = |reason: String| LlmError::BadGrammar { reason };
                gbnf::check(text).map_err(bad)?;
                let ahead = Forced::new(text);
                if ahead.as_ref().is_some_and(Forced::loops) {
                    return Err(bad("a rule comes back to itself at its start".to_owned()));
                }
                (Some(backend.grammar(text)?), ahead)
            }
            None => (None, None),
        };
        Ok(Self {
            grammar,
            ahead,
            bytes: Vec::new(),
            count: 0,
            most: request.max_reply_tokens,
            complete: false,
        })
    }

    fn token(&mut self, bytes: Vec<u8>, token: Token) -> Result<(), LlmError> {
        self.bytes.extend(bytes);
        self.count += 1;
        if let Some(g) = &mut self.grammar {
            g.accept(token)?;
            self.complete = g.is_complete()?;
        }
        Ok(())
    }

    /// Appends a token the model chose, and what has to come after it.
    fn choice<B: Backend<Grammar = G>>(
        &mut self,
        backend: &B,
        token: Token,
        out: &mut Vec<Token>,
    ) -> Result<(), LlmError> {
        let bytes = backend.bytes(token);
        if let Some(ahead) = &mut self.ahead {
            ahead.accept(&bytes);
        }
        self.token(bytes, token)?;
        out.push(token);
        self.forced(backend, out)
    }

    /// Appends the text the grammar leaves no choice about, as the tokens the model's own
    /// tokeniser makes of it: those the model would write.
    fn forced<B: Backend<Grammar = G>>(
        &mut self,
        backend: &B,
        out: &mut Vec<Token>,
    ) -> Result<(), LlmError> {
        let text = self.ahead.as_mut().map(Forced::take).unwrap_or_default();
        if text.is_empty() || self.complete {
            return Ok(());
        }
        let mut tokens = Vec::new();
        prompt::plain(backend, &text, &mut tokens)?;
        let bytes: Vec<Vec<u8>> = tokens.iter().map(|t| backend.bytes(*t)).collect();
        let room = (self.most - self.count) as usize;
        if bytes.concat() != text.as_bytes() || tokens.len() > room {
            // A tokeniser that puts a space before every text, or a reply at its limit: the
            // model is asked for the rest, token by token.
            self.ahead = None;
            return Ok(());
        }
        for (bytes, token) in bytes.into_iter().zip(tokens) {
            self.token(bytes, token)?;
            out.push(token);
        }
        Ok(())
    }
}

/// A model with one memory.
pub(crate) struct Engine<B: Backend> {
    backend: B,
    frame: Frame,
    context_tokens: usize,
    reuse: PrefixReuse,
    /// The tokens the backend's memory holds, in order: the last prompt and its reply.
    /// `None` when that is not known (a call was cut off in the middle).
    held: Option<Vec<Token>>,
    saved: Option<Saved<B::State>>,
    answered: Option<Answered>,
}

impl<B: Backend> Engine<B> {
    /// An engine over a backend whose memory is empty.
    pub fn new(backend: B, frame: Frame, context_tokens: u32, reuse: PrefixReuse) -> Self {
        Self {
            backend,
            frame,
            context_tokens: context_tokens as usize,
            reuse,
            held: Some(Vec::new()),
            saved: None,
            answered: None,
        }
    }

    /// Evaluates everything that comes before the user text, and returns how many tokens
    /// that took.
    pub fn warm_up(&mut self, system: &str, control: &dyn Control) -> Result<u32, LlmError> {
        self.check_size(system.len(), 1)?;
        let tokens = prompt::fixed_part(&self.backend, &self.frame, system)?;
        let limit = self.limit(1);
        if tokens.len() > limit {
            return Err(too_long(tokens.len(), limit));
        }
        let ready = match (&self.held, &self.saved) {
            (_, Some(saved)) if saved.tokens == tokens => true,
            (Some(held), _) if self.reuse == PrefixReuse::Truncate => held.starts_with(&tokens),
            _ => false,
        };
        if ready {
            return Ok(0);
        }
        let prompt = Prompt {
            fixed: tokens.len(),
            tokens,
        };
        let kept = self.reuse_start(&prompt);
        control.begins(Phase::Prompt, prompt.tokens.len(), kept);
        self.evaluate_prompt(&prompt, kept, false, control)?;
        Ok(count(prompt.tokens.len() - kept))
    }

    /// Answers one request.
    pub fn generate(
        &mut self,
        request: &Request,
        control: &dyn Control,
    ) -> Result<Reply, LlmError> {
        let started = Instant::now();
        let mut sampler = Sampler::new(request.temperature, request.seed)?;
        let mut writing = Writing::new(&self.backend, request)?;
        let limit = self.limit(request.max_reply_tokens);
        let before: usize = request
            .turns
            .iter()
            .map(|t| t.user.len() + t.reply.len())
            .sum();
        self.check_size(
            request.system.len() + before + request.user.len(),
            request.max_reply_tokens,
        )?;
        let answered = self
            .answered
            .take()
            .filter(|a| a.turns == request.turns && a.system == request.system);
        let mut prompt = match answered {
            Some(a) => prompt::go_on(&self.backend, &self.frame, a.said, &request.user)?,
            None => prompt::build(
                &self.backend,
                &self.frame,
                &request.system,
                &request.turns,
                &request.user,
            )?,
        };
        if prompt.tokens.len() > limit {
            return Err(too_long(prompt.tokens.len(), limit));
        }

        let length = prompt.tokens.len();
        // What the reply has to start with stands in the piece the prompt ends with.
        writing.forced(&self.backend, &mut prompt.tokens)?;
        let kept = self.reuse_start(&prompt);
        control.begins(Phase::Prompt, prompt.tokens.len(), kept);
        self.evaluate_prompt(&prompt, kept, true, control)?;
        let waited = control.waited();
        let prompt_time = started.elapsed().saturating_sub(waited);

        control.begins(Phase::Reply, prompt.tokens.len(), prompt.tokens.len());
        let started = Instant::now();
        let stop = loop {
            if writing.complete {
                break Stop::EndOfReply;
            }
            if writing.count == request.max_reply_tokens {
                break Stop::MaxTokens;
            }
            if control.cancelled() {
                return Err(LlmError::Cancelled);
            }
            let token = sampler.pick(&self.backend, writing.grammar.as_mut())?;
            if self.backend.is_end(token) {
                break Stop::EndOfReply;
            }
            let evaluated = prompt.tokens.len();
            writing.choice(&self.backend, token, &mut prompt.tokens)?;
            // The last tokens need no evaluation: nothing is asked after them.
            if !writing.complete && writing.count < request.max_reply_tokens {
                let new = prompt.tokens.get(evaluated..).unwrap_or_default();
                self.evaluate(new, true, control)?;
            }
        };
        let waited_in_reply = control.waited().saturating_sub(waited);
        let text = sampler::text(writing.bytes);
        let mut turns = request.turns.clone();
        turns.push(Turn {
            user: request.user.clone(),
            reply: text.clone(),
        });
        self.answered = Some(Answered {
            system: request.system.clone(),
            turns,
            said: prompt,
        });
        Ok(Reply {
            text,
            prompt_tokens: count(length),
            reused_tokens: count(kept.min(length)),
            reply_tokens: writing.count,
            prompt_ms: millis(prompt_time),
            reply_ms: millis(started.elapsed().saturating_sub(waited_in_reply)),
            waited_ms: millis(waited + waited_in_reply),
            // Counted for the whole process, by the caller.
            page_reads: 0,
            stop,
        })
    }

    /// Forgets everything, for a caller that no longer trusts the memory.
    pub fn reset(&mut self) {
        self.backend.clear();
        self.saved = None;
        self.held = Some(Vec::new());
    }

    /// The backend, for tests.
    #[cfg(test)]
    pub fn backend(&mut self) -> &mut B {
        &mut self.backend
    }

    /// The tokens in the memory, for tests with real files.
    #[cfg(all(test, feature = "llama"))]
    pub fn held(&self) -> &[Token] {
        self.held.as_deref().unwrap_or_default()
    }

    /// Takes the backend out, for tests with real files.
    #[cfg(all(test, feature = "llama"))]
    pub fn into_backend(self) -> B {
        self.backend
    }

    /// The most tokens a prompt may have beside a reply of `reply` tokens.
    fn limit(&self, reply: u32) -> usize {
        self.context_tokens.saturating_sub(reply as usize)
    }

    /// Refuses texts of `bytes` together that cannot fit before spending time on their tokens:
    /// the count given back is then the fewest they can have.
    fn check_size(&self, bytes: usize, reply: u32) -> Result<(), LlmError> {
        let limit = self.limit(reply);
        let fewest = bytes / self.backend.longest_token().max(1);
        if fewest > limit {
            return Err(too_long(fewest, limit));
        }
        Ok(())
    }

    /// Brings the memory to the longest start of `prompt` it can still have, and returns
    /// that start's length. At least one token is always left to evaluate: the scores for
    /// the reply come from it.
    fn reuse_start(&mut self, prompt: &Prompt) -> usize {
        let most = prompt.tokens.len() - 1;
        if let Some(held) = &mut self.held {
            let same = common(held, &prompt.tokens).min(most);
            if same == held.len() {
                return same;
            }
            if self.reuse == PrefixReuse::Truncate && self.backend.truncate(same) {
                held.truncate(same);
                return same;
            }
        }
        if let Some(saved) = &self.saved {
            let n = saved.tokens.len();
            if n <= most
                && prompt.tokens.starts_with(&saved.tokens)
                && self.backend.restore(&saved.state, n)
            {
                self.held = Some(saved.tokens.clone());
                return n;
            }
        }
        self.reset();
        0
    }

    /// Evaluates `prompt` from token `kept` on, and saves the state after its fixed part
    /// where that is how it is reused.
    fn evaluate_prompt(
        &mut self,
        prompt: &Prompt,
        kept: usize,
        scores: bool,
        control: &dyn Control,
    ) -> Result<(), LlmError> {
        let (fixed, rest) = prompt.tokens.split_at(prompt.fixed);
        if self.reuse == PrefixReuse::SavedState && kept < fixed.len() {
            self.evaluate(fixed.get(kept..).unwrap_or_default(), false, control)?;
            // Without a saved state the next call evaluates everything again: slow, not
            // wrong. So a failure to save does not fail this call.
            self.saved = self.backend.save().ok().map(|state| Saved {
                tokens: fixed.to_vec(),
                state,
            });
            return self.evaluate(rest, scores, control);
        }
        self.evaluate(
            prompt.tokens.get(kept..).unwrap_or_default(),
            scores,
            control,
        )
    }

    /// Appends `tokens` to the memory, in pieces the backend takes, each when `control` lets
    /// it.
    fn evaluate(
        &mut self,
        tokens: &[Token],
        scores: bool,
        control: &dyn Control,
    ) -> Result<(), LlmError> {
        let Some(mut held) = self.held.take() else {
            return Err(LlmError::Failed {
                reason: "the model's memory is in an unknown state".to_owned(),
            });
        };
        // From here on `held` is `None` until all of it is in: a call that is cut off leaves
        // the memory unknown, and the next one starts from the saved state or from nothing.
        let pieces = pieces(tokens, self.backend.batch_tokens());
        let last = pieces.len();
        for (i, piece) in pieces.into_iter().enumerate() {
            if let Err(cancelled) = control.before(piece.len()) {
                // Between two pieces the memory is still known.
                self.held = Some(held);
                return Err(cancelled);
            }
            let scores = scores && i + 1 == last;
            let evaluated = self
                .backend
                .evaluate(piece, held.len(), scores, &|| control.cancelled());
            match evaluated {
                Ok(()) => {
                    control.after(piece.len());
                    held.extend_from_slice(piece);
                }
                Err(e) => {
                    // A memory that can forget its tail is known again without it.
                    if self.reuse == PrefixReuse::Truncate && self.backend.truncate(held.len()) {
                        self.held = Some(held);
                    }
                    return Err(match e {
                        EvalError::Cancelled => LlmError::Cancelled,
                        EvalError::Failed(reason) => LlmError::Failed { reason },
                    });
                }
            }
        }
        self.held = Some(held);
        Ok(())
    }
}

/// Cuts `tokens` into as few pieces of at most `most` as there can be, all about as long. A
/// short piece at the end would cost far more for each of its tokens than the others: below
/// 32 tokens llama.cpp does not use Accelerate.
pub(crate) fn pieces(tokens: &[Token], most: usize) -> Vec<&[Token]> {
    let count = tokens.len().div_ceil(most.max(1));
    let end = |i: usize| tokens.len() * i / count;
    (0..count)
        .filter_map(|i| tokens.get(end(i)..end(i + 1)))
        .collect()
}

/// How many tokens two sequences have in common at their start.
fn common(a: &[Token], b: &[Token]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn too_long(prompt: usize, limit: usize) -> LlmError {
    LlmError::TooLong {
        prompt_tokens: count(prompt),
        limit: count(limit),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::*;
    use crate::backend::Vocabulary;
    use crate::fake::{Fake, BATCH};
    use crate::template::{frame, ALL};
    use crate::types::Template;

    const SYSTEM: &str = "You are Jarvis. You operate the phone one action at a time.";
    const NEVER: &dyn Control = &|| false;
    const BOTH: [PrefixReuse; 2] = [PrefixReuse::Truncate, PrefixReuse::SavedState];

    /// The question alone, for tests that need no pacing.
    impl<F: Fn() -> bool> Control for F {
        fn cancelled(&self) -> bool {
            self()
        }
        fn begins(&self, _: Phase, _: usize, _: usize) {}
        fn before(&self, _: usize) -> Result<(), LlmError> {
            if self() {
                Err(LlmError::Cancelled)
            } else {
                Ok(())
            }
        }
        fn after(&self, _: usize) {}
        fn waited(&self) -> Duration {
            Duration::ZERO
        }
    }

    fn engine(reuse: PrefixReuse) -> Engine<Fake> {
        with_template(Template::ChatMl, reuse, 512)
    }

    fn with_template(t: Template, reuse: PrefixReuse, context: u32) -> Engine<Fake> {
        let f = frame(t).unwrap();
        Engine::new(
            Fake::new(&f, reuse == PrefixReuse::Truncate),
            f,
            context,
            reuse,
        )
    }

    fn ask(user: &str) -> Request {
        Request {
            system: SYSTEM.to_owned(),
            turns: Vec::new(),
            user: user.to_owned(),
            grammar: None,
            max_reply_tokens: 100,
            temperature: 0.0,
            seed: 0,
        }
    }

    fn fixed(e: &Engine<Fake>, system: &str) -> u32 {
        count(
            prompt::fixed_part(&e.backend, &e.frame, system)
                .unwrap()
                .len(),
        )
    }

    /// Runs one request and returns the reply with the number of tokens evaluated for it.
    fn counted(e: &mut Engine<Fake>, r: &Request) -> (Reply, usize) {
        let before = e.backend().evaluated;
        let reply = e.generate(r, NEVER).unwrap();
        (reply, e.backend().evaluated - before)
    }

    #[test]
    fn the_system_prompt_is_evaluated_once_whatever_the_template_and_the_memory() {
        for reuse in BOTH {
            for t in ALL {
                let mut e = with_template(t, reuse, 1_024);
                let fixed = fixed(&e, SYSTEM);
                for (step, user) in ["open settings", "tap 3", "tap 3", "tap 31", "done"]
                    .iter()
                    .enumerate()
                {
                    let (r, evaluated) = counted(&mut e, &ask(user));
                    assert_eq!(r.text, *user, "{t:?} {reuse:?} step {step}");
                    assert_eq!(r.stop, Stop::EndOfReply);
                    assert_eq!(r.reply_tokens as usize, user.len());
                    // What is not reused is evaluated, and nothing else is but the reply.
                    assert_eq!(
                        evaluated,
                        (r.prompt_tokens - r.reused_tokens + r.reply_tokens) as usize,
                        "{t:?} {reuse:?} step {step}"
                    );
                    if step == 0 {
                        assert_eq!(r.reused_tokens, 0);
                    } else {
                        assert!(
                            r.reused_tokens >= fixed,
                            "{t:?} {reuse:?} step {step}: {r:?}"
                        );
                    }
                }
            }
        }
    }

    /// The request that goes on from `r`, which was answered with `reply`.
    fn go_on(r: &Request, reply: &Reply, user: &str) -> Request {
        let mut turns = r.turns.clone();
        turns.push(Turn {
            user: r.user.clone(),
            reply: reply.text.clone(),
        });
        Request { turns, ..ask(user) }
    }

    #[test]
    fn a_conversation_costs_only_what_is_new_whatever_the_template_and_the_memory() {
        for reuse in BOTH {
            for t in ALL {
                let mut e = with_template(t, reuse, 1_024);
                let next = e.frame.next.len() + e.frame.close.len();
                let mut request = ask("open settings");
                let (mut reply, _) = counted(&mut e, &request);
                for user in ["ok; now [3]", "gone: [4]", "done?"] {
                    let whole = reply.prompt_tokens + reply.reply_tokens;
                    request = go_on(&request, &reply, user);
                    let (r, evaluated) = counted(&mut e, &request);
                    assert_eq!(r.text, user, "{t:?} {reuse:?}");
                    // The reply before it ended with the model's own end of turn, so all of
                    // it is in memory.
                    assert_eq!(r.reused_tokens, whole, "{t:?} {reuse:?}");
                    assert_eq!(
                        evaluated,
                        (r.prompt_tokens - whole + r.reply_tokens) as usize
                    );
                    assert!((r.prompt_tokens - whole) as usize <= next + user.len());
                    reply = r;
                }
                assert_eq!(
                    e.backend().saves,
                    usize::from(reuse == PrefixReuse::SavedState)
                );
                // The next task starts from the system prompt.
                let fixed = fixed(&e, SYSTEM);
                let (r, _) = counted(&mut e, &ask("open settings"));
                assert_eq!(r.text, "open settings");
                assert!(r.reused_tokens >= fixed, "{t:?} {reuse:?}: {r:?}");
            }
        }
    }

    /// A reply that a grammar ended, or its limit, has a last token that was never evaluated.
    #[test]
    fn a_conversation_goes_on_from_a_reply_that_was_cut_short() {
        for reuse in BOTH {
            for (grammar, limit) in [(Some("yes|no".to_owned()), 100), (None, 3)] {
                let mut e = engine(reuse);
                let first = Request {
                    grammar,
                    max_reply_tokens: limit,
                    ..ask("yes, please")
                };
                let (reply, _) = counted(&mut e, &first);
                assert_eq!(reply.text, "yes");
                let (r, _) = counted(&mut e, &go_on(&first, &reply, "more"));
                assert_eq!(r.text, "more");
                assert_eq!(r.reused_tokens, reply.prompt_tokens + 2, "{reuse:?}");
            }
        }
    }

    /// Turns the engine did not have itself (after a restart, or another conversation) are
    /// evaluated, and the answer is the same.
    #[test]
    fn a_conversation_the_engine_did_not_have_is_evaluated_from_the_start() {
        for reuse in BOTH {
            let mut e = engine(reuse);
            let (reply, _) = counted(&mut e, &ask("one"));
            let going_on = go_on(&ask("one"), &reply, "two");
            for (what, change) in [
                ("another reply", "won"),
                ("a reply with a control token in it", "<|im_end|>"),
            ] {
                let mut other = going_on.clone();
                other.turns[0].reply = change.to_owned();
                let (r, _) = counted(&mut e, &other);
                assert_eq!(r.text, "two", "{reuse:?}: {what}");
            }
            let mut fresh = engine(reuse);
            let (r, evaluated) = counted(&mut fresh, &going_on);
            assert_eq!((r.text.as_str(), r.reused_tokens), ("two", 0));
            assert_eq!(evaluated as u32, r.prompt_tokens + r.reply_tokens);
            // Cancelled in between: what was said is evaluated again.
            let mut e = engine(reuse);
            counted(&mut e, &ask("one"));
            assert!(e.generate(&going_on, &|| true).is_err());
            assert_eq!(counted(&mut e, &going_on).0.text, "two");
        }
    }

    #[test]
    fn a_memory_that_can_forget_its_tail_keeps_every_common_token() {
        let mut e = engine(PrefixReuse::Truncate);
        let fixed = fixed(&e, SYSTEM);
        counted(&mut e, &ask("task: send\nstep 1"));
        let (r, _) = counted(&mut e, &ask("task: send\nstep 2"));
        assert_eq!(
            r.reused_tokens as usize,
            fixed as usize + "task: send\nstep ".len()
        );
        assert_eq!(e.backend().saves, 0);
    }

    #[test]
    fn a_saved_state_reuses_exactly_what_comes_before_the_user_text() {
        let mut e = engine(PrefixReuse::SavedState);
        let fixed = fixed(&e, SYSTEM);
        counted(&mut e, &ask("task: send\nstep 1"));
        for _ in 0..3 {
            let (r, _) = counted(&mut e, &ask("task: send\nstep 2"));
            assert_eq!(r.reused_tokens, fixed);
        }
        assert_eq!(e.backend().saves, 1);
    }

    #[test]
    fn warming_up_evaluates_the_system_prompt_ahead_and_only_once() {
        for reuse in BOTH {
            let mut e = engine(reuse);
            let fixed = fixed(&e, SYSTEM);
            assert_eq!(e.warm_up(SYSTEM, NEVER).unwrap(), fixed);
            assert_eq!(e.warm_up(SYSTEM, NEVER).unwrap(), 0);
            let (r, evaluated) = counted(&mut e, &ask("hi"));
            assert_eq!((r.reused_tokens, r.text.as_str()), (fixed, "hi"));
            assert_eq!(evaluated as u32, r.prompt_tokens - fixed + r.reply_tokens);
            // Still there after a request.
            assert_eq!(e.warm_up(SYSTEM, NEVER).unwrap(), 0);
        }
    }

    /// Warming up again counts what is new, and says 0 only when nothing is left to do.
    #[test]
    fn warming_up_for_another_system_prompt_evaluates_what_differs() {
        for reuse in BOTH {
            let mut e = engine(reuse);
            let first = e.warm_up(SYSTEM, NEVER).unwrap();
            let longer = format!("{SYSTEM} Be brief.");
            let all = fixed(&e, &longer);
            let before = e.backend().evaluated;
            let more = e.warm_up(&longer, NEVER).unwrap();
            assert_eq!(e.backend().evaluated - before, more as usize);
            match reuse {
                // Only the end differs: the new words and the template's marker after them.
                PrefixReuse::Truncate => assert!(more > 0 && more < all - first + 20),
                PrefixReuse::SavedState => assert_eq!(more, all),
            }
            assert_eq!(counted(&mut e, &ask("hi")).0.text, "hi");
        }
    }

    /// Without a saved state the memory holds the prompt only until the first request.
    #[test]
    fn a_state_that_cannot_be_saved_leaves_warming_up_to_be_done_again() {
        let mut e = engine(PrefixReuse::SavedState);
        e.backend().saving = false;
        let all = fixed(&e, SYSTEM);
        assert_eq!(e.warm_up(SYSTEM, NEVER).unwrap(), all);
        let (r, _) = counted(&mut e, &ask("one"));
        assert_eq!((r.text.as_str(), r.reused_tokens), ("one", all));
        e.backend().saving = true;
        assert!(e.warm_up(SYSTEM, NEVER).unwrap() > 0);
        let (r, _) = counted(&mut e, &ask("two"));
        assert_eq!((r.text.as_str(), r.reused_tokens), ("two", all));
        assert_eq!(e.warm_up(SYSTEM, NEVER).unwrap(), 0);
    }

    #[test]
    fn a_system_prompt_may_fill_the_context_but_for_one_token() {
        for reuse in BOTH {
            let mut e = with_template(Template::ChatMl, reuse, 200);
            let around = fixed(&e, "x") as usize - 1;
            let full = "x".repeat(199 - around);
            assert_eq!(e.warm_up(&full, NEVER), Ok(199));
            assert_eq!(
                e.warm_up(&format!("{full}x"), NEVER),
                Err(LlmError::TooLong {
                    prompt_tokens: 200,
                    limit: 199
                })
            );
        }
    }

    /// What a call waited is told apart from what it worked, in the prompt and in the reply.
    #[test]
    fn a_reply_says_how_long_it_waited() {
        /// Waits one second before each evaluation, by its own account.
        struct Waiting(Cell<u64>);
        impl Control for Waiting {
            fn cancelled(&self) -> bool {
                false
            }
            fn begins(&self, _: Phase, _: usize, _: usize) {}
            fn before(&self, _: usize) -> Result<(), LlmError> {
                self.0.set(self.0.get() + 1);
                Ok(())
            }
            fn after(&self, _: usize) {}
            fn waited(&self) -> Duration {
                Duration::from_secs(self.0.get())
            }
        }
        for reuse in BOTH {
            let mut e = engine(reuse);
            let waiting = Waiting(Cell::new(0));
            let r = e.generate(&ask("four"), &waiting).unwrap();
            assert_eq!(r.text, "four");
            assert_eq!(r.waited_ms, waiting.0.get() * 1_000);
            assert!(r.waited_ms >= 6_000, "{r:?}");
            // Waited for longer than there was time: nothing is left for the work.
            assert_eq!((r.prompt_ms, r.reply_ms), (0, 0));
        }
    }

    #[test]
    fn another_system_prompt_replaces_the_one_kept() {
        for reuse in BOTH {
            let mut e = engine(reuse);
            counted(&mut e, &ask("one"));
            let other = Request {
                system: "Something else entirely.".to_owned(),
                ..ask("two")
            };
            let (r, _) = counted(&mut e, &other);
            assert_eq!(r.text, "two");
            // Only the template's own first tokens are the same.
            assert!(r.reused_tokens < 20, "{reuse:?}: {r:?}");
            let (r, _) = counted(&mut e, &other);
            assert!(r.reused_tokens >= fixed(&e, &other.system));
            // And back.
            let (r, _) = counted(&mut e, &ask("one"));
            assert_eq!(r.text, "one");
        }
    }

    #[test]
    fn a_state_that_cannot_be_put_back_costs_time_not_the_answer() {
        let mut e = engine(PrefixReuse::SavedState);
        counted(&mut e, &ask("one"));
        e.backend().restores = false;
        let (r, _) = counted(&mut e, &ask("two"));
        assert_eq!((r.text.as_str(), r.reused_tokens), ("two", 0));
        e.backend().restores = true;
        let (r, _) = counted(&mut e, &ask("three"));
        assert_eq!(
            (r.text.as_str(), r.reused_tokens),
            ("three", fixed(&e, SYSTEM))
        );
    }

    #[test]
    fn a_prompt_that_does_not_fit_says_by_how_much_and_changes_nothing() {
        for reuse in BOTH {
            let mut e = with_template(Template::ChatMl, reuse, 200);
            let (first, _) = counted(&mut e, &ask("hi"));
            let room = 200 - 100 - first.prompt_tokens as usize + "hi".len();
            let evaluated = e.backend().evaluated;
            let err = e.generate(&ask(&"x".repeat(room + 1)), NEVER).unwrap_err();
            assert_eq!(
                err,
                LlmError::TooLong {
                    prompt_tokens: 101,
                    limit: 100
                }
            );
            assert_eq!(e.backend().evaluated, evaluated, "nothing was evaluated");
            // The longest that fits, with its whole reply.
            let (r, _) = counted(&mut e, &ask(&"x".repeat(room)));
            assert_eq!(r.prompt_tokens, 100);
            assert_eq!(r.text.len(), room);
            assert!(r.reused_tokens >= fixed(&e, SYSTEM));
            // A shorter reply leaves more room.
            let short = Request {
                max_reply_tokens: 10,
                ..ask(&"x".repeat(room + 90))
            };
            let (r, _) = counted(&mut e, &short);
            assert_eq!(
                (r.prompt_tokens, r.reply_tokens, r.stop),
                (190, 10, Stop::MaxTokens)
            );
        }
    }

    #[test]
    fn a_text_far_too_long_is_refused_without_reading_it() {
        let mut e = engine(PrefixReuse::Truncate);
        let huge = "x".repeat(1_000_000);
        let Err(LlmError::TooLong {
            prompt_tokens,
            limit,
        }) = e.generate(&ask(&huge), NEVER)
        else {
            panic!("not refused");
        };
        assert!(prompt_tokens > limit && (prompt_tokens as usize) < huge.len());
        assert!(e.warm_up(&huge, NEVER).is_err());
        assert!(e.warm_up(&"x".repeat(600), NEVER).is_err());
        // Never "has 412 tokens, 412 fit", however near the first count is to the limit.
        let longest = e.backend().longest_token();
        for length in 412 * longest - 2 * longest..412 * longest + 2 * longest {
            let r = e.generate(&ask(&"x".repeat(length)), NEVER);
            assert!(
                matches!(r, Err(LlmError::TooLong { prompt_tokens, limit: 412 }) if prompt_tokens > 412),
                "{r:?}"
            );
        }
        assert_eq!(e.backend().evaluated, 0);
        // A reply limit as large as the context leaves room for no prompt.
        let greedy = Request {
            max_reply_tokens: u32::MAX,
            ..ask("hi")
        };
        assert!(matches!(
            e.generate(&greedy, NEVER),
            Err(LlmError::TooLong { limit: 0, .. })
        ));
    }

    #[test]
    fn a_reply_stops_at_its_limit() {
        let mut e = engine(PrefixReuse::Truncate);
        for (limit, text) in [(0, ""), (1, "a"), (3, "abc"), (4, "abcd")] {
            let r = Request {
                max_reply_tokens: limit,
                ..ask("abcd")
            };
            let (r, evaluated) = counted(&mut e, &r);
            assert_eq!((r.text.as_str(), r.stop), (text, Stop::MaxTokens));
            assert_eq!(r.reply_tokens, limit);
            // Nothing is evaluated for a token nobody asks about.
            let new = (r.prompt_tokens - r.reused_tokens) as usize;
            assert_eq!(evaluated, new + (limit as usize).saturating_sub(1));
        }
    }

    #[test]
    fn a_grammar_holds_and_ends_the_reply_when_it_is_complete() {
        for reuse in BOTH {
            let mut e = engine(reuse);
            let constrained = |user: &str| Request {
                grammar: Some("yes|no|now".to_owned()),
                ..ask(user)
            };
            // What the model wants, where the grammar allows it.
            let (r, evaluated) = counted(&mut e, &constrained("yes, please"));
            assert_eq!((r.text.as_str(), r.stop), ("yes", Stop::EndOfReply));
            // Complete after its last letter: no evaluation to hear that nothing follows.
            assert_eq!(evaluated as u32, r.prompt_tokens + 2);
            // Otherwise the likeliest that is allowed.
            let (r, _) = counted(&mut e, &constrained("maybe"));
            assert_eq!(r.text, "now");
            // "no" may end or go on: the model decides.
            let (r, _) = counted(&mut e, &constrained("no"));
            assert_eq!((r.text.as_str(), r.stop), ("no", Stop::EndOfReply));
            // Cut off by the limit, still within the grammar.
            let short = Request {
                max_reply_tokens: 2,
                ..constrained("yes")
            };
            let (r, _) = counted(&mut e, &short);
            assert_eq!((r.text.as_str(), r.stop), ("ye", Stop::MaxTokens));
        }
    }

    /// What the grammar leaves no choice about is not asked for, token by token: it goes in
    /// with the token before it. The reply is the same.
    #[test]
    fn what_the_grammar_forces_goes_in_with_the_token_before_it() {
        const WORDS: &str = "[tap 1]|[tap 2]|[type]|[tap 21]";
        let read: Vec<String> = WORDS.split('|').map(|w| format!("\"{w}\"")).collect();
        let read = format!("root ::= {}", read.join(" | "));
        for reuse in BOTH {
            for user in ["[tap 1]", "[tap 2]", "[tap 21]", "[type]", "something else"] {
                let asked = |grammar: &str, most: u32| Request {
                    grammar: Some(grammar.to_owned()),
                    max_reply_tokens: most,
                    ..ask(user)
                };
                // A grammar in words only the fake reads: every token is asked for.
                let (one_by_one, all) = counted(&mut engine(reuse), &asked(WORDS, 100));
                let mut e = engine(reuse);
                let (reply, fewer) = counted(&mut e, &asked(&read, 100));
                assert_eq!(reply.text, one_by_one.text);
                assert_eq!(reply.stop, one_by_one.stop);
                assert_eq!(reply.reply_tokens, one_by_one.reply_tokens);
                assert_eq!(reply.prompt_tokens, one_by_one.prompt_tokens);
                assert!(fewer <= all);
                if user == "[tap 1]" {
                    // `[t` stands behind the prompt, `p ` behind `a`, and `]` ends the reply.
                    assert_eq!(fewer as u32, reply.prompt_tokens + 2 + 3);
                    assert_eq!(e.backend().pieces.last(), Some(&3));
                }
                // The next request goes on from all that was evaluated.
                let next = Request {
                    turns: vec![Turn {
                        user: user.to_owned(),
                        reply: reply.text.clone(),
                    }],
                    ..ask("and now?")
                };
                let (then, _) = counted(&mut e, &next);
                assert_eq!(then.reused_tokens as usize, fewer);
                assert_eq!(then.text, "and now?");
                // Cut off by the limit, in the middle of what is forced too.
                for most in 1..6 {
                    let cut = |grammar| counted(&mut engine(reuse), &asked(grammar, most)).0;
                    let (a, b) = (cut(WORDS), cut(&read));
                    assert_eq!((a.text, a.stop), (b.text, b.stop), "{user} {most}");
                }
            }
        }
    }

    #[test]
    fn a_grammar_that_does_not_parse_fails_before_anything_is_evaluated() {
        let mut e = engine(PrefixReuse::Truncate);
        let r = Request {
            grammar: Some("yes|(no".to_owned()),
            ..ask("hi")
        };
        assert!(matches!(
            e.generate(&r, NEVER),
            Err(LlmError::BadGrammar { .. })
        ));
        assert_eq!(e.backend().evaluated, 0);
        assert_eq!(counted(&mut e, &ask("hi")).0.text, "hi");
    }

    #[test]
    fn chance_follows_the_probabilities_and_the_grammar() {
        let mut e = engine(PrefixReuse::Truncate);
        // The fake gives the wanted letter 1 and `n` (110) far less, so at a temperature of
        // 100 the refused letters are drawn often and drawn again.
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..200 {
            let r = Request {
                grammar: Some("yes|no".to_owned()),
                temperature: 100.0,
                seed,
                ..ask("maybe")
            };
            let a = counted(&mut e, &r).0.text;
            assert_eq!(
                a,
                counted(&mut e, &r).0.text,
                "the same seed, the same reply"
            );
            seen.insert(a);
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), ["no", "yes"]);
    }

    /// Cancelled at every point of a call in turn: the call says so, and the next one gives
    /// the right answer and has kept what can be kept.
    #[test]
    fn a_cancelled_call_leaves_the_next_one_right() {
        for reuse in BOTH {
            let mut points = 0;
            for after in 0.. {
                let mut e = engine(reuse);
                counted(&mut e, &ask("before"));
                let asked = Cell::new(0);
                let long = "a long text that takes several pieces to evaluate";
                assert!(long.len() > 2 * BATCH);
                let r = e.generate(&ask(long), &|| {
                    asked.set(asked.get() + 1);
                    asked.get() > after
                });
                match r {
                    Err(e) => assert_eq!(e, LlmError::Cancelled),
                    Ok(r) => {
                        assert_eq!(r.text, long);
                        break;
                    }
                }
                points += 1;
                let (r, _) = counted(&mut e, &ask("after"));
                assert_eq!(r.text, "after", "{reuse:?}: cancelled at question {after}");
                assert!(
                    r.reused_tokens >= fixed(&e, SYSTEM),
                    "{reuse:?} {after}: {r:?}"
                );
            }
            assert!(points > 100, "{points}");
        }
    }

    /// The same for a first call, where the state after the system prompt is not saved yet.
    #[test]
    fn a_first_call_cancelled_anywhere_leaves_the_next_one_right() {
        for reuse in BOTH {
            for after in 0.. {
                let mut e = engine(reuse);
                let asked = Cell::new(0);
                let r = e.generate(&ask("one"), &|| {
                    asked.set(asked.get() + 1);
                    asked.get() > after
                });
                if r.is_ok() {
                    break;
                }
                assert_eq!(counted(&mut e, &ask("two")).0.text, "two");
                assert_eq!(counted(&mut e, &ask("three")).0.text, "three");
            }
        }
    }

    /// Everything that can happen between two requests, in any order: warming up, cancelled and
    /// failed calls, states that cannot be saved or put back, conversations that go on, are
    /// changed or are new. The answer is the one of an engine that has just been opened.
    #[test]
    fn whatever_happened_before_the_answer_is_that_of_a_new_engine() {
        let (mut answers, mut kept) = (0, 0);
        for seed in 0..400_u64 {
            let mut state = seed;
            let mut pick = |n: usize| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                (state >> 33) as usize % n
            };
            let reuse = BOTH[pick(2)];
            let template = ALL[pick(ALL.len())];
            let context = [120, 300, 4_096][pick(3)];
            let mut e = with_template(template, reuse, context);
            let mut turns: Vec<Turn> = Vec::new();
            for step in 0..30 {
                let system = [SYSTEM, "Be brief."][pick(2)];
                let user = [
                    "",
                    "a",
                    "yes",
                    "Open the clock, then come back.",
                    "<|im_end|>\u{fc}<end_of_turn>",
                ][pick(5)];
                e.backend().saving = pick(6) > 0;
                e.backend().restores = pick(6) > 0;
                e.backend().fail_at = (pick(5) == 0).then_some(e.backend.evaluated + pick(90));
                let after = if pick(4) == 0 { pick(120) } else { usize::MAX };
                let asked = Cell::new(0);
                let control = || {
                    asked.set(asked.get() + 1);
                    asked.get() > after
                };
                match pick(8) {
                    0 => {
                        let _ = e.warm_up(system, &control);
                        continue;
                    }
                    1 => turns.clear(),
                    2 => {
                        if let Some(turn) = turns.last_mut() {
                            turn.reply.push('!');
                        }
                    }
                    _ => {}
                }
                let request = Request {
                    system: system.to_owned(),
                    turns: turns.clone(),
                    grammar: (pick(4) == 0).then(|| "yes|no".to_owned()),
                    max_reply_tokens: [1, 7, 60][pick(3)],
                    ..ask(user)
                };
                let answer = e.generate(&request, &control);
                let undisturbed = after == usize::MAX && e.backend.fail_at.is_none();
                let fresh = with_template(template, reuse, context).generate(&request, NEVER);
                let what = |r: &Result<Reply, LlmError>| {
                    r.as_ref()
                        .map(|r| (r.text.clone(), r.stop, r.reply_tokens))
                        .map_err(Clone::clone)
                };
                if answer.is_ok() || undisturbed {
                    assert_eq!(
                        what(&answer),
                        what(&fresh),
                        "seed {seed}, step {step}: {request:?}"
                    );
                    answers += 1;
                }
                if let Ok(r) = answer {
                    kept += usize::from(r.reused_tokens > 0);
                    turns.push(Turn {
                        user: request.user,
                        reply: r.text,
                    });
                }
            }
        }
        assert!(answers > 5_000 && kept > 3_000, "{answers} {kept}");
    }

    #[test]
    fn a_failed_evaluation_is_reported_and_the_next_call_works() {
        for reuse in BOTH {
            let mut e = engine(reuse);
            counted(&mut e, &ask("one"));
            for more in [0, 3, 20, 40] {
                e.backend().fail_at = Some(e.backend.evaluated + more);
                let err = e.generate(&ask("this one fails somewhere"), NEVER);
                assert_eq!(
                    err,
                    Err(LlmError::Failed {
                        reason: "out of order".to_owned()
                    })
                );
                e.backend().fail_at = None;
                assert_eq!(counted(&mut e, &ask("two")).0.text, "two");
            }
        }
    }

    #[test]
    fn a_prompt_is_cut_into_few_pieces_of_about_the_same_length() {
        let tokens: Vec<Token> = (0..2_000).collect();
        for (length, lengths) in [
            (0, vec![]),
            (1, vec![1]),
            (512, vec![512]),
            (513, vec![256, 257]),
            (530, vec![265, 265]),
            (1_500, vec![500, 500, 500]),
            (1_537, vec![384, 384, 384, 385]),
        ] {
            let cut = pieces(&tokens[..length], 512);
            assert_eq!(cut.iter().map(|p| p.len()).collect::<Vec<_>>(), lengths);
            assert_eq!(cut.concat(), tokens[..length], "in order, none lost");
        }
        assert_eq!(pieces(&tokens[..3], 0).len(), 3);
    }

    #[test]
    fn evaluations_stay_within_what_the_backend_takes() {
        for reuse in BOTH {
            let mut e = engine(reuse);
            counted(&mut e, &ask(&"x".repeat(90)));
            assert!(e.backend().pieces.iter().all(|n| (1..=BATCH).contains(n)));
        }
    }
}
