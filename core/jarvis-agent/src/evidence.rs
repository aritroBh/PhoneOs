//! What a run can show for itself: whether a `done` is taken as a success, and which steps
//! may have happened without anybody knowing.
//!
//! # What became of a command
//!
//! Every command the session sends is in one of four states. The runner's answer says which
//! (`jarvis_proto::RunnerResult`), and each may lead to certain things only:
//!
//! | State | How the session knows | What it leads to |
//! |---|---|---|
//! | **sent** | it left ([`crate::act::TypedState::emit`]), no answer yet | one of the other three; a lock, `Cancel` or the end of the time budget; nothing else is sent meanwhile |
//! | **carried out** | the runner answered `ok` | the look after it decides: a visible change is a success, none (after one settle wait) a failed step until a later look shows one (below); typed or deleted text is read back from the field |
//! | **refused** | the runner says it did nothing: the phone is locked, another app is in front, a notification stays over it, there is no keyboard, it could not be reached | the step is given back (locked, other app) or failed with the reason; it may be chosen again |
//! | **unknown** | `RunnerFailure::Unanswered`: no answer in time, a connection lost after sending (a tool: `ToolResult::unanswered`); or the phone locked while it ran | nothing more of the step is sent; the look after it decides (below) |
//!
//! After an **unknown** result the session looks first, exactly as after a command that was
//! carried out. Text that was typed or deleted is read back, so it is known again. For
//! everything else a visible change is told as "seems to have happened" and no change as
//! "may or may not have happened"; neither teaches a routine. While no screen shows a change,
//! `done` is not a success ([`Doubt::Unknown`]). The core never sends such a step again by itself, and when
//! the model chooses it again ([`Evidence::tried_before`]) a step that matters (one of a
//! risk category, a tool call, text typed into a field that does not show it) is asked
//! first, with a line saying that it may already have happened.
//!
//! # A step whose effect shows late
//!
//! An app that waits for its server may show nothing for seconds, not even that it waits. So a
//! step that was **carried out** and showed nothing is told as failed and counted as one, but
//! both only as long as the screen is the one from before it. When a later look shows another
//! screen, the doubt and the counted failure are taken back and the model is told
//! ([`Evidence::seen`]). Until then the same step is not simply done again: the session looks
//! first, however new the screen in hand is; one of a risk category is asked in any case, and
//! the question says that it may already have happened.
//!
//! # What makes a `done` a success
//!
//! The session does not judge whether the model's words are true. It only refuses to call it
//! a success while something speaks against it and no step since has shown anything
//! ([`Evidence::doubt`]):
//!
//! - the owner declined something, and nothing since weighs as much ([`Weight`]): a declined
//!   deed (a purchase, a message) needs another deed, a declined place (an app, a site) only
//!   another place where something was read. Home alone is neither;
//! - the last step failed, or its result is not known, and nothing **worked** since;
//! - the last step was a deed that was given back (**refused**: the phone locked first), and
//!   nothing worked since and no other screen was seen;
//!
//!   (Of a step that was not sent because the screen had moved on, only one that may have
//!   changed something counts. One that only leads somewhere could have brought nothing but
//!   another screen, and the model is shown the one that is there: `crate::session`,
//!   `left_out.rs`.)
//! - a step that need not change anything (a wait, opening the app in front, Home on the
//!   Home Screen, clearing an empty field) shows nothing ([`Weight::Nothing`]), whatever
//!   the runner answered.

use std::sync::Arc;

use jarvis_observe::diff;
use jarvis_proto::{Action, CompactScreen, RiskCategory};
use jarvis_safety::{is_launcher, InputKind};

use crate::commands::holds_text;
use crate::typing::{check_typed, TypedVerdict};

/// How much a step that went well can show, least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Weight {
    /// Nothing had to change, so nothing is shown.
    Nothing,
    /// The phone answers: Home.
    Moved,
    /// Something new can be read: another app, more of a list, what a tool returned.
    Reached,
    /// Something was done: a tap, a press, typing, a link, a tool with a declared risk.
    Did,
}

