//! Shared setup for a run: phone, session configuration, one-call task execution.

use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::{
    AppRule, CatalogApp, ModelProfile, Policy, PolicyMode, RiskCategory, SessionConfig,
    SkillContext, TaskSpec, TrustLevel,
};
use serde::{Deserialize, Serialize};

use crate::driver::{run_with, RunOptions, RunReport};
use crate::error::SimError;
use crate::faults::Faults;
use crate::human::Human;
use crate::model::Model;
use crate::phone::{ClockCosts, ObserveMode, SimPhone};

/// Which simulated phone a run uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneSet {
    /// The first ten apps, small trees.
    #[default]
    Small,
    /// Fifteen apps with the trees iOS 26 reports. Its bank is on the owner's deny list, as
    /// the shell puts banking apps there ([`EVERYDAY_BANK`]).
    Everyday,
}

impl PhoneSet {
    /// Parses `small` or `everyday`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "small" => Some(Self::Small),
            "everyday" => Some(Self::Everyday),
            _ => None,
        }
    }
}

/// Bundle id and name of the everyday phone's bank.
pub const EVERYDAY_BANK: (&str, &str) = ("com.northbank.mobile", "Northbank");

/// Knobs shared by `run` and `eval`.
#[derive(Debug, Clone)]
pub struct RunSetup {
    /// The phone.
    pub phone: PhoneSet,
    /// How the screen is reported.
    pub mode: ObserveMode,
    /// The model's context window in tokens.
    pub context_tokens: u32,
    /// Whether the model supports schema-constrained output.
    pub grammar: bool,
    /// Every prompt is a whole one, as before the conversation (`Session::conversing`), to
    /// compare with. The app has no such choice.
    pub whole_prompts: bool,
    /// The model gives a short thought before its action (`Session::thinking`). The app asks
    /// for one.
    pub thought: bool,
    /// Overrides the policy's step budget.
    pub max_steps: Option<u32>,
    /// Overrides the policy's time budget (simulated milliseconds).
    pub max_duration_ms: Option<u64>,
    /// Simulated cost of each IO.
    pub costs: ClockCosts,
    /// Driver limits.
    pub options: RunOptions,
    /// Confirm every state-changing action (`PolicyMode::StepByStep`).
    pub step_by_step: bool,
    /// Ask before the first action inside each app (on by default, like `Policy`).
    pub first_use_approval: bool,
    /// Per-app trust levels added to the policy.
    pub app_rules: Vec<AppRule>,
    /// Apps `open_app` can name besides the phone's own (`SessionConfig::catalog`).
    pub catalog: Vec<CatalogApp>,
    /// Bundle ids approved in memory before the run (no first-use prompt for them).
    pub approved_apps: Vec<String>,
    /// Overrides the policy's limit on waiting for an unlock (simulated milliseconds).
    pub max_locked_wait_ms: Option<u64>,
    /// When the owner asks for the task (`TaskSpec::asked_ms`); 0: not told.
    pub asked_ms: u64,
    /// Overrides the policy's limit on waiting for the owner (simulated milliseconds).
    pub max_owner_wait_ms: Option<u64>,
    /// Faults injected into the phone (locks, failing observations, dropped characters).
    pub faults: Faults,
    /// Tool groups that are on (`calendar`); none by default, as in the app.
    pub tools: Vec<String>,
    /// Categories refused outright, added to the policy's own.
    pub deny_categories: Vec<RiskCategory>,
    /// The skill the tasks run under.
    pub skill: Option<SkillContext>,
}

