//! What the model is told once in place of a step it chose: that it is about to undo what this
//! run did itself.
//!
//! Such a step is not carried out and the owner is not asked. It is no failure either: nothing is
//! counted, and a `done` that follows is judged by what was done. Chosen a second time it goes
//! the way of every step, with every refusal and every question.

use jarvis_safety::switch_is_on;

use super::*;
use crate::wording::wants_again;

/// A switch that this run has set with the owner's yes.
#[derive(Debug, Clone)]
struct Set {
    app: String,
    /// Its fingerprint.
    switch: u64,
    on: bool,
    /// The number of that step.
    step: usize,
}

/// See the module documentation.
#[derive(Debug, Clone, Default)]
pub(super) struct ToldOnce {
    /// The last setting of each switch.
    set: Vec<Set>,
    /// The switches it was told about, by app and fingerprint.
    undoing: Vec<(String, u64)>,
}

impl Session {
    /// The step before the newest line of the history was carried out: whether it set a switch
    /// the owner was asked about.
    pub(super) fn note_set_switch(&mut self, pending: &Pending) {
        let Action::Tap { element } = &pending.action else {
            return;
        };
        let Some(was) = pending
            .before
            .get(*element)
            .filter(|_| pending.asked.is_some())
        else {
            return;
        };
        let screen = &self.current.screen;
        let is = screen.find_by_fingerprint(was.fingerprint);
        let (Some(from), Some(on)) = (switch_is_on(was), is.and_then(switch_is_on)) else {
            return;
        };
        let app = screen.app_bundle_id.to_lowercase();
        if from != on && app == pending.before.app_bundle_id.to_lowercase() {
            let set = &mut self.told_once.set;
            set.retain(|s| s.app != app || s.switch != was.fingerprint);
            set.push(Set {
                app,
                switch: was.fingerprint,
                on,
                step: self.history.all().len(),
            });
        }
    }

    /// What to say to a step of the model that would set a switch back which this run has set,
    /// with a question to the owner once more. Once for each switch, and never when the owner's
    /// words want it both ways. (What the run has set and someone else has turned since is not
    /// set back by it.)
    pub(super) fn undoes_own_work(&mut self, action: &Action) -> Option<String> {
        let Action::Tap { element } = action else {
            return None;
        };
        let switch = self.current.screen.get(*element)?;
        let app = self.current.screen.app_bundle_id.to_lowercase();
        let here = |s: &&Set| s.app == app && s.switch == switch.fingerprint;
        let set = self.told_once.set.iter().find(here)?;
        let key = (app.clone(), set.switch);
        let owner = [Some(self.task.text.as_str()), self.guidance.as_deref()];
        let answers = self.answers.iter().map(|a| a.text.as_str());
        if switch_is_on(switch) != Some(set.on)
            || self.told_once.undoing.contains(&key)
            || owner.into_iter().flatten().chain(answers).any(wants_again)
        {
            return None;
        }
        let told = prompt::own_work(
            self.current.safe.get(*element).map_or("", |e| &e.label),
            set.on,
            set.step,
        );
        self.told_once.undoing.push(key);
        Some(told)
    }

    /// Answers a step of the model with `told` instead of carrying it out.
    pub(super) fn tell_once(&mut self, now: u64, action: &Action, told: &str) -> Out {
        let described = describe(action, &self.current.safe);
        self.history.push(described, told, false);
        self.log_step(action, false);
        self.decide(now)
    }
}
