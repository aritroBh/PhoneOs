//! Recording a flow while a session runs, and deciding what of it is learned.
//!
//! The recorder keeps every step that worked, with the screen it was chosen on, in memory
//! only. [`Recorder::finish`] is the one place that decides what a run teaches:
//!
//! * **Nothing**, when the run did not succeed, when the owner declined a step, when what a
//!   step did is not known, when a person or a tool was needed (`AskUser`, `CallTool`), when
//!   a point on a picture was tapped, or when the request holds something private.
//! * **Its steps up to the first one that cannot be known to mean the same next time**
//!   ([`Why`]). There the flow ends in [`FlowAction::HandBack`], and the model goes on from
//!   that place: typing a secret, a text the model wrote itself, "the latest" or "tomorrow"
//!   chosen from a list, one of several equal buttons, a counter pressed until it was right.
//! * **What the end looked like**, so a replay says "done" only at such an end. Where a
//!   step was refused on the way, or the end cannot be kept, the model looks at it.
//!
//! A run whose steps hold more text than a flow may ([`MAX_FLOW_TEXT`]: a control named with a
//! whole article, a link of megabytes) teaches nothing either.
//!
//! `Look`, `Done` and `Fail` are not steps and are ignored. Typing exactly one
//! `{{profile.KEY}}` placeholder is kept as [`FlowText::Profile`] (the key, never the
//! value), sensitive fields included; the agent puts the value in at execution time.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use jarvis_proto::{Action, CompactScreen, Element, RiskCategory, Role};
use jarvis_safety::signin::takes_a_code;
use jarvis_safety::{classify, credential_like_field, owner_gave_url};

use crate::flow::{
    flow_id_under, place_hash, screen_signature, Bindings, Flow, FlowAction, FlowStep, FlowText,
    MAX_FLOW_TEXT, MAX_STEPS,
};
use crate::intent::{find_span, intent_key, literal_count, match_slotted, slotted_key, MAX_SLOTS};
use crate::look::{
    called, goes_back, is_empty_field, is_no_choice, is_only_one_called_so, leads_on, name_of,
    named, number_appeared, says_what_is_meant, texts_of, End, Last, Look, Mark, Named, Own, Part,
    Reading, Seen, Sight, Way,
};
use crate::private::{holds_value, is_private};
use crate::profile::placeholder_key;
use crate::request::{
    asks, holds_in_value::SECOND, moving, names_controls, only_goes, only_searches,
    only_starts_or_closes, tells_a_number, Request,
};
use crate::store::is_kept;
use crate::words::{has_number, numbers, tokens};

/// Most text of the screens a recording keeps in the app's memory until the run ends, in
/// bytes. Real screens hold some ten kilobytes, but a page can hold megabytes, and a run looks at
/// up to [`MAX_STEPS`] of them.
const MAX_LOOKS_TEXT: usize = 32 * 1024 * 1024;

/// One successful step handed to the [`Recorder`].
#[derive(Debug, Clone)]
pub struct RecordedStep<'a> {
    /// The action that was executed.
    pub action: Action,
    /// The element the action's index referred to, if it has one.
    pub element: Option<&'a Element>,
    /// The screen the action was chosen on (before executing it).
    pub screen: &'a CompactScreen,
}

/// Why a flow ends before the run did. The texts are stored and shown to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    SecureField,
    SensitiveValue,
    Written,
    Moving,
    Twin,
    Unnamed,
    Counted,
    Address,
    NoPage,
    NotShown,
    Filled,
    Picture,
    Failed,
    Owners,
}

impl Why {
    fn text(self) -> &'static str {
        match self {
            Why::SecureField => "secure field",
            Why::SensitiveValue => "sensitive value",
            Why::Written => "this text is written anew each time",
            Why::Moving => "what the request means here has to be looked up each time",
            Why::Twin => "there are several equal controls",
            Why::Unnamed => "nothing says which of these is meant",
            Why::Counted => "how often to press depends on what is shown",
            Why::Address => "the address was not in the request",
            Why::NoPage => "nothing tells which page this is",
            Why::NotShown => "the page does not show what was asked for",
            Why::Filled => "what stands in a field here is not in the request",
            Why::Picture => "chosen from a picture of the screen",
            Why::Failed => "a step did not work here",
            Why::Owners => "this part is the owner's",
        }
    }
}

/// A step as it is kept while the session runs.
#[derive(Clone)]
struct Taken {
    action: Action,
    /// Its control on `look`, by index.
    target: Option<u32>,
    look: Look,
    place: Option<String>,
}