/// How much `action`, chosen on `before`, can show once it went well. `expect_change`: it
/// had to change the screen (`crate::commands::should_change`). `tool_risk`: the declared
/// risk of the tool a `call_tool` names. A tool without one may only have looked something
/// up, and nothing says whether it did more, so it counts as reading.
pub(crate) fn weight(
    action: &Action,
    before: &CompactScreen,
    expect_change: bool,
    tool_risk: RiskCategory,
) -> Weight {
    match action {
        Action::CallTool { .. } if tool_risk == RiskCategory::None => Weight::Reached,
        Action::CallTool { .. } => Weight::Did,
        _ if !expect_change => Weight::Nothing,
        Action::PressHome => Weight::Moved,
        Action::OpenApp { .. } => Weight::Reached,
        // A tap on the Home Screen or in Spotlight opens an app, as `open_app` does.
        Action::Tap { .. } if is_launcher(&before.app_bundle_id) => Weight::Reached,
        _ => match InputKind::of(action, before) {
            InputKind::Observe | InputKind::Scroll => Weight::Reached,
            InputKind::Full => Weight::Did,
        },
    }
}

/// Why nobody knows what became of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Silence {
    /// The runner did not answer the command.
    Runner,
    /// The tool did not answer the call.
    Tool,
    /// The phone locked while it ran, or before its result could be seen.
    Lock,
    /// It was carried out, and no look shows anything different: it did nothing, or the app
    /// needs longer than Jarvis looked.
    Unseen,
}

impl Silence {
    /// Why a replay ends at such a step.
    pub(crate) fn ends_replay(self) -> &'static str {
        match self {
            Silence::Runner => "the phone did not answer during a saved step",
            Silence::Tool => "a tool did not answer during a saved step",
            Silence::Lock => "the phone locked during a saved step",
            Silence::Unseen => "a saved step did not work",
        }
    }

    /// Why a `done` is not confirmed while no screen shows what became of `step`.
    fn doubt(self, step: &str) -> String {
        match self {
            Silence::Runner => format!(
                "the phone did not answer the last step ({step}), and nothing since shows that it worked"
            ),
            Silence::Tool => {
                format!("no answer came to the last step ({step}), so it may or may not have happened")
            }
            Silence::Lock => format!(
                "the phone locked during the last step ({step}), and nothing since shows that it worked"
            ),
            // (Told as a failure instead: `Evidence::unseen`.)
            Silence::Unseen => format!("the last step ({step}) changed nothing on the screen"),
        }
    }
}

/// A step of this task that was sent and whose result was never known.
#[derive(Clone, PartialEq)]
pub(crate) struct Tried {
    /// What was done to which control (`None`: nothing to recognise it by).
    pub key: Option<String>,
    /// Its risk category.
    pub risk: RiskCategory,
    /// The app it was done in (for a tool: the tool, [`Tried::tool`]).
    pub app: String,
}

impl Tried {
    /// What `app` holds for a call of the tool `name`.
    pub(crate) fn tool(name: &str) -> String {
        format!("tool {name}")
    }

    /// Whether this was a tool call. (No bundle id holds a space.)
    fn is_call(&self) -> bool {
        self.app.starts_with("tool ")
    }
}

/// Why a `done` is not taken as a success (each with what happened, prompt-safe).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Doubt {
    /// The owner declined this, and nothing since weighs as much.
    Declined(String),
    /// The last step failed like this, and nothing worked since.
    Failed(String),
    /// Nobody knows whether the last step happened, and no screen since shows anything (a
    /// clause that says so and names the step).
    Unknown(String),
}

/// What is not known since the screen last changed. All of it was done on the same screen:
/// when another one is seen, any of it may be what changed it.
#[derive(Clone)]
struct Open {
    /// What speaks against a `done`: the last step of them. `None`: nothing does (a list that
    /// did not move, which is what its end looks like).
    doubt: Option<Doubt>,
    /// The last step that was told as one that changed nothing, as described to the model.
    told: Option<String>,
    /// How these steps are recognised.
    steps: Vec<Tried>,
    /// The screen before the last of them.
    before: Before,
    /// Steps in a row that changed nothing: each counts as a failure as long as this is open.
    failures: u32,
}

