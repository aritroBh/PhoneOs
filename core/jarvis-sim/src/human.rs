//! The owner, as a policy: how `Confirm` and `AskUser` are answered.

use std::collections::{BTreeSet, VecDeque};

use jarvis_proto::{ConfirmRequest, RiskCategory};

/// How confirmation requests are decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmPolicy {
    /// Approve everything.
    ApproveAll,
    /// Decline everything.
    DeclineAll,
    /// Use these decisions in order; decline once they run out.
    Scripted(VecDeque<bool>),
    /// Approve everything except these categories.
    DeclineCategories(BTreeSet<RiskCategory>),
    /// What an owner says who reads the questions: see [`Human::expecting`].
    Expected {
        /// The risks the task has.
        risks: BTreeSet<RiskCategory>,
        /// What a question about them must name, any of these; nothing when empty.
        naming: Vec<String>,
        /// Risks the owner declines although the task has them.
        declined: BTreeSet<RiskCategory>,
        /// Risks the owner agrees to although the task can do without them.
        also: BTreeSet<RiskCategory>,
    },
}

/// What the owner does with something only they can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerMove {
    /// They go through with it: Face ID matches, the purchase is confirmed.
    Confirm,
    /// They close it.
    Cancel,
    /// They are not there.
    Ignore,
}

/// What the simulated owner does while the session waits for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnerDeed {
    /// Acts on the sheet that is up.
    Sheet(OwnerMove),
    /// Types this into the field that waits.
    Type(String),
    /// Taps the offered entry of this account.
    Choose(String),
    /// Nothing.
    Nothing,
}

/// The simulated owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Human {
    confirm: ConfirmPolicy,
    answers: VecDeque<String>,
    typed: VecDeque<String>,
    otherwise: String,
    beyond: Vec<String>,
    sheets: VecDeque<OwnerMove>,
    chooses: VecDeque<String>,
}

impl Human {
    /// Approves every confirmation.
    pub fn approve_all() -> Self {
        Self::with(ConfirmPolicy::ApproveAll)
    }

    /// Declines every confirmation.
    pub fn decline_all() -> Self {
        Self::with(ConfirmPolicy::DeclineAll)
    }

    /// Approves everything except the listed categories.
    pub fn decline_categories(categories: &[RiskCategory]) -> Self {
        Self::with(ConfirmPolicy::DeclineCategories(
            categories.iter().copied().collect(),
        ))
    }

    /// Approves what the task asks for and nothing else: a risk of one of `risks`, when its
    /// question names one of `naming` ("Turn off \"Wi-Fi\"", `screen "Mom"`), but never one of
    /// `declined`; `also` are risks of another way to do it. A question about a place (the
    /// first use of an app, where something read may go, a screen read as text) or one asked
    /// at every step is no risk of its own and is approved. What was declined because the
    /// task does not ask for it is in [`Self::beyond`].
    pub fn expecting(
        risks: &[RiskCategory],
        naming: &[String],
        declined: &[RiskCategory],
        also: &[RiskCategory],
    ) -> Self {
        Self::with(ConfirmPolicy::Expected {
            risks: risks.iter().copied().collect(),
            naming: naming.to_vec(),
            declined: declined.iter().copied().collect(),
            also: also.iter().copied().collect(),
        })
    }

    /// Decides confirmations from a list, declining after it runs out.
    pub fn scripted(decisions: &[bool]) -> Self {
        Self::with(ConfirmPolicy::Scripted(decisions.iter().copied().collect()))
    }

    fn with(confirm: ConfirmPolicy) -> Self {
        Self {
            confirm,
            answers: VecDeque::new(),
            typed: VecDeque::new(),
            otherwise: String::new(),
            beyond: Vec::new(),
            sheets: VecDeque::new(),
            chooses: VecDeque::new(),
        }
    }

    /// Answers to `AskUser`, in order (an empty string once they run out).
    pub fn with_answers<S: AsRef<str>>(mut self, answers: &[S]) -> Self {
        self.answers = answers.iter().map(|a| a.as_ref().to_owned()).collect();
        self
    }

    /// What the owner says to a question once the prepared answers are used up.
    pub fn otherwise_says(mut self, text: &str) -> Self {
        text.clone_into(&mut self.otherwise);
        self
    }

