//! What the model is told once in place of a step it chose:
//!
//! | It chose | It is told |
//! |---|---|
//! | to set a switch back that this run has set with the owner's yes | `not done: you turned "Wi-Fi" off in step 3. If that is what the task wants, use done.` |
//! | `done` right after it typed a text that can be sent and was not | `not done yet: the text is typed but not sent. If that is what the task wants, use done again.` |
//! | `ask_user` with a text that asks nothing | `not done: that is no question. An answer to the task goes into done.` |
//!
//! Such a step is not carried out and the owner is not asked. It is no failure either: nothing is
//! counted, and a `done` that follows is judged by what was done. Chosen a second time it goes
//! the way of every step, with every refusal and every question.

use jarvis_safety::switch_is_on;

use super::*;
use crate::wording::{asks, wants_again, wants_it_only_typed};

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
    /// The last thing done was to type a text.
    typed: bool,
    /// It was told that a text is not sent.
    unsent: bool,
    /// It was told that what it asked is no question.
    statement: bool,
}

impl ToldOnce {
    /// `action` is carried out.
    pub(super) fn carried_out(&mut self, action: &Action) {
        if !matches!(action, Action::Wait { .. }) {
            self.typed = matches!(action, Action::Type { .. });
        }
    }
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
    /// words want it both ways or several times. (What the run has set and someone else has turned since is not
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
        if switch_is_on(switch) != Some(set.on)
            || self.told_once.undoing.contains(&key)
            || self.owner_says(wants_again)
            || self.asked_times > 1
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

    /// Whether anything the owner said in this task (the request, a hint, an answer) is `what`.
    fn owner_says(&self, what: fn(&str) -> bool) -> bool {
        let own = [Some(self.task.text.as_str()), self.guidance.as_deref()];
        let answers = self.answers.iter().map(|a| a.text.as_str());
        own.into_iter().flatten().chain(answers).any(what)
    }

    /// What to say to a `done` right after a text was typed that still stands in its field, on
    /// a page with a button that sends it or a keyboard whose Return does. A search sends
    /// nothing, and a draft, or what is only to be entered somewhere, is to be left.
    pub(super) fn leaves_unsent(&mut self) -> Option<&'static str> {
        let typed = self.in_field.as_ref().filter(|_| self.told_once.typed)?;
        let screen = &self.current.screen;
        let field = screen.find_by_fingerprint(typed.field)?;
        let stands = typed.app.eq_ignore_ascii_case(&screen.app_bundle_id)
            && !typed.value.trim().is_empty()
            && self.exact_value(field)?.trim() == typed.value.trim();
        let by_return = field.focused && screen.cues.return_key_type.as_deref() == Some("send");
        if self.told_once.unsent
            || !stands
            || field.role == Role::SearchField
            || !(by_return || self.with_form(|form| form.can_be_sent()))
            || self.owner_says(wants_it_only_typed)
        {
            return None;
        }
        self.told_once.unsent = true;
        Some(prompt::NOT_SENT)
    }

    /// What to say to an `ask_user` of the model that asks nothing.
    pub(super) fn is_no_question(&mut self, action: &Action) -> Option<&'static str> {
        let states = matches!(action, Action::AskUser { question } if !asks(question));
        let told = states && !std::mem::replace(&mut self.told_once.statement, states);
        told.then_some(prompt::NO_QUESTION)
    }

    /// Answers a step of the model with `told` instead of carrying it out.
    pub(super) fn tell_once(&mut self, now: u64, action: &Action, told: &str) -> Out {
        let described = describe(action, &self.current.safe);
        self.history.push(described, told, false);
        self.log_step(action, false);
        self.decide(now)
    }
}