/// The screen a step was done on, to see later whether it changed anything.
#[derive(Clone)]
pub(crate) struct Before {
    /// The screen it was chosen on; for Return the one with the text in its field.
    pub screen: Arc<CompactScreen>,
    /// The field a text was to be sent from: as long as the text is in it, only something
    /// else on the screen (more than the keyboard going away) says that it was sent.
    pub holds: Option<u64>,
    /// What that field is to hold after the step, of a typing or a deletion (`""`).
    pub becomes: Option<String>,
    /// The step was Home.
    pub goes_home: bool,
}

impl Before {
    /// A step that was chosen on `screen` and is not a Return.
    pub(crate) fn of(screen: Arc<CompactScreen>) -> Self {
        Self {
            screen,
            holds: None,
            becomes: None,
            goes_home: false,
        }
    }

    /// Whether the text of the step is only half there, or half gone: a command that was not
    /// answered may be carried out in part, and later.
    fn is_half_done(&self, now: &CompactScreen) -> bool {
        let field = |s: &CompactScreen| s.find_by_fingerprint(self.holds?).cloned();
        let (Some(text), Some(is)) = (self.becomes.as_deref(), field(now)) else {
            return false;
        };
        if text.is_empty() {
            return holds_text(&is);
        }
        let had = field(&self.screen).and_then(|e| e.value);
        let shows = check_typed(
            text,
            had.as_deref(),
            is.value.as_deref(),
            is.placeholder.as_deref(),
        );
        matches!(shows, TypedVerdict::Mismatch { .. })
    }

    /// Whether the Home Screen in front has nothing to do with the step: from an app only Home
    /// leads there. The owner left the app, or it crashed.
    pub(crate) fn app_was_left(&self) -> bool {
        !self.goes_home && !is_launcher(&self.screen.app_bundle_id)
    }

    /// Whether `now` shows that something has changed since. `home`: it is the Home Screen.
    fn differs(&self, now: &CompactScreen, home: bool) -> bool {
        if (home && self.app_was_left()) || self.is_half_done(now) {
            return false;
        }
        let was = |field| self.screen.find_by_fingerprint(field)?.value.as_deref();
        let is = |field| now.find_by_fingerprint(field)?.value.as_deref();
        match self.holds {
            Some(field) if was(field) == is(field) => {
                changed_beside(&self.screen, now, Some(field))
            }
            _ => diff(&self.screen, now).changed,
        }
    }
}

/// The run's evidence (see the module docs). No `Debug`: the texts quote screen labels.
#[derive(Clone, Default)]
pub(crate) struct Evidence {
    /// What the owner declined, and the least that can make up for it.
    declined: Option<(String, Weight)>,
    failed: Option<String>,
    open: Option<Open>,
    tried: Vec<(Tried, Silence)>,
    /// The screen a question was asked on that the owner has just answered.
    answered: Option<Arc<CompactScreen>>,
}

impl Evidence {
    /// The owner declined `what`, a step that could have shown this much (a declined app or
    /// site: [`Weight::Reached`]); nothing less makes up for it, and Home never does.
    pub(crate) fn declined(&mut self, what: String, weight: Weight) {
        self.declined = Some((what, weight.max(Weight::Reached)));
    }

    /// The owner declined to have `what` done a second time, after a first time that nobody
    /// knows the result of. That denies nothing; whether the first time worked has to show on
    /// a screen after this one.
    pub(crate) fn declined_again(&mut self, what: &str, on: Arc<CompactScreen>) {
        let doubt = format!(
            "the owner declined a second try of the last step ({what}), and nothing since shows that the first one worked"
        );
        self.opened(Some(Doubt::Unknown(doubt)), None, Before::of(on), 0);
    }

    /// A step failed: `what` it was and how, and how to recognise it.
    ///
    /// A second try of a step that was done on the screen in front, without any effect so far,
    /// says nothing new: whether the first one worked is still what is not known, and a later
    /// look may show that it did.
    pub(crate) fn failed(&mut self, what: String, step: &Tried) {
        if !self.may_show_late(step) {
            self.failed = Some(what);
        }
    }

    /// A step was sent and what became of it is not known (`why`): `what` it was, the screen
    /// it was chosen on, and how to recognise it.
    pub(crate) fn unknown(&mut self, what: &str, why: Silence, before: Before, step: Tried) {
        // From here on this is the last step: whether one before it failed is history.
        self.failed = None;
        self.opened(Some(Doubt::Unknown(why.doubt(what))), None, before, 0);
        self.remember(step, why);
    }