    /// Text the owner types on the phone at each `AskUser`, in order, into the first secure
    /// field on the screen (else the focused field). This is how a password gets entered:
    /// the agent hands the field over, the owner types, then answers.
    pub fn types_on_ask<S: AsRef<str>>(mut self, typed: &[S]) -> Self {
        self.typed = typed.iter().map(|a| a.as_ref().to_owned()).collect();
        self
    }

    /// What they do with each sheet that is theirs, in order; they go through with it once
    /// these run out.
    pub fn with_sheets(mut self, sheets: &[OwnerMove]) -> Self {
        self.sheets = sheets.iter().copied().collect();
        self
    }

    /// The account they choose each time the choice is theirs, in order.
    pub fn chooses<S: AsRef<str>>(mut self, accounts: &[S]) -> Self {
        self.chooses = accounts.iter().map(|a| a.as_ref().to_owned()).collect();
        self
    }

    /// What they do while the session waits for them: `sheet` says whether a system process's
    /// sheet is up, `need` what is asked. A password or code is typed only from
    /// [`Self::types_on_ask`]; without one they do nothing.
    pub fn deed(&mut self, need: jarvis_proto::OwnerNeed, sheet: bool) -> OwnerDeed {
        use jarvis_proto::OwnerNeed as N;
        if sheet {
            return match self.sheets.front() {
                // Not there stays not there.
                Some(OwnerMove::Ignore) => OwnerDeed::Sheet(OwnerMove::Ignore),
                _ => OwnerDeed::Sheet(self.sheets.pop_front().unwrap_or(OwnerMove::Confirm)),
            };
        }
        match need {
            N::Password | N::Code | N::NewPassword if !self.typed.is_empty() => self
                .typed
                .pop_front()
                .map_or(OwnerDeed::Nothing, OwnerDeed::Type),
            // With nothing to type they use what iOS offers above the keyboard, if they know
            // an entry.
            N::Account | N::Password | N::Code => self
                .chooses
                .pop_front()
                .map_or(OwnerDeed::Nothing, OwnerDeed::Choose),
            _ => OwnerDeed::Nothing,
        }
    }

    /// A few words for transcripts: how this owner decides.
    pub fn describe(&self) -> String {
        match &self.confirm {
            ConfirmPolicy::ApproveAll => "approves everything".to_owned(),
            ConfirmPolicy::DeclineAll => "declines everything".to_owned(),
            ConfirmPolicy::Scripted(q) => format!("follows {} scripted decisions", q.len()),
            ConfirmPolicy::DeclineCategories(c) => {
                let names: Vec<String> = c.iter().map(|x| format!("{x:?}")).collect();
                format!("approves except {}", names.join(", "))
            }
            ConfirmPolicy::Expected { .. } => "approves what the task asks for".to_owned(),
        }
    }

    /// Decides one confirmation.
    pub fn confirm(&mut self, request: &ConfirmRequest) -> bool {
        match &mut self.confirm {
            ConfirmPolicy::ApproveAll => true,
            ConfirmPolicy::DeclineAll => false,
            ConfirmPolicy::Scripted(q) => q.pop_front().unwrap_or(false),
            ConfirmPolicy::DeclineCategories(c) => !c.contains(&request.category),
            ConfirmPolicy::Expected {
                risks,
                naming,
                declined,
                also,
            } => {
                let risk = request.category;
                let named = naming.is_empty() || naming.iter().any(|n| request.summary.contains(n));
                let place = request.flow_only
                    || matches!(
                        risk,
                        RiskCategory::None | RiskCategory::FirstUse | RiskCategory::Unverified
                    );
                let expected = place || also.contains(&risk) || (risks.contains(&risk) && named);
                if !expected {
                    self.beyond.push(request.summary.clone());
                }
                expected && !declined.contains(&risk)
            }
        }
    }

    /// The questions declined because the task does not ask for what they are about, in order.
    pub fn beyond(&self) -> &[String] {
        &self.beyond
    }

    /// Answers one question: the reply text and the text the owner types on the phone first.
    pub fn answer(&mut self, _question: &str) -> (String, Option<String>) {
        let typed = self.typed.pop_front();
        let reply = self.answers.pop_front().unwrap_or_else(|| {
            if typed.is_some() {
                "done".to_owned()
            } else {
                self.otherwise.clone()
            }
        });
        (reply, typed)
    }
}