/// Collects the steps of a running session and produces a [`Flow`] on success.
#[derive(Clone)]
pub struct Recorder {
    request: Request,
    steps: Vec<Taken>,
    /// Why this session teaches nothing, once it does not.
    spoiled: Option<&'static str>,
    /// The step from which on nothing is learned.
    cut: Option<(usize, Why)>,
    /// Whether a step was refused (see [`Recorder::step_refused`]).
    refused: bool,
    /// The bytes of text a flow of these steps would hold: the names of the controls, what was
    /// typed and the links (see [`MAX_FLOW_TEXT`]).
    text_len: usize,
    /// The bytes of text on the looks kept (see [`MAX_LOOKS_TEXT`]).
    looks_len: usize,
    sensitive_values: Vec<String>,
    /// Words of the request were meant for a password or code field.
    secret_words: bool,
    end: Option<(Look, String)>,
}

/// Never shows screens, typed text or the request.
impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recorder")
            .field("steps", &self.steps.len())
            .field("spoiled", &self.spoiled)
            .field("cut", &self.cut)
            .finish_non_exhaustive()
    }
}

/// What a typing step typed.
enum Typed {
    /// A profile value, by its key.
    Profile(String),
    /// The owner's words, as they stand in the request (their place, when they stand there
    /// once).
    Owners(Option<(usize, usize)>),
    /// Something else.
    Written,
}

impl Recorder {
    /// Starts recording for a request.
    pub fn new(request: impl Into<Request>) -> Self {
        Self {
            request: request.into(),
            steps: Vec::new(),
            spoiled: None,
            cut: None,
            refused: false,
            text_len: 0,
            looks_len: 0,
            sensitive_values: Vec::new(),
            secret_words: false,
            end: None,
        }
    }

    /// Registers values (e.g. sensitive profile fields) that must never be stored: typing one
    /// becomes a hand-back step, a request that holds one teaches nothing.
    pub fn set_sensitive_values(&mut self, values: Vec<String>) {
        self.sensitive_values = values
            .into_iter()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .collect();
    }

    /// Registers one more such value: a text typed into a field whose content is never shown (a
    /// code, a card's number).
    pub fn add_sensitive_value(&mut self, value: &str) {
        let value = value.trim();
        if !value.is_empty() {
            self.sensitive_values.push(value.to_owned());
        }
    }

    /// `text` was meant for a password or code field, into which nothing is typed. When it
    /// stands in the request, the request is private.
    pub fn meant_for_a_secret_field(&mut self, text: &str) {
        self.secret_words |= self.request.wrote(text);
    }