    /// A step was carried out and has changed nothing so far: `what` it was and how that is
    /// told, the screen `before` it, and how to recognise it. It is a failure, also among those
    /// in a row ([`Self::failures`]), until a later look shows another screen.
    pub(crate) fn unseen(&mut self, what: &str, result: &str, before: Before, step: Tried) {
        self.failed = None;
        let doubt = Doubt::Failed(format!("{what} -> {result}"));
        self.opened(Some(doubt), Some(what.to_owned()), before, 1);
        self.remember(step, Silence::Unseen);
    }

    /// A step that would have done something was given back before it did it (the phone locked
    /// first, another app came to the front): `what` it was, how that is told, and the screen
    /// `before` it. The task is as far as it was, so this speaks against a `done` until
    /// something worked or another screen is seen (the owner did it themselves). It is no
    /// failure in a row, and nothing to ask about when the step is chosen again.
    pub(crate) fn not_done(&mut self, what: &str, result: &str, before: Before) {
        self.failed = None;
        let doubt = Doubt::Failed(format!("{what} -> {result}"));
        self.opened(Some(doubt), None, before, 0);
    }

    /// A list did not move when it was scrolled. That is what its end looks like, so it speaks
    /// against nothing; it counts as a failure in a row like any step that changed nothing.
    pub(crate) fn at_its_end(&mut self, before: Before) {
        let open = self.open.as_ref();
        let doubt = open.and_then(|o| o.doubt.clone());
        let told = open.and_then(|o| o.told.clone());
        self.opened(doubt, told, before, 1);
    }

    /// One more thing is not known; those before it still are not either.
    fn opened(
        &mut self,
        doubt: Option<Doubt>,
        told: Option<String>,
        before: Before,
        failures: u32,
    ) {
        let so_far = self.open.take();
        self.open = Some(Open {
            doubt,
            told,
            before,
            failures: failures.saturating_add(so_far.as_ref().map_or(0, |o| o.failures)),
            steps: so_far.map_or_else(Vec::new, |o| o.steps),
        });
    }

    /// Steps in a row that changed nothing so far, to be added to the failures the budget has
    /// counted.
    pub(crate) fn failures(&self) -> u32 {
        self.open.as_ref().map_or(0, |o| o.failures)
    }

    /// Something ended the row of failures without showing that these steps worked (the owner
    /// answered, a step was done in part).
    pub(crate) fn row_ended(&mut self) {
        if let Some(open) = &mut self.open {
            open.failures = 0;
        }
    }

    /// Whether a step like this one was done on the screen in front and nobody saw what came of
    /// it: a new look may show it.
    pub(crate) fn may_show_late(&self, step: &Tried) -> bool {
        let open = self.open.as_ref();
        open.is_some_and(|o| o.steps.iter().any(|t| same_step(t, step)))
    }

    /// Whether `screen` shows it: it is another one than before a step like this one, and what
    /// changed it is most likely that step. (`home`: see [`Before::differs`].)
    pub(crate) fn came_late(&self, step: &Tried, screen: &CompactScreen, home: bool) -> bool {
        let differs = |o: &Open| o.before.differs(screen, home);
        self.may_show_late(step) && self.open.as_ref().is_some_and(differs)
    }

    /// A step was sent that nobody can check (typing into a field that does not show its
    /// text): it speaks against nothing, but it is not sent again blindly.
    pub(crate) fn tried_unseen(&mut self, step: Tried) {
        self.remember(step, Silence::Unseen);
    }

    fn remember(&mut self, step: Tried, why: Silence) {
        if let Some(open) = &mut self.open {
            open.steps.push(step.clone());
        }
        self.tried.retain(|(t, _)| *t != step);
        self.tried.push((step, why));
    }

    /// `what` was typed, and nobody can see whether it is there: the field does not show it,
    /// and nothing else is different `on` the screen. That is no evidence until another screen
    /// comes.
    pub(crate) fn unchecked(&mut self, what: &str, on: Arc<CompactScreen>) {
        let doubt = format!(
            "the text of the last step ({what}) could not be checked, because the field does not show it"
        );
        self.failed = None;
        self.opened(Some(Doubt::Unknown(doubt)), None, Before::of(on), 0);
    }

