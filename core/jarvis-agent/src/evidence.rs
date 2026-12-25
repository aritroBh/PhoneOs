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
//! | **carried out** | the runner answered `ok` | the look after it decides: a visible change is a success, none (after one settle wait) a failed step; typed or deleted text is read back from the field |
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
//! - a step that need not change anything (a wait, opening the app in front, Home on the
//!   Home Screen, clearing an empty field) shows nothing ([`Weight::Nothing`]), whatever
//!   the runner answered.

use std::sync::Arc;

use jarvis_observe::diff;
use jarvis_proto::{Action, CompactScreen, RiskCategory};
use jarvis_safety::{is_launcher, InputKind};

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
}

impl Silence {
    /// Why a replay ends at such a step.
    pub(crate) fn ends_replay(self) -> &'static str {
        match self {
            Silence::Runner => "the phone did not answer during a saved step",
            Silence::Tool => "a tool did not answer during a saved step",
            Silence::Lock => "the phone locked during a saved step",
        }
    }

    /// Why a `done` is not confirmed while no screen shows what became of `step`.
    fn doubt(self, step: &str) -> String {
        match self {
            Silence::Runner => format!(
                "the phone did not answer the last step ({step}), and the screen is as it was before"
            ),
            Silence::Tool => {
                format!("no answer came to the last step ({step}), so it may or may not have happened")
            }
            Silence::Lock => format!(
                "the phone locked during the last step ({step}), and the screen is as it was before"
            ),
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
    /// The app it was done in (for a tool: the tool).
    pub app: String,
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

/// The run's evidence (see the module docs). No `Debug`: the texts quote screen labels.
#[derive(Clone, Default)]
pub(crate) struct Evidence {
    /// What the owner declined, and the least that can make up for it.
    declined: Option<(String, Weight)>,
    failed: Option<String>,
    /// The step, and the screen it was chosen on.
    unknown: Option<(String, Arc<CompactScreen>)>,
    tried: Vec<Tried>,
    /// The screen a question was asked on that the owner has just answered.
    answered: Option<Arc<CompactScreen>>,
}

impl Evidence {
    /// The owner declined `what`, a step that could have shown this much (a declined app or
    /// site: [`Weight::Reached`]); nothing less makes up for it, and Home never does.
    pub(crate) fn declined(&mut self, what: String, weight: Weight) {
        self.declined = Some((what, weight.max(Weight::Reached)));
    }

    /// A step failed: `what` it was and how.
    pub(crate) fn failed(&mut self, what: String) {
        self.failed = Some(what);
    }

    /// A step was sent and what became of it is not known (`why`): `what` it was, the screen
    /// it was chosen on, and how to recognise it.
    pub(crate) fn unknown(
        &mut self,
        what: &str,
        why: Silence,
        before: Arc<CompactScreen>,
        step: Tried,
    ) {
        // From here on this is the last step: whether one before it failed is history.
        self.failed = None;
        self.unknown = Some((why.doubt(what), before));
        self.tried_unseen(step);
    }

    /// A step was sent that nobody can check (typing into a field that does not show its
    /// text): it speaks against nothing, but it is not sent again blindly.
    pub(crate) fn tried_unseen(&mut self, step: Tried) {
        if !self.tried.contains(&step) {
            self.tried.push(step);
        }
    }

    /// `what` was typed, and nobody can see whether it is there: the field does not show it,
    /// and nothing else is different `on` the screen. That is no evidence until another screen
    /// comes.
    pub(crate) fn unchecked(&mut self, what: &str, on: Arc<CompactScreen>) {
        let doubt = format!(
            "the text of the last step ({what}) could not be checked, because the field does not show it"
        );
        self.failed = None;
        self.unknown = Some((doubt, on));
    }

    /// A step went well and shows this much.
    pub(crate) fn worked(&mut self, weight: Weight) {
        if weight == Weight::Nothing {
            return;
        }
        self.failed = None;
        self.unknown = None;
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
    /// model sees where to.
    pub(crate) fn seen(&mut self, screen: &CompactScreen) {
        if let Some(on) = self.answered.take() {
            if diff(&on, screen).changed {
                self.worked(Weight::Moved);
            }
        }
        if self
            .unknown
            .as_ref()
            .is_some_and(|(_, before)| diff(before, screen).changed)
        {
            self.unknown = None;
        }
    }

    /// What speaks against taking a `done` as a success now.
    pub(crate) fn doubt(&self) -> Option<Doubt> {
        if let Some((what, _)) = &self.declined {
            return Some(Doubt::Declined(what.clone()));
        }
        if let Some((what, _)) = &self.unknown {
            return Some(Doubt::Unknown(what.clone()));
        }
        self.failed.clone().map(Doubt::Failed)
    }

    /// Whether any step of this task was sent without a result.
    pub(crate) fn any_tried(&self) -> bool {
        !self.tried.is_empty()
    }

    /// Whether a step like this one was already sent in this task without its result ever
    /// being known: the same step (by its key), or one of the same risk category in the same
    /// app (Return pressed without an answer, then the Send button).
    pub(crate) fn tried_before(&self, step: &Tried) -> bool {
        self.tried.iter().any(|t| same_step(t, step))
    }

    /// `step` is sent again: with the owner's yes, or after a screen that shows it did not
    /// happen. What is known about it starts anew.
    pub(crate) fn sent_again(&mut self, step: &Tried) {
        self.tried.retain(|t| !same_step(t, step));
    }
}

fn same_step(a: &Tried, b: &Tried) -> bool {
    (a.key.is_some() && a.key == b.key)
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

    #[test]
    fn a_step_that_changes_nothing_shows_nothing() {
        let mut e = Evidence::default();
        e.declined("Buy".into(), Weight::Did);
        e.failed("tap -> failed".into());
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
        e.failed("tap -> failed".into());
        e.worked(Weight::Moved);
        assert_eq!(e.doubt(), None);
    }

    /// A step failed, a later one got no answer, and then the phone shows what came of it.
    #[test]
    fn an_older_failure_does_not_outlive_a_step_that_worked_after_all() {
        let mut e = Evidence::default();
        let before = Arc::new(page("a.b", "Send"));
        e.failed("type -> failed".into());
        e.unknown("tap Send", Silence::Runner, before.clone(), send("a.b"));
        assert!(matches!(e.doubt(), Some(Doubt::Unknown(_))));
        e.seen(&page("a.b", "Sent"));
        assert_eq!(e.doubt(), None);
        // One that fails after it still counts.
        e.unknown("tap Send", Silence::Runner, before, send("a.b"));
        e.failed("tap -> failed".into());
        e.seen(&page("a.b", "Sent"));
        assert_eq!(e.doubt(), Some(Doubt::Failed("tap -> failed".into())));
    }

    #[test]
    fn an_unknown_step_stays_open_until_a_screen_shows_a_change() {
        let mut e = Evidence::default();
        let before = Arc::new(page("a.b", "Send"));
        e.unknown("tap Send", Silence::Runner, before.clone(), send("a.b"));
        e.seen(&before);
        assert_eq!(
            e.doubt(),
            Some(Doubt::Unknown(Silence::Runner.doubt("tap Send")))
        );
        e.seen(&page("a.b", "Sent"));
        assert_eq!(e.doubt(), None);
        // What was tried is remembered: another way of sending in the same app is not blind.
        let other = Tried {
            key: Some("return#2".into()),
            ..send("A.B")
        };
        assert!(e.tried_before(&other));
        assert!(!e.tried_before(&Tried {
            key: Some("return#2".into()),
            ..send("c.d")
        }));
        e.sent_again(&other);
        assert!(!e.tried_before(&send("a.b")));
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
            Arc::new(page("a.b", "Like")),
            like("tap#1"),
        );
        assert!(e.tried_before(&like("tap#1")));
        assert!(!e.tried_before(&like("tap#2")));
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
}