    /// Why the session cannot become a flow, if it already cannot.
    pub fn non_recordable_reason(&self) -> Option<&'static str> {
        self.spoiled
    }

    /// Nothing is learned from this session: the owner declined a step, or what a step did
    /// is not known.
    pub fn spoil(&mut self, why: &'static str) {
        if self.spoiled.is_none() {
            self.spoiled = Some(why);
            self.steps.clear();
        }
    }

    /// A step was carried out here and did not work, or not visibly: the steps so far may be
    /// learned, what came after them not. The run may have ended well, but a flow without
    /// this step would leave out something that was wanted, and perhaps happened.
    pub fn step_failed(&mut self) {
        self.cut_here(Why::Failed);
    }

    /// A step was refused before anything was sent (an element that is not there, an app the
    /// owner has forbidden). The steps around it are as good as ever; but whether something
    /// that was wanted is missing is not known, so the model looks at the end of the next
    /// replay, and its "done" settles it.
    pub fn step_refused(&mut self) {
        self.refused = true;
    }

    /// The next step was chosen from a picture of the screen: nothing in the list of its
    /// elements says why, so nothing can say later that it still means the same.
    pub fn chosen_from_picture(&mut self) {
        self.cut_here(Why::Picture);
    }

    /// The next part of the task was the owner's (Face ID, a purchase sheet, a password iOS or
    /// they filled in): a replay goes up to here and no further.
    pub fn owners_part(&mut self) {
        self.cut_here(Why::Owners);
    }

    fn cut_here(&mut self, why: Why) {
        if self.cut.is_none() {
            self.cut = Some((self.steps.len(), why));
        }
    }

    /// Records one successful step of which nothing but the element list is known (see
    /// [`Recorder::record_on`]).
    pub fn record(&mut self, step: RecordedStep<'_>) {
        let known = step.action.element() == step.element.map(|e| e.index);
        if step.action.element().is_some() && !known {
            self.spoil("action target not resolvable");
            return;
        }
        self.record_on(step.action, &Look::plain(step.screen), None);
    }

    /// Records one successful step: the action, the look it was chosen on, and the place its
    /// input went to (`FlowStep::place`), so a replay can tell whether it runs in the same
    /// place.
    pub fn record_on(&mut self, action: Action, look: &Look, place: Option<String>) {
        if self.spoiled.is_some() || self.cut.is_some() {
            return;
        }
        match &action {
            Action::Done { .. } | Action::Fail { .. } | Action::Look => return,
            Action::CallTool { .. } => return self.spoil("tool call with side effects"),
            Action::AskUser { .. } => return self.spoil("needed the user"),
            Action::TapPoint { .. } => return self.spoil("coordinate tap"),
            _ => {}
        }
        let screen = &look.screen;
        let mut target = action.element();
        if target.is_some_and(|i| screen.get(i).is_none()) {
            return self.spoil("action target not resolvable");
        }
        // A `Type` without an element goes to the focused field; pin it to that field.
        if target.is_none() && matches!(action, Action::Type { .. }) {
            target = screen.elements.iter().find(|e| e.focused).map(|e| e.index);
        }
        if self.steps.len() >= MAX_STEPS {
            return self.spoil("too many steps");
        }
        // A page can name a control with a whole article, or lead to a link of megabytes.
        let name = target
            .and_then(|i| screen.get(i))
            .map_or(0, |e| e.label.len());
        let written = match &action {
            Action::Type { text, .. } => text.len(),
            Action::OpenUrl { url } => url.len(),
            _ => 0,
        };
        self.text_len = self.text_len.saturating_add(name).saturating_add(written);
        // Steps on an unchanged screen share one look.
        let last = self.steps.last().map(|s| &s.look.screen);
        if !last.is_some_and(|s| Arc::ptr_eq(s, &look.screen)) {
            self.looks_len = self.looks_len.saturating_add(look.text_len());
        }
        if self.text_len > MAX_FLOW_TEXT || self.looks_len > MAX_LOOKS_TEXT {
            return self.spoil("more text than a flow may hold");
        }
        self.steps.push(Taken {
            action,
            target,
            look: look.clone(),
            place,
        });
    }

    /// The screen the run ended on, and the last words of the model (they say whether the
    /// request was a question). Without it the model looks at the end of every replay.
    pub fn ended_on(&mut self, look: &Look, summary: &str) {
        self.end = Some((look.clone(), summary.to_owned()));
    }

    /// Ends recording: the flow, or `None` when nothing is learned (see the module docs).
    /// `stamp` is its place in the order of use (`FlowStore::next_stamp`).
    ///
    /// The flow's app is the foreground app of the last step that had a target control, else
    /// of the last step. Typed text that stands once in the request becomes a slot (`{1}`,
    /// `{2}`, ...) in both the steps and the intent key; if the slotted key would not
    /// round-trip through [`match_slotted`] on the original request, or would have no word
    /// of its own, the flow is stored unslotted instead.
    pub fn finish(self, success: bool, stamp: u64) -> Option<Flow> {
        if !success || self.spoiled.is_some() || self.steps.is_empty() || self.is_private() {
            return None;
        }
        let this = self.without_the_way_back();
        let sensitive = this.sensitive_values.clone();
        // With the request's words, which may be long too. And not what the next reading of the
        // memory would drop: stored, a request is one line, and may read like a secret there.
        this.learned(stamp)
            .filter(|flow| flow.is_small() && is_kept(flow, &sensitive))
    }

    /// The steps without the way back from the page the app had been left on (Mum's chat, for
    /// a message to Sam): the next time that is another page, and where the way back came out
    /// a routine begins as well as at the front.
    fn without_the_way_back(mut self) -> Self {
        let is_wait = |s: &Taken| matches!(s.action, Action::Wait { .. });
        let brings_up = |s: &Taken| {
            is_wait(s)
                || matches!(
                    s.action,
                    Action::OpenApp { .. } | Action::OpenUrl { .. } | Action::PressHome
                )
        };
        let first = self.steps.iter().take_while(|s| brings_up(s)).count();
        let back = |(i, s): &(usize, &Taken)| {
            is_wait(s)
                || (matches!(s.action, Action::Tap { .. })
                    && s.element()
                        .zip(self.look_after(*i))
                        .is_some_and(|(e, after)| goes_back(&s.look, e, after)))
        };
        let last = self.steps.iter().enumerate().skip(first).take_while(back);
        let Some(end) = last.last().map(|(i, _)| i + 1) else {
            return self;
        };
        // Going back may be all that was wanted.
        if end < self.steps.len() {
            self.steps.drain(first..end);
            if let Some((at, _)) = &mut self.cut {
                *at = if *at < end {
                    first
                } else {
                    *at - (end - first)
                };
            }
        }
        self
    }

    /// [`Recorder::finish`] for a run that teaches something.
    fn learned(self, stamp: u64) -> Option<Flow> {
        let typed: Vec<Option<Typed>> = self.steps.iter().map(|s| self.typed(s)).collect();
        // Where the flow ends decides which typed texts are its slots, and the slots decide
        // which names and pages follow a value: settled in rounds, each ending it earlier.
        let mut cut = self.cut.unwrap_or((self.steps.len(), Why::Failed));
        loop {
            let kept = self.steps.get(..cut.0)?;
            let (key, spans) = self.slots(kept, &typed);
            let values = values_of(self.request.text(), &spans)?;
            let own = Own::new(&key, &values);
            let mut steps = Vec::with_capacity(kept.len() + 1);
            let mut stopped = None;
            for (i, step) in kept.iter().enumerate() {
                let plan = Plan {
                    recorder: &self,
                    key: &key,
                    own: &own,
                    spans: &spans,
                    before: &steps,
                    at: i,
                };
                match plan.learn(step, typed.get(i).and_then(Option::as_ref)) {
                    Ok(learned) => steps.push(learned),
                    Err(why) => {
                        stopped = Some((i, why));
                        break;
                    }
                }
            }
            if let Some(earlier) = stopped {
                cut = earlier;
                continue;
            }
            return self.flow(stamp, key, &spans, &values, &own, steps, cut);
        }
    }

    /// Puts the learned steps together.
    #[allow(clippy::too_many_arguments)] // one call; each is a finished part of the flow
    fn flow(
        &self,
        stamp: u64,
        key: String,
        spans: &[(usize, usize, u32)],
        values: &Bindings,
        own: &Own,
        mut steps: Vec<FlowStep>,
        cut: (usize, Why),
    ) -> Option<Flow> {
        let whole = cut.0 >= self.steps.len() && self.cut.is_none();
        let useless = steps
            .iter()
            .all(|s| matches!(s.action, FlowAction::Wait { .. }));
        if key.is_empty() || useless {
            return None;
        }
        let kept = self.steps.get(..cut.0)?;
        let app = kept
            .iter()
            .rev()
            .find(|s| s.target.is_some())
            .or(kept.last())
            .map(|s| s.look.screen.app_bundle_id.clone())?;
        let asks = asks(&key, &self.request)
            || (whole
                && self.end.as_ref().is_some_and(|(end, summary)| {
                    let shown: Vec<Vec<String>> = end
                        .screen
                        .elements
                        .iter()
                        .flat_map(|e| [Some(e.label.as_str()), e.value.as_deref()])
                        .flatten()
                        .map(tokens)
                        .collect();
                    tells_a_number(summary, &self.request, &shown)
                }));
        let trusted = whole && !self.refused;
        let end = self
            .end
            .as_ref()
            .filter(|_| trusted)
            .and_then(|(end, _)| self.end_of(&steps, end, own, &key, asks));
        if !whole {
            let reason = cut.1.text().to_owned();
            steps.push(FlowStep::new("", FlowAction::HandBack { reason }));
        }
        let takes: BTreeMap<u32, u8> = values
            .iter()
            .map(|(slot, v)| (*slot, self.request.value_holds(v) & !SECOND))
            .filter(|(_, held)| *held != 0)
            .collect();
        let shown: Vec<(usize, usize)> = spans.iter().map(|(s, e, _)| (*s, *e)).collect();
        let context = self.request.context();
        Some(Flow {
            id: flow_id_under(&key, &app, context),
            request: self.request.shown(&shown),
            context,
            skill: self.request.skill().map(str::to_owned),
            takes,
            asks,
            end,
            last_used_ms: stamp,
            ..Flow::new(key, app, steps)
        })
    }

    /// The end as it is kept. A run that only went somewhere found there that there was
    /// nothing to do ("Wi-Fi is on already"): whether that is so the next time is known only
    /// when going there was the request, when the page shows the state of what the request
    /// names, or when it says exactly the same again; else the model looks.
    /// (A question is always answered by the model; for it the end is only the page.)
    fn end_of(
        &self,
        steps: &[FlowStep],
        end: &Look,
        own: &Own,
        key: &str,
        asks: bool,
    ) -> Option<End> {
        let i = steps
            .iter()
            .rposition(|s| !matches!(s.action, FlowAction::Wait { .. }))?;
        let (taken, step) = (self.steps.get(i)?, steps.get(i)?);
        // Whether the last step is where the request wanted to go, and whether being in the
        // app is all there is to it.
        let app_name = |look: &'_ Look| look.screen.app_name.clone().unwrap_or_default();
        let (there, anywhere) = match &step.action {
            FlowAction::OpenApp { app } => {
                let names = [
                    app.as_str(),
                    &app_name(end),
                    &end.title().unwrap_or_default(),
                ];
                let page = own.is_only_about(&names) && only_starts_or_closes(key);
                let app = page && own.is_only_about(&names[..2]);
                (page, app)
            }
            FlowAction::PressHome => {
                let only = own.is_only_about(&["home screen", &app_name(&taken.look)]);
                (only && only_starts_or_closes(key), true)
            }
            FlowAction::OpenUrl { .. } => (only_goes(key), false),
            _ => {
                let target = taken.element().map(|e| texts_of(&taken.look, e).join(" "));
                let named = target.is_some_and(|t| own.is_mentioned_in(&t));
                (only_goes(key) && (named || own.is_only_about(&[])), false)
            }
        };
        let last = Last {
            before: &taken.look,
            mark: step.seen.as_ref().and_then(|s| s.mark.as_ref()),
            fingerprint: step.fingerprint,
            role: step.role.as_ref(),
            risky: taken.risk() != RiskCategory::None,
        };
        let way = Way {
            anywhere,
            told: self.only_led_to(steps, end, own, key),
            to_the_site: self.opened_the_site_of(end, steps.len()),
        };
        let mut kept = End::of(end, last, own, way)?;
        let done = asks
            || there
            || kept.shows_a_named_state()
            || steps
                .iter()
                .enumerate()
                .any(|(i, s)| self.did_something(i, s, key));
        (done || kept.only_if_it_says_the_same(end, own)).then_some(kept)
    }

    /// Whether the first steps, kept as `steps`, only led to the page `look`, and that page
    /// says by itself all they were chosen by (Sam's chat, Wi-Fi's settings): then it makes no
    /// difference whether they were taken or the app was left there.
    fn only_led_to(&self, steps: &[FlowStep], look: &Look, own: &Own, key: &str) -> bool {
        let named: Vec<String> = self
            .steps
            .iter()
            .take(steps.len())
            .filter_map(|s| Some(texts_of(&s.look, s.element()?).join(" ")))
            .collect();
        steps
            .iter()
            .enumerate()
            .all(|(i, s)| !self.did_something(i, s, key))
            && Sight::can_only_be_this(look, own, &named)
    }

    /// Whether one of the steps before step `at` opened the website on `look`. If not, it is
    /// the one that was open when the run came to the browser, and another one is as good.
    fn opened_the_site_of(&self, look: &Look, at: usize) -> bool {
        self.steps.iter().take(at).any(|s| {
            matches!(s.action, Action::OpenUrl { .. })
                || (s.look.screen.app_bundle_id == look.screen.app_bundle_id
                    && (s.is_in_the_page() || s.look.around.site.is_another(&look.around.site)))
        })
    }

    /// Whether the step `i`, kept as `step`, may have changed something, and did not only
    /// lead to another page.
    fn did_something(&self, i: usize, step: &FlowStep, key: &str) -> bool {
        let Some(taken) = self.steps.get(i) else {
            return false;
        };
        let after = self.look_after(i);
        match &step.action {
            FlowAction::OpenApp { .. }
            | FlowAction::OpenUrl { .. }
            | FlowAction::PressHome
            | FlowAction::Scroll { .. }
            | FlowAction::Wait { .. }
            | FlowAction::HandBack { .. } => false,
            FlowAction::Swipe { .. } => step.seen.as_ref().is_some_and(|s| s.mark.is_some()),
            // Looking for something is no change.
            FlowAction::Type { .. } | FlowAction::Clear => {
                only_searches(key) || taken.element().is_none_or(|e| e.role != Role::SearchField)
            }
            FlowAction::LongPress { .. } => true,
            // To go to where one can look for something is none either.
            FlowAction::Tap if taken.element().is_some_and(|e| e.role == Role::SearchField) => {
                false
            }
            FlowAction::Tap => {
                let opens = step
                    .seen
                    .as_ref()
                    .and_then(|s| s.mark.as_ref())
                    .is_some_and(Mark::opens);
                let led_on = opens
                    && taken.element().zip(after).is_some_and(|(e, after)| {
                        leads_on(e, after) || goes_back(&taken.look, e, after)
                    });
                !led_on || taken.risk() != RiskCategory::None
            }
        }
    }

    /// The screen after step `i`: the one the next step was chosen on, or the last one.
    fn look_after(&self, i: usize) -> Option<&Look> {
        self.steps
            .get(i + 1)
            .map(|s| &s.look)
            .or(self.end.as_ref().map(|(look, _)| look))
    }

    /// Whether the request, or what was typed for it, is private: nothing is learned from it,
    /// and no later request is told of it.
    pub fn is_private(&self) -> bool {
        self.secret_words
            || self
                .request
                .owner_texts()
                .any(|t| is_private(t) || holds_value(t, &self.sensitive_values))
            || self.steps.iter().any(|s| match &s.action {
                // The request held what went into a password or code field.
                Action::Type { text, .. } => {
                    placeholder_key(text).is_none()
                        && self.request.wrote(text)
                        && self.private_field(s)
                }
                _ => false,
            })
    }

    /// Whether what was typed in `step` went into a field for something private: a password
    /// field, one named like a code or a card number, or one nobody can tell.
    fn private_field(&self, step: &Taken) -> bool {
        let screen = &step.look.screen;
        match step.target.and_then(|i| screen.get(i)) {
            Some(e) => e.secure || credential_like_field(e) || takes_a_code(e),
            // No field known: taken for private when the last control used was a password
            // field, or the screen has one and nothing is focused.
            None => {
                let last_secure = self
                    .steps
                    .iter()
                    .take_while(|s| !std::ptr::eq(*s, step))
                    .filter_map(|s| s.look.screen.get(s.target?))
                    .last()
                    .is_some_and(|e| e.secure);
                last_secure || screen.elements.iter().any(|e| e.secure)
            }
        }
    }

    /// What `step` typed, if it typed.
    fn typed(&self, step: &Taken) -> Option<Typed> {
        let Action::Type { text, .. } = &step.action else {
            return None;
        };
        Some(if let Some(key) = placeholder_key(text) {
            Typed::Profile(key)
        } else if self.request.wrote(text) {
            Typed::Owners(find_span(self.request.text(), text.trim()))
        } else {
            Typed::Written
        })
    }

    /// The key of the request with the texts typed in `kept` as slots, and their places. Too
    /// many, overlapping, or not read back as they were: no slots.
    fn slots(&self, kept: &[Taken], typed: &[Option<Typed>]) -> (String, Vec<(usize, usize, u32)>) {
        let text = self.request.text();
        let mut spans: Vec<(usize, usize, u32)> = Vec::new();
        for t in typed.iter().take(kept.len()).flatten() {
            let Typed::Owners(Some((start, end))) = t else {
                continue;
            };
            let known = spans.iter().any(|(s, e, _)| s == start && e == end);
            let overlaps = spans.iter().any(|(s, e, _)| start < e && s < end);
            if known || overlaps || spans.len() >= MAX_SLOTS {
                continue;
            }
            let id = u32::try_from(spans.len() + 1).unwrap_or(u32::MAX);
            spans.push((*start, *end, id));
        }
        let read_back = |key: &str| {
            let values = values_of(text, &spans)?;
            let bound = match_slotted(key, text)?;
            let same = bound.len() == values.len()
                && values
                    .iter()
                    .all(|(slot, v)| bound.get(slot).is_some_and(|b| tokens(b) == tokens(v)));
            (same && literal_count(key) > 0).then_some(())
        };
        match slotted_key(text, &spans) {
            Some(key) if !spans.is_empty() && read_back(&key).is_some() => (key, spans),
            _ => (intent_key(text), Vec::new()),
        }
    }
}