impl Default for RunSetup {
    fn default() -> Self {
        Self {
            phone: PhoneSet::Small,
            mode: ObserveMode::Structured,
            context_tokens: ModelProfile::default().context_tokens,
            grammar: false,
            whole_prompts: false,
            thought: true,
            max_steps: None,
            max_duration_ms: None,
            costs: ClockCosts::default(),
            options: RunOptions::default(),
            step_by_step: false,
            first_use_approval: Policy::default().first_use_approval,
            app_rules: Vec::new(),
            catalog: Vec::new(),
            approved_apps: Vec::new(),
            max_locked_wait_ms: None,
            asked_ms: 0,
            max_owner_wait_ms: None,
            faults: Faults::default(),
            tools: Vec::new(),
            deny_categories: Vec::new(),
            skill: None,
        }
    }
}

impl RunSetup {
    /// The session configuration for `phone`: the default policy with this setup's mode,
    /// first-use flag, app rules, denied categories and budgets, and the phone's tools; no
    /// vision.
    pub fn session_config(&self, phone: &SimPhone) -> SessionConfig {
        let mut policy = Policy::default();
        if self.step_by_step {
            policy.mode = PolicyMode::StepByStep;
        }
        policy.first_use_approval = self.first_use_approval;
        policy.app_rules.extend(self.app_rules.iter().cloned());
        if self.phone == PhoneSet::Everyday {
            let (bundle, name) = EVERYDAY_BANK;
            policy
                .app_rules
                .push(AppRule::new(bundle, TrustLevel::Denied).with_name(name));
        }
        policy
            .deny_categories
            .extend(self.deny_categories.iter().copied());
        if let Some(n) = self.max_steps {
            policy.max_steps = n;
        }
        if let Some(ms) = self.max_duration_ms {
            policy.max_duration_ms = ms;
        }
        if let Some(ms) = self.max_locked_wait_ms {
            policy.max_locked_wait_ms = ms;
        }
        if let Some(ms) = self.max_owner_wait_ms {
            policy.max_owner_wait_ms = ms;
        }
        SessionConfig {
            policy,
            tools: phone.tool_specs(),
            model: ModelProfile {
                context_tokens: self.context_tokens,
                supports_vision: false,
                supports_grammar: self.grammar,
            },
            known_apps: phone.known_apps(),
            agent_bundle_ids: Vec::new(),
            drive_own_app: false,
            front_app_by_chance: false,
            skill: self.skill.clone(),
            catalog: self.catalog.clone(),
        }
    }

    /// A fresh built-in phone with `start_app` in front (`home` for the home screen).
    pub fn new_phone(&self, start_app: &str) -> Result<SimPhone, SimError> {
        let mut phone = match self.phone {
            PhoneSet::Small => SimPhone::new()?,
            PhoneSet::Everyday => SimPhone::everyday()?,
        };
        phone.set_mode(self.mode);
        phone.set_costs(self.costs);
        phone.set_faults(self.faults.clone());
        phone.turn_on_tools(&self.tools)?;
        phone.launch(start_app)?;
        Ok(phone)
    }

    /// `session` with the prompts this setup asks for: the app's, unless told otherwise.
    pub fn talk(&self, session: Session) -> Session {
        let session = session.thinking(self.thought);
        if self.whole_prompts {
            session
        } else {
            session.conversing()
        }
    }

    /// A session for `task` with `memory`, plus this setup's pre-approved apps.
    pub fn session(
        &self,
        phone: &SimPhone,
        id: &str,
        task: &str,
        mut memory: MemoryStore,
    ) -> Session {
        for app in &self.approved_apps {
            memory.approve_app(app);
        }
        self.talk(Session::new(
            self.session_config(phone),
            TaskSpec::new(id, task).asked_at(self.asked_ms),
            memory,
        ))
    }
}

/// Runs one task on a fresh phone and returns the report.
pub fn run_task(
    setup: &RunSetup,
    start_app: &str,
    id: &str,
    task: &str,
    model: &mut dyn Model,
    human: &mut Human,
    memory: MemoryStore,
) -> Result<RunReport, SimError> {
    let mut phone = setup.new_phone(start_app)?;
    let session = setup.session(&phone, id, task, memory);
    Ok(run_with(session, &mut phone, model, human, &setup.options))
}