    /// A step went well and shows this much.
    pub(crate) fn worked(&mut self, weight: Weight) {
        if weight == Weight::Nothing {
            return;
        }
        self.failed = None;
        self.open = None;
        if self
            .declined
            .as_ref()
            .is_some_and(|(_, need)| weight >= *need)
        {
            self.declined = None;
        }
    }

    /// The owner answered a question that was asked on the screen `on`.
    pub(crate) fn answered(&mut self, on: Arc<CompactScreen>) {
        self.answered = Some(on);
    }

    /// A screen the next decision is made on. When the owner has just answered a question
    /// and the screen is another one, they did something themselves (signed in, typed what
    /// Jarvis never types), so a step that failed before it is history. When it is not the
    /// screen a step of unknown result was chosen on, the phone moved on since, and the
    /// model sees where to. When it had been told that the step changed nothing, that is not
    /// true any more: the step, to tell it so. (`home`: see [`Before::differs`].)
    pub(crate) fn seen(&mut self, screen: &CompactScreen, home: bool) -> Option<String> {
        if let Some(on) = self.answered.take() {
            if diff(&on, screen).changed {
                self.worked(Weight::Moved);
            }
        }
        if !self.open.as_ref()?.before.differs(screen, home) {
            return None;
        }
        self.open.take()?.told
    }

    /// What speaks against taking a `done` as a success now.
    pub(crate) fn doubt(&self) -> Option<Doubt> {
        if let Some((what, _)) = &self.declined {
            return Some(Doubt::Declined(what.clone()));
        }
        if let Some(doubt) = self.open.as_ref().and_then(|o| o.doubt.clone()) {
            return Some(doubt);
        }
        self.failed.clone().map(Doubt::Failed)
    }

    /// Whether any step of this task was sent without a result.
    pub(crate) fn any_tried(&self) -> bool {
        !self.tried.is_empty()
    }

    /// Whether a step like this one was already sent in this task without its result ever
    /// being known, and why it is not: the same step (by its key), or one of the same risk
    /// category in the same app (Return pressed without an answer, then the Send button). Of
    /// one that was carried out and showed nothing only the same step counts: in a form half
    /// the controls are of one category, and a dead one says nothing about the others.
    pub(crate) fn tried_before(&self, step: &Tried) -> Option<Silence> {
        let like = |(t, why): &&(Tried, Silence)| match why {
            Silence::Unseen => same_key(t, step),
            Silence::Runner | Silence::Tool | Silence::Lock => same_step(t, step),
        };
        // Of several, one that nobody knows to have been carried out.
        let mut found: Vec<Silence> = self.tried.iter().filter(like).map(|(_, w)| *w).collect();
        found.sort_by_key(|why| *why == Silence::Unseen);
        found.first().copied()
    }

    /// `step` is sent again: with the owner's yes, or after a screen that shows it did not
    /// happen. What is known about it starts anew. A tool call with other arguments is
    /// another call: a second event deleted says nothing about the first.
    pub(crate) fn sent_again(&mut self, step: &Tried) {
        self.tried.retain(|(t, why)| match why {
            Silence::Unseen => !same_key(t, step),
            Silence::Runner | Silence::Tool | Silence::Lock if step.is_call() => !same_key(t, step),
            Silence::Runner | Silence::Tool | Silence::Lock => !same_step(t, step),
        });
    }
}

fn same_key(a: &Tried, b: &Tried) -> bool {
    a.key.is_some() && a.key == b.key
}

/// Whether anything but the input `field` (and the keyboard, which takes elements off the
/// screen when it comes up) is different on `after`.
pub(crate) fn changed_beside(
    before: &CompactScreen,
    after: &CompactScreen,
    field: Option<u64>,
) -> bool {
    let rest = |s: &CompactScreen| {
        let mut s = s.clone();
        s.elements.retain(|e| Some(e.fingerprint) != field);
        s.keyboard_visible = false;
        s
    };
    let (was, is) = (rest(before), rest(after));
    let d = diff(&was, &is);
    let altered = was.elements.iter().any(|e| {
        is.find_by_fingerprint(e.fingerprint).is_some_and(|now| {
            now.value != e.value || now.enabled != e.enabled || now.selected != e.selected
        })
    });
    let (came, went) = (!d.appeared.is_empty(), !d.disappeared.is_empty());
    d.app_changed
        || altered
        || match (before.keyboard_visible, after.keyboard_visible) {
            (false, true) => came,
            (true, false) => went,
            _ => came || went,
        }
}