/// The pieces of `text` the spans cut out, by slot.
fn values_of(text: &str, spans: &[(usize, usize, u32)]) -> Option<Bindings> {
    spans
        .iter()
        .map(|(s, e, slot)| Some((*slot, text.get(*s..*e)?.to_owned())))
        .collect()
}

impl Taken {
    fn element(&self) -> Option<&Element> {
        self.look.screen.get(self.target?)
    }

    /// Whether the step acted on what a web page shows, not on the browser around it.
    fn is_in_the_page(&self) -> bool {
        match self.element() {
            Some(e) => self.look.part_of(e) != Part::App,
            None => matches!(
                self.action,
                Action::Scroll { .. } | Action::Swipe { .. } | Action::Type { .. }
            ),
        }
    }

    fn risk(&self) -> RiskCategory {
        classify(&self.action, &self.look.screen, None)
    }
}

/// One step of a run, with what is known of the whole request.
struct Plan<'a> {
    recorder: &'a Recorder,
    key: &'a str,
    own: &'a Own,
    spans: &'a [(usize, usize, u32)],
    /// The steps before this one, as they are stored.
    before: &'a [FlowStep],
    at: usize,
}

impl Plan<'_> {
    /// The step as it is stored, or why it is not repeated without the model.
    fn learn(&self, step: &Taken, typed: Option<&Typed>) -> Result<FlowStep, Why> {
        let action = self.action(step, typed)?;
        let target = step.element();
        let request = &self.recorder.request;
        let after = self.recorder.look_after(self.at);
        let is_owners = |text: &str| {
            let words = tokens(text);
            words.iter().any(|w| names_controls(w)) && request.knows_all(&words)
        };
        let is_owners_word = |word: &str| request.knows_all(&[word.to_owned()]);
        let named = target.map_or(Named::No, |e| match named(e, is_owners) {
            Named::No if is_only_one_called_so(&step.look, e, self.own) => Named::Head,
            named => named,
        });
        if let Some(e) = target {
            self.is_one_choice(step, e, named)?;
        }
        let mark = target.map(|e| Mark::of(&step.look, after, e, self.own, named));
        if !mark.as_ref().is_some_and(Mark::starts_from_what_is_shown) {
            self.is_no_counting(step, after)?;
        }
        let risk = step.risk();
        let strict = matches!(step.action, Action::Type { .. }) || risk != RiskCategory::None;
        let reading = if named == Named::No {
            Reading::OnOther
        } else {
            Reading::OnNamed
        };
        let in_the_browsers_field = target.is_some_and(|e| step.look.is_the_browsers_field(e));
        let mut page = if in_the_browsers_field {
            Sight::of_the_browser(&step.look, self.own, strict, reading)
        } else {
            Sight::of(&step.look, self.own, strict, reading)
        };
        if strict && action.acts_on_screen() && !page.tells_the_page(&step.look, self.own) {
            return Err(Why::NoPage);
        }
        let on_this_site = !in_the_browsers_field
            && action.acts_on_screen()
            && (step.is_in_the_page() || self.recorder.opened_the_site_of(&step.look, self.at));
        if on_this_site && !page.keep_site(&step.look) {
            return Err(Why::NoPage);
        }
        if matches!(
            risk,
            RiskCategory::Purchase | RiskCategory::Payment | RiskCategory::Delete
        ) && !self.asked_for_is_shown()
        {
            return Err(Why::NotShown);
        }
        let goes_by_head = mark.as_ref().is_some_and(Mark::goes_by_head);
        let mut learned = FlowStep {
            fingerprint: target.map(|e| e.fingerprint),
            role: target.map(|e| e.role.clone()),
            called: target
                .map(|e| called(e, goes_by_head, self.own, is_owners_word))
                .unwrap_or_default(),
            starts_here: !self.before.is_empty()
                && !self.is_written_on(&step.look)
                && self
                    .recorder
                    .only_led_to(self.before, &step.look, self.own, self.key),
            screen_hash_before: screen_signature(&step.look.screen),
            place: step.place.as_deref().map(place_hash),
            seen: Some(Seen { page, mark }),
            ..FlowStep::new(step.look.screen.app_bundle_id.clone(), action)
        };
        // What stands in the fields goes with a step that sends them. (To press a field only
        // puts the cursor there.)
        let is_field = target.is_some_and(|e| e.role.is_text_input());
        let sends = match &step.action {
            Action::Type { submit, .. } => *submit,
            Action::Tap { .. } | Action::LongPress { .. } => {
                !is_field && self.recorder.did_something(self.at, &learned, self.key)
            }
            _ => false,
        };
        if sends {
            // What the run added to a text goes out with that text, which is another one next
            // time. Where nothing goes out (a note that gets longer) it may be.
            let written: Vec<&str> = self
                .written()
                .into_iter()
                .filter(|(_, was_empty)| *was_empty || risk == RiskCategory::None)
                .map(|(name, _)| name)
                .collect();
            let page = learned.seen.as_mut().map(|s| &mut s.page);
            if !page.is_some_and(|p| p.keep_fields(&step.look, self.own, &written)) {
                return Err(Why::Filled);
            }
        }
        // The first step is taken on the page the app was left on. Pages before it say
        // nothing about that one, so it has to be told by itself what is meant here.
        // (Not for the browser's own field, which is the same on every page.)
        let first =
            !in_the_browsers_field && self.before.iter().all(|s| !s.action.acts_on_screen());
        let told = |e| says_what_is_meant(&step.look, e, self.own);
        if first
            && self.recorder.did_something(self.at, &learned, self.key)
            && !Sight::can_only_be_this(&step.look, self.own, &[])
            && !target.is_some_and(told)
        {
            let kept = learned
                .seen
                .as_mut()
                .is_some_and(|s| s.page.keep_texts(&step.look, self.own));
            if !kept {
                return Err(Why::NoPage);
            }
        }
        Ok(learned)
    }

    fn action(&self, step: &Taken, typed: Option<&Typed>) -> Result<FlowAction, Why> {
        let request = &self.recorder.request;
        Ok(match &step.action {
            Action::Tap { .. } => FlowAction::Tap,
            Action::LongPress { duration_ms, .. } => FlowAction::LongPress {
                duration_ms: *duration_ms,
            },
            Action::Clear { .. } => FlowAction::Clear,
            Action::Scroll { direction, .. } => FlowAction::Scroll {
                direction: *direction,
            },
            Action::Swipe { direction, .. } => FlowAction::Swipe {
                direction: *direction,
            },
            Action::PressHome => FlowAction::PressHome,
            Action::OpenApp { app } => FlowAction::OpenApp { app: app.clone() },
            Action::OpenUrl { url } => {
                let owner: Vec<&str> = request.owner_texts().collect();
                if !owner_gave_url(url, &owner) && !is_only_a_site(url) {
                    return Err(Why::Address);
                }
                FlowAction::OpenUrl { url: url.clone() }
            }
            Action::Wait { ms } => FlowAction::Wait { ms: *ms },
            Action::Type { text, submit, .. } => {
                let text = match typed {
                    Some(Typed::Profile(key)) => FlowText::Profile { key: key.clone() },
                    _ if self.recorder.private_field(step) => return Err(Why::SecureField),
                    _ if holds_value(text, &self.recorder.sensitive_values) || is_private(text) => {
                        return Err(Why::SensitiveValue)
                    }
                    Some(Typed::Owners(place)) => {
                        let slot = place.and_then(|(start, end)| {
                            self.spans
                                .iter()
                                .find(|(s, e, _)| *s == start && *e == end)
                                .map(|(_, _, slot)| *slot)
                        });
                        match slot {
                            Some(slot) => FlowText::Slot { slot },
                            None => FlowText::Literal { text: text.clone() },
                        }
                    }
                    // White space ("a new line first") says nothing the model made up.
                    _ if text.trim().is_empty() => FlowText::Literal { text: text.clone() },
                    _ => return Err(Why::Written),
                };
                FlowAction::Type {
                    text,
                    submit: *submit,
                }
            }
            Action::TapPoint { .. }
            | Action::CallTool { .. }
            | Action::AskUser { .. }
            | Action::Look
            | Action::Done { .. }
            | Action::Fail { .. } => return Err(Why::Failed),
        })
    }

    /// Whether the control can be told again from what is on the screen.
    fn is_one_choice(&self, step: &Taken, e: &Element, named: Named) -> Result<(), Why> {
        if step.look.is_twin(e) {
            return Err(Why::Twin);
        }
        let texts = texts_of(&step.look, e);
        // "The latest", "tomorrow", "the next one": what they stand for is another control
        // tomorrow, unless the control itself is called so.
        let moving = moving(self.key, &self.recorder.request);
        if !moving.is_empty() {
            let said_so = matches!(e.role, Role::Button | Role::Tab | Role::Switch)
                && tokens(&texts[0]).iter().any(|w| moving.contains(w));
            if !said_so {
                return Err(Why::Moving);
            }
        }
        if named != Named::No || e.role.is_text_input() {
            return Ok(());
        }
        // Without a name only the place in the tree is left.
        if texts[0].trim().is_empty() {
            return Err(Why::Unnamed);
        }
        // A number the owner did not say ("Wednesday, December 23") was chosen among others
        // like it for a reason that is not written anywhere.
        if is_no_choice(&step.look, e) {
            return Ok(());
        }
        let own_numbers: BTreeSet<String> = self
            .recorder
            .request
            .owner_texts()
            .flat_map(tokens)
            .flat_map(|w| numbers(&w))
            .collect();
        let foreign = texts
            .iter()
            .flat_map(|t| tokens(t))
            .filter(|w| has_number(w))
            .any(|w| numbers(&w).iter().any(|n| !own_numbers.contains(n)));
        if foreign {
            return Err(Why::Unnamed);
        }
        Ok(())
    }

    /// Whether the step means the same from any start: not one of several presses of the same
    /// control on one page, and not a press that happened to reach a number of the request.
    /// (Where the value it starts from stands beside the control, that is compared instead.)
    fn is_no_counting(&self, step: &Taken, after: Option<&Look>) -> Result<(), Why> {
        let presses = matches!(step.action, Action::Tap { .. } | Action::LongPress { .. });
        let drags = matches!(step.action, Action::Swipe { .. } | Action::Scroll { .. });
        if !presses && !drags {
            return Ok(());
        }
        let adjusts = step
            .element()
            .is_some_and(|e| matches!(e.role, Role::Slider | Role::Picker));
        if drags && adjusts {
            return Err(Why::Counted);
        }
        let next = self
            .recorder
            .steps
            .iter()
            .skip(self.at + 1)
            .find(|s| !matches!(s.action, Action::Wait { .. }));
        let again = presses
            && next.is_some_and(|n| {
                n.action.name() == step.action.name()
                    && n.element().map(|e| e.fingerprint) == step.element().map(|e| e.fingerprint)
                    && !step.look.left_for(&n.look)
            });
        let reached = presses
            && after.is_some_and(|a| {
                !step.look.left_for(a) && number_appeared(&step.look, a, self.own)
            });
        if again || reached {
            return Err(Why::Counted);
        }
        Ok(())
    }

    /// The fields steps before this one wrote in, by name, and whether they were empty.
    fn written(&self) -> BTreeMap<&str, bool> {
        let before = self.recorder.steps.iter().take(self.at);
        before
            .filter(|s| matches!(s.action, Action::Type { .. }))
            .filter_map(Taken::element)
            .map(|e| (name_of(e), is_empty_field(e)))
            .collect()
    }

    /// Whether `look` has a field that holds what steps before this one wrote in it.
    fn is_written_on(&self, look: &Look) -> bool {
        let written = self.written();
        let mut elements = look.screen.elements.iter();
        elements.any(|e| {
            e.role.is_text_input() && !is_empty_field(e) && written.contains_key(name_of(e))
        })
    }

    /// Whether every word and number of the request was seen on the way so far.
    /// What cannot be taken back is not repeated on a page that may show another thing.
    fn asked_for_is_shown(&self) -> bool {
        let seen: BTreeSet<u16> = self
            .recorder
            .steps
            .iter()
            .take(self.at + 1)
            .flat_map(|s| Sight::said_on(&s.look, self.own))
            .collect();
        self.own.places().all(|w| seen.contains(&w))
    }
}

/// Whether an address is only a site's start page: scheme and host, nothing the model chose
/// behind them.
pub(crate) fn is_only_a_site(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, rest)| {
        matches!(scheme.to_lowercase().as_str(), "https" | "http")
            && !rest.trim_end_matches('/').contains(['/', '?', '#', '@'])
    })
}