fn same_step(a: &Tried, b: &Tried) -> bool {
    same_key(a, b)
        || (a.risk != RiskCategory::None
            && a.risk == b.risk
            && a.app.trim().eq_ignore_ascii_case(b.app.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_observe::compact;
    use jarvis_proto::fixtures::{node, rect, screen, IPHONE_SIZE};
    use jarvis_proto::{Role, UiNode};

    fn page(app: &str, label: &str) -> CompactScreen {
        compact(&screen(
            app,
            "App",
            UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(vec![node(
                Role::Button,
                label,
                rect(16.0, 300.0, 200.0, 44.0),
            )]),
            false,
        ))
    }

    fn send(app: &str) -> Tried {
        Tried {
            key: Some("tap#1".into()),
            risk: RiskCategory::SendMessage,
            app: app.into(),
        }
    }

    /// A step that is none of the others.
    fn other() -> Tried {
        Tried {
            key: Some("type#9".into()),
            risk: RiskCategory::None,
            app: "a.b".into(),
        }
    }

    #[test]
    fn a_step_that_changes_nothing_shows_nothing() {
        let mut e = Evidence::default();
        e.declined("Buy".into(), Weight::Did);
        e.failed("tap -> failed".into(), &other());
        for weight in [Weight::Nothing, Weight::Moved, Weight::Reached] {
            // Moving about shows that the phone answers, not that something was done.
            e.worked(weight);
            assert_eq!(e.doubt(), Some(Doubt::Declined("Buy".into())));
        }
        e.worked(Weight::Did);
        assert_eq!(e.doubt(), None);
        // A declined app: another one will do, going home will not.
        e.declined("Mail".into(), Weight::Nothing);
        e.worked(Weight::Moved);
        assert_eq!(e.doubt(), Some(Doubt::Declined("Mail".into())));
        e.worked(Weight::Reached);
        assert_eq!(e.doubt(), None);
        e.failed("tap -> failed".into(), &other());
        e.worked(Weight::Moved);
        assert_eq!(e.doubt(), None);
    }

    /// A step failed, a later one got no answer, and then the phone shows what came of it.
    #[test]
    fn an_older_failure_does_not_outlive_a_step_that_worked_after_all() {
        let mut e = Evidence::default();
        let before = Arc::new(page("a.b", "Send"));
        e.failed("type -> failed".into(), &other());
        e.unknown(
            "tap Send",
            Silence::Runner,
            Before::of(before.clone()),
            send("a.b"),
        );
        assert!(matches!(e.doubt(), Some(Doubt::Unknown(_))));
        e.seen(&page("a.b", "Sent"), false);
        assert_eq!(e.doubt(), None);
        // One that fails after it still counts.
        e.unknown("tap Send", Silence::Runner, Before::of(before), send("a.b"));
        e.failed("tap -> failed".into(), &other());
        e.seen(&page("a.b", "Sent"), false);
        assert_eq!(e.doubt(), Some(Doubt::Failed("tap -> failed".into())));
    }

    /// The second try of a step whose effect may still come was refused, and then the effect of
    /// the first one shows.
    #[test]
    fn a_second_try_that_did_nothing_is_no_failure_of_its_own() {
        let mut e = Evidence::default();
        let before = Before::of(Arc::new(page("a.b", "Send")));
        e.unknown("tap Send", Silence::Runner, before, send("a.b"));
        e.failed("tap Send -> failed".into(), &send("a.b"));
        assert!(matches!(e.doubt(), Some(Doubt::Unknown(_))));
        e.seen(&page("a.b", "Sent"), false);
        assert_eq!(e.doubt(), None);
    }

    #[test]
    fn an_unknown_step_stays_open_until_a_screen_shows_a_change() {
        let mut e = Evidence::default();
        let before = Arc::new(page("a.b", "Send"));
        e.unknown(
            "tap Send",
            Silence::Runner,
            Before::of(before.clone()),
            send("a.b"),
        );
        e.seen(&before, false);
        assert_eq!(
            e.doubt(),
            Some(Doubt::Unknown(Silence::Runner.doubt("tap Send")))
        );
        e.seen(&page("a.b", "Sent"), false);
        assert_eq!(e.doubt(), None);
        // What was tried is remembered: another way of sending in the same app is not blind.
        let other = Tried {
            key: Some("return#2".into()),
            ..send("A.B")
        };
        assert!(e.tried_before(&other).is_some());
        let elsewhere = Tried {
            key: Some("return#2".into()),
            ..send("c.d")
        };
        assert!(e.tried_before(&elsewhere).is_none());
        e.sent_again(&other);
        assert!(e.tried_before(&send("a.b")).is_none());
    }

    /// Steps that were carried out and changed nothing are failures as long as the screen is
    /// the one from before them, all of them together.
    #[test]
    fn steps_that_changed_nothing_are_failures_until_a_change_shows() {
        let still = || Before::of(Arc::new(page("a.b", "Next")));
        let mut e = Evidence::default();
        let failed = "failed: nothing changed on screen";
        e.unseen("tap Next", failed, still(), send("a.b"));
        e.unseen("tap Next", failed, still(), send("a.b"));
        let of_its_kind = |app: &str| Tried {
            key: Some("tap#2".into()),
            ..send(app)
        };
        assert!(e.may_show_late(&of_its_kind("a.b")) && !e.may_show_late(&of_its_kind("c.d")));
        assert!(!e.came_late(&send("a.b"), &page("a.b", "Next"), false));
        assert_eq!(e.seen(&page("a.b", "Next"), false), None);
        assert_eq!(e.failures(), 2);
        assert_eq!(
            e.doubt(),
            Some(Doubt::Failed(format!("tap Next -> {failed}")))
        );
        assert!(e.came_late(&send("a.b"), &page("a.b", "Page 2"), false));
        assert_eq!(
            e.seen(&page("a.b", "Page 2"), false),
            Some("tap Next".to_owned())
        );
        assert_eq!((e.failures(), e.doubt()), (0, None));
        // Told once.
        assert_eq!(e.seen(&page("a.b", "Page 3"), false), None);
        // The same step is remembered, not one of its kind on another control.
        assert_eq!(e.tried_before(&send("a.b")), Some(Silence::Unseen));
        assert_eq!(e.tried_before(&of_its_kind("a.b")), None);
        assert!(
            !e.may_show_late(&send("a.b")),
            "the screen has changed since"
        );
        // The end of a list is a failure in a row too, but nothing to doubt.
        e.at_its_end(still());
        assert_eq!((e.failures(), e.doubt()), (1, None));
        // A step that worked ends the row.
        e.worked(Weight::Reached);
        assert_eq!(e.failures(), 0);
    }

    /// Return: the keyboard going away is no sign that the text was sent, the text leaving its
    /// field is.
    #[test]
    fn a_text_still_in_its_field_was_not_sent() {
        let chat = |text: &str, others: &[&str], keyboard: bool| {
            let mut field = node(Role::TextField, "Message", rect(16.0, 700.0, 300.0, 40.0));
            field.value = Some(text.into());
            let mut kids = vec![field];
            for (i, label) in others.iter().enumerate() {
                let at = 200.0 + 60.0 * i as f64;
                kids.push(node(Role::StaticText, label, rect(16.0, at, 300.0, 40.0)));
            }
            let mut s = compact(&screen(
                "a.b",
                "App",
                UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(kids),
                false,
            ));
            s.keyboard_visible = keyboard;
            s
        };
        let typed = chat("Hi", &["Tom"], true);
        let field = typed.elements.iter().find(|e| e.label == "Message");
        let before = Before {
            holds: field.map(|e| e.fingerprint),
            becomes: None,
            goes_home: false,
            screen: Arc::new(typed.clone()),
        };
        assert!(!before.differs(&chat("Hi", &["Tom"], false), false));
        assert!(before.differs(&chat("", &["Tom"], true), false));
        assert!(before.differs(&chat("Hi", &["Tom", "Not delivered"], true), false));
    }

    #[test]
    fn harmless_steps_are_recognised_by_their_control_only() {
        let mut e = Evidence::default();
        let like = |key: &str| Tried {
            key: Some(key.into()),
            risk: RiskCategory::None,
            app: "a.b".into(),
        };
        e.unknown(
            "tap",
            Silence::Lock,
            Before::of(Arc::new(page("a.b", "Like"))),
            like("tap#1"),
        );
        assert!(e.tried_before(&like("tap#1")).is_some());
        assert!(e.tried_before(&like("tap#2")).is_none());
    }

    #[test]
    fn weights_of_steps() {
        const NO: RiskCategory = RiskCategory::None;
        let p = page("com.example.shop", "Buy");
        let home = page("com.apple.springboard", "Shop");
        let tap = Action::Tap { element: 1 };
        assert_eq!(weight(&tap, &p, true, NO), Weight::Did);
        assert_eq!(weight(&tap, &home, true, NO), Weight::Reached);
        assert_eq!(weight(&Action::PressHome, &p, true, NO), Weight::Moved);
        assert_eq!(
            weight(&Action::PressHome, &home, false, NO),
            Weight::Nothing
        );
        assert_eq!(
            weight(&Action::Wait { ms: 1_000 }, &p, false, NO),
            Weight::Nothing
        );
        let open = Action::OpenApp { app: "x.y".into() };
        assert_eq!(weight(&open, &p, true, NO), Weight::Reached);
        assert_eq!(weight(&open, &p, false, NO), Weight::Nothing);
        let down = Action::Scroll {
            direction: jarvis_proto::Direction::Down,
            element: None,
        };
        assert_eq!(weight(&down, &p, true, NO), Weight::Reached);
        let call = Action::CallTool {
            name: "clock".into(),
            args: serde_json::json!({}),
        };
        // Nothing says whether a tool without a declared risk did more than look something up.
        assert_eq!(weight(&call, &p, false, NO), Weight::Reached);
        assert_eq!(weight(&call, &p, false, RiskCategory::Delete), Weight::Did);
    }

    /// From an app only Home leads to the Home Screen.
    #[test]
    fn the_home_screen_is_a_sign_of_home_alone() {
        let home = page("com.apple.springboard", "Mail");
        let app = Arc::new(page("a.b", "Send"));
        let mut before = Before::of(app);
        assert!(!before.differs(&home, true));
        // An alert of the system is SpringBoard's too.
        assert!(before.differs(&home, false));
        before.goes_home = true;
        assert!(before.differs(&home, true));
        let before = Before::of(Arc::new(page("com.apple.springboard", "Maps")));
        assert!(before.differs(&home, true));
    }

    /// Half a text is no sign that it was typed, or deleted.
    #[test]
    fn half_a_text_is_no_effect() {
        let field = |value: &str| {
            let mut field = node(Role::TextField, "To", rect(16.0, 300.0, 200.0, 44.0));
            field.value = (!value.is_empty()).then(|| value.to_owned());
            // Whatever comes with a text is no sign either.
            let next = node(Role::Button, "Next", rect(16.0, 400.0, 200.0, 44.0));
            let mut rows = vec![field];
            rows.extend((!value.is_empty()).then_some(next));
            let app = UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(rows);
            compact(&screen("a.b", "App", app, false))
        };
        let differs = |had: &str, becomes: &str, now: &str| {
            let was = field(had);
            let before = Before {
                holds: was.elements.first().map(|e| e.fingerprint),
                becomes: Some(becomes.to_owned()),
                ..Before::of(Arc::new(was))
            };
            before.differs(&field(now), false)
        };
        for (had, becomes, half, whole) in [
            ("", "Anna Smith", "Anna", "Anna Smith"),
            ("Tom, ", "Anna", "Tom, An", "Tom, Anna"),
            ("Anna", "", "Ann", ""),
        ] {
            assert!(!differs(had, becomes, had), "{had} {becomes}");
            assert!(!differs(had, becomes, half), "{half}");
            assert!(differs(had, becomes, whole), "{whole}");
        }
    }
}
