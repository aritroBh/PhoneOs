//! `SimPhone`: a deterministic stand-in for the iPhone plus its XCUITest runner.

use std::collections::{BTreeMap, BTreeSet};

use jarvis_observe::parse_runner_text;
use jarvis_proto::{
    AppInfo, Key, Observation, Orientation, Point, Rect, RiskCategory, RunnerCommand,
    RunnerFailure, RunnerResult, Screen, ToolCall, ToolResult, ToolSpec,
};
use serde_json::{json, Value};

use crate::app::{AppDef, Effect, ElementDef, Look};
use crate::builtin::{builtin_apps, builtin_tools, everyday_apps};
use crate::engine::{
    get_path, insert, path_mut, render_app, screen_size, set_path, ActiveAlert, AppRuntime,
    HitAction, KeyPage, Rendered,
};
use crate::error::SimError;
use crate::expr::{display, eval, eval_bool, number, render_json, render_string, truthy, Env};
use crate::faults::{Faults, ANSWER_TIMEOUT_MS};
use crate::input::{caret_at, InputDef};
use crate::ios26;
use crate::native;
use crate::runner_text::to_runner_text;
use crate::search::search;
use crate::tools::{failed, SimTool};

/// Id of the home screen "app".
pub const HOME_APP: &str = "home";
/// The group of the tool that says what day it is.
const CLOCK: &str = "clock";
/// Bundle id of the home screen.
pub const SPRINGBOARD_BUNDLE: &str = "com.apple.springboard";
/// Deepest `if` nesting an effect list may use.
const MAX_EFFECT_DEPTH: usize = 8;
/// Longest the simulated runner waits for a notification banner to go before it answers
/// that the gesture was not carried out (the shell's `BannerGate.maxWait`).
const BANNER_WAIT_MS: u64 = 10_000;

/// How the screen is reported to the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ObserveMode {
    /// The `UiNode` tree as built, flags intact.
    #[default]
    Structured,
    /// The tree serialised to the runner's text format and parsed back: flags are lost.
    RunnerText,
}

impl ObserveMode {
    /// Parses `structured` or `runner-text`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "structured" => Some(Self::Structured),
            "runner-text" | "runner_text" | "text" => Some(Self::RunnerText),
            _ => None,
        }
    }

    /// The CLI spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::Structured => "structured",
            Self::RunnerText => "runner-text",
        }
    }
}

/// Simulated milliseconds each kind of IO costs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockCosts {
    /// One observation.
    pub observe_ms: u64,
    /// One model call.
    pub infer_ms: u64,
    /// One runner command (a `Wait` adds its own duration).
    pub act_ms: u64,
    /// One tool call.
    pub tool_ms: u64,
    /// One question to the owner.
    pub user_ms: u64,
}

impl Default for ClockCosts {
    /// 150 ms observe, 2 s inference, 400 ms act, 300 ms tool, 5 s owner.
    fn default() -> Self {
        Self {
            observe_ms: 150,
            infer_ms: 2_000,
            act_ms: 400,
            tool_ms: 300,
            user_ms: 5_000,
        }
    }
}

/// What the runner said, plus what the simulator did about it.
#[derive(Debug, Clone, PartialEq)]
pub struct ActOutcome {
    /// The reply for `Event::ActResult`.
    pub result: RunnerResult,
    /// One line for the transcript.
    pub note: String,
}

/// The phone's state at one moment, for assertions and success predicates.
#[derive(Debug, Clone, PartialEq)]
pub struct SimSnapshot {
    /// Id of the foreground app.
    pub app: String,
    /// Bundle id of the foreground app.
    pub bundle_id: String,
    /// Current screen name of the foreground app.
    pub screen: String,
    /// Alert showing in the foreground app.
    pub alert: Option<String>,
    /// Simulated time.
    pub now_ms: u64,
    /// State variables of every app by app id.
    pub states: BTreeMap<String, Value>,
    /// Number of runner commands the phone received.
    pub acts: usize,
    /// Whether the phone is locked.
    pub locked: bool,
}

impl SimSnapshot {
    /// The value predicates see: every app's state under its id, plus `phone`
    /// (`app`, `bundle_id`, `screen`, `alert`).
    pub fn root(&self) -> Value {
        let mut m = serde_json::Map::new();
        for (k, v) in &self.states {
            m.insert(k.clone(), v.clone());
        }
        m.insert(
            "phone".to_owned(),
            json!({
                "app": self.app,
                "bundle_id": self.bundle_id,
                "screen": self.screen,
                "alert": self.alert,
                "locked": self.locked,
            }),
        );
        Value::Object(m)
    }

    /// Evaluates an expression such as `messages.thread["Mom"].last == "running late"`.
    pub fn eval(&self, expr: &str) -> Result<Value, SimError> {
        let root = self.root();
        Ok(eval(expr, &Env::new().with(&root))?)
    }

    /// Evaluates an expression and returns its truthiness.
    pub fn check(&self, expr: &str) -> Result<bool, SimError> {
        let root = self.root();
        Ok(eval_bool(expr, &Env::new().with(&root))?)
    }
}

/// The simulated phone.
#[derive(Debug, Clone)]
pub struct SimPhone {
    apps: BTreeMap<String, AppRuntime>,
    foreground: String,
    /// Where the element is that was pressed or held last (a menu opens beside it).
    touched: Rect,
    focus: Option<String>,
    /// Characters of the focused input in front of the caret (`None`: all of them).
    caret: Option<usize>,
    mode: ObserveMode,
    now_ms: u64,
    costs: ClockCosts,
    act_count: usize,
    fail_acts: BTreeSet<usize>,
    faults: Faults,
    lock: LockState,
    /// Indices into `Faults::screen_changes` that have happened.
    changed: BTreeSet<usize>,
    /// Commands refused because they expected another app in front (the stale-screen
    /// guard's layer 2, as the shell's front-app check refuses them).
    stale_refusals: usize,
    /// Effects waiting for their time ([`Effect::After`]), in the order they were set.
    timers: Vec<Timer>,
    /// Commands a runner that hung carries out at this time (`crate::faults::NoAnswer`).
    late: Vec<(u64, RunnerCommand)>,
    /// Apps that have been in front ([`AppDef::on_launch`]).
    launched: BTreeSet<String>,
    /// When the notification banner on screen goes.
    banner_until: Option<u64>,
    /// Words the keyboard has corrected already: like iOS it does not insist on one the
    /// owner typed again.
    corrected: BTreeSet<String>,
    /// The tools of the groups that are on.
    tools: Vec<SimTool>,
    /// They do what the app's own tools do ([`crate::native`]): the everyday phone.
    native: bool,
    /// The sheet of a system process over the app in front.
    sheet: Option<ActiveSheet>,
    /// Runner commands that reached such a sheet. Must stay 0: a sheet is the owner's.
    sheet_acts: usize,
}

/// A system process's sheet over the app in front: what the owner does with it.
#[derive(Debug, Clone, PartialEq)]
struct ActiveSheet {
    /// The process.
    owner: String,
    /// The app it is over.
    app: String,
    confirmed: Vec<Effect>,
    cancelled: Vec<Effect>,
}

/// How deep the variables of an offer may be templated: they are plain texts.
fn fill_effects(offer: &crate::app::OfferDef) -> Vec<Effect> {
    offer
        .fills
        .iter()
        .map(|(var, value)| Effect::Set {
            var: var.clone(),
            value: value.clone(),
        })
        .chain(offer.then.iter().cloned())
        .collect()
}

/// Effects that run once the simulated clock reaches `due`.
#[derive(Debug, Clone)]
struct Timer {
    due: u64,
    app: String,
    effects: Vec<Effect>,
    scope: Value,
}

/// The lock screen side of the phone and its fault counters.
#[derive(Debug, Clone, Default)]
struct LockState {
    /// Indices into `Faults::locks` that have fired.
    fired: BTreeSet<usize>,
    locked: bool,
    /// When the owner unlocks (`None` while locked: never).
    unlock_at: Option<u64>,
    /// Commands carried out since the last unlock without an observation in between.
    stale_acts: usize,
    /// An unlocked observation was taken since the last unlock.
    observed: bool,
    /// Commands refused because the phone was locked.
    refused: usize,
    /// Times the phone locked.
    locks: usize,
    /// Unlocked observations attempted.
    observe_attempts: usize,
    /// Observations that failed on purpose.
    observe_failures: usize,
    /// `TypeText` commands received.
    typed: usize,
}

/// What the runner reports for an observation.
#[derive(Debug, Clone, PartialEq)]
pub enum SimObservation {
    /// The screen.
    Screen(Observation),
    /// The phone is locked: a lock-screen snapshot flagged `device_locked`.
    Locked(Observation),
    /// The snapshot failed (an injected fault).
    Failed(String),
}

fn check_expr(app: &str, expr: &str) -> Result<(), SimError> {
    eval(expr, &Env::new())
        .map(|_| ())
        .map_err(|e| SimError::AppInvalid {
            app: app.to_owned(),
            reason: e.to_string(),
        })
}

/// Adds `effects` and those inside them to `out`; what a `launch` does in the other app stays
/// inside it.
fn walk<'d>(effects: &'d [Effect], out: &mut Vec<&'d Effect>) {
    for e in effects {
        out.push(e);
        match e {
            Effect::If {
                then, otherwise, ..
            } => {
                walk(then, out);
                walk(otherwise, out);
            }
            Effect::After { then, .. } => walk(then, out),
            Effect::Sheet {
                confirmed,
                cancelled,
                ..
            } => {
                walk(confirmed, out);
                walk(cancelled, out);
            }
            _ => {}
        }
    }
}

/// Whether `effects` name only screens and alerts `def` has, and conditions that parse.
fn check_effects(def: &AppDef, effects: &[&Effect]) -> Result<(), SimError> {
    let bad = |reason: String| SimError::AppInvalid {
        app: def.id.clone(),
        reason,
    };
    for e in effects {
        match e {
            // A target with a placeholder is only known when the tap happens.
            Effect::Goto { screen, .. }
                if !screen.contains('{') && !def.screens.contains_key(screen) =>
            {
                return Err(bad(format!("goto unknown screen `{screen}`")));
            }
            Effect::Alert { id } if !def.alerts.contains_key(id) => {
                return Err(bad(format!("unknown alert `{id}`")));
            }
            Effect::If { cond, .. } => check_expr(&def.id, cond)?,
            _ => {}
        }
    }
    Ok(())
}

/// The elements `el` holds, itself included.
fn with_children<'d>(el: &'d ElementDef, out: &mut Vec<&'d ElementDef>) {
    out.push(el);
    for c in el.children.iter().chain(&el.actions) {
        with_children(c, out);
    }
}

/// Every element of `def`.
fn elements(def: &AppDef) -> Vec<&ElementDef> {
    let mut out = Vec::new();
    for s in def.screens.values() {
        let all = [&s.elements, &s.nav_buttons, &s.toolbar, &s.overlays];
        for el in all.into_iter().flatten() {
            with_children(el, &mut out);
        }
    }
    for el in &def.tabs {
        with_children(el, &mut out);
    }
    out
}

/// Every effect of `def` that acts in the app itself.
fn effects(def: &AppDef) -> Vec<&Effect> {
    let mut out = Vec::new();
    for el in elements(def) {
        for list in [
            &el.on_tap,
            &el.on_hold,
            &el.on_submit,
            &el.input.on_full,
            &el.on_end,
            &el.on_full_swipe,
        ] {
            walk(list, &mut out);
        }
    }
    let screens = def.screens.values().map(|s| &s.on_enter);
    let buttons = def.alerts.values().flat_map(|a| &a.buttons);
    let lists = screens
        .chain(buttons.map(|b| &b.then))
        .chain(def.offers.iter().map(|o| &o.then))
        .chain(def.finds.iter().map(|f| &f.then))
        .chain([&def.on_launch]);
    for list in lists {
        walk(list, &mut out);
    }
    out
}

/// Checks an app definition for dangling screens, alerts and unparsable expressions.
pub fn validate_app(def: &AppDef) -> Result<(), SimError> {
    if !def.screens.contains_key(&def.start) {
        return Err(SimError::AppInvalid {
            app: def.id.clone(),
            reason: format!("start screen `{}` does not exist", def.start),
        });
    }
    let mut exprs: Vec<&String> = Vec::new();
    for el in elements(def) {
        let own = [
            &el.when,
            &el.enabled,
            &el.selected,
            &el.for_each,
            &el.options,
        ];
        exprs.extend(own.into_iter().flatten());
    }
    exprs.extend(def.offers.iter().filter_map(|o| o.when.as_ref()));
    exprs.extend(def.finds.iter().flat_map(|f| [&f.for_each, &f.when]));
    let buttons = def.alerts.values().flat_map(|a| &a.buttons);
    exprs.extend(buttons.filter_map(|b| b.when.as_ref()));
    for e in exprs {
        check_expr(&def.id, e)?;
    }
    check_effects(def, &effects(def))
}

/// Checks what the apps make each other do: a `launch` names an app of the phone, and its
/// effects fit that app. An app that is not on the phone is no error (a phone may be made of
/// a few apps only).
fn check_launches(apps: &BTreeMap<String, AppRuntime>) -> Result<(), SimError> {
    for from in apps.values() {
        for e in effects(&from.def) {
            let Effect::Launch { app, then, .. } = e else {
                continue;
            };
            let twin = |a: &&AppRuntime| a.def.twin.as_ref().is_some_and(|t| t.id == *app);
            if let Some(to) = apps.get(app).or_else(|| apps.values().find(twin)) {
                let mut inside = Vec::new();
                walk(then, &mut inside);
                check_effects(&to.def, &inside)?;
            }
        }
    }
    Ok(())
}

impl SimPhone {
    /// A phone with the built-in apps, showing the home screen.
    pub fn new() -> Result<Self, SimError> {
        Self::from_apps(builtin_apps()?)
    }

    /// The everyday phone: fifteen apps with the trees iOS 26 reports
    /// ([`crate::builtin::everyday_apps`]), showing the home screen.
    pub fn everyday() -> Result<Self, SimError> {
        let mut phone = Self::from_apps(everyday_apps()?)?;
        phone.native = true;
        phone.turn_on_tools(&[])?;
        Ok(phone)
    }

    /// A phone with these apps (one must have id `home`), showing the home screen.
    pub fn from_apps(defs: Vec<AppDef>) -> Result<Self, SimError> {
        let mut apps = BTreeMap::new();
        for d in defs {
            validate_app(&d)?;
            apps.insert(d.id.clone(), AppRuntime::new(d));
        }
        if !apps.contains_key(HOME_APP) {
            return Err(SimError::UnknownApp(HOME_APP.to_owned()));
        }
        check_launches(&apps)?;
        Ok(Self {
            apps,
            foreground: HOME_APP.to_owned(),
            touched: Rect::default(),
            focus: None,
            caret: None,
            mode: ObserveMode::Structured,
            now_ms: 0,
            costs: ClockCosts::default(),
            act_count: 0,
            fail_acts: BTreeSet::new(),
            faults: Faults::default(),
            lock: LockState {
                observed: true,
                ..LockState::default()
            },
            changed: BTreeSet::new(),
            stale_refusals: 0,
            timers: Vec::new(),
            late: Vec::new(),
            launched: BTreeSet::new(),
            banner_until: None,
            corrected: BTreeSet::new(),
            tools: Vec::new(),
            native: false,
            sheet: None,
            sheet_acts: 0,
        })
    }

    /// Switches the tools of these groups on and the others off, as the owner does under
    /// Connections in the app (all are off at first). The everyday phone always has the clock,
    /// which is behind no switch in the app either.
    pub fn turn_on_tools(&mut self, groups: &[String]) -> Result<(), SimError> {
        let all = builtin_tools()?;
        for g in groups {
            if !all.iter().any(|t| t.group == *g) {
                return Err(SimError::Input(format!("there is no tool group `{g}`")));
            }
        }
        let is_on = |t: &SimTool| groups.contains(&t.group) || self.native && t.group == CLOCK;
        let on: Vec<SimTool> = all.into_iter().filter(is_on).collect();
        for t in &on {
            t.check()?;
            if let Some(app) = t.app.as_ref().filter(|a| !self.apps.contains_key(*a)) {
                let group = &t.group;
                let why =
                    format!("the tools of `{group}` need `{app}`, which is not on this phone");
                return Err(SimError::Input(why));
            }
        }
        self.tools = on;
        Ok(())
    }

    /// The specs of the tools that are on, as a session is given them.
    pub fn tool_specs(&self) -> Vec<ToolSpec> {
        self.tools.iter().map(|t| t.spec.clone()).collect()
    }

    /// Carries out one tool call: a refusal changes nothing, else the tool's effects run on
    /// its app's state and its answer is given. No app comes to the front.
    pub fn call_tool(&mut self, call: &ToolCall) -> ToolResult {
        let Some(tool) = self.tools.iter().find(|t| t.spec.name == call.name) else {
            return failed(format!("there is no tool \"{}\" on this phone", call.name));
        };
        let tool = tool.clone();
        let app = tool.app.clone().unwrap_or_default();
        if self.native {
            let mut none = Value::Null;
            let state = self.apps.get_mut(&app).map(|a| &mut a.state);
            let answer = native::call(&tool.spec, call, state.unwrap_or(&mut none));
            return answer.unwrap_or_else(|| failed(format!("{} is not here", tool.spec.name)));
        }
        let state = |phone: &Self| {
            phone
                .apps
                .get(&app)
                .map_or(Value::Null, |a| a.state.clone())
        };
        let before = state(self);
        let scope = tool.scope(call, &before);
        if let Some(why) = tool.refusal(&scope, &before) {
            return failed(why);
        }
        self.run_effects(&app, &tool.effects, &scope, &mut Vec::new(), 0);
        let after = state(self);
        ToolResult {
            ok: true,
            output: render_string(&tool.output, &Env::new().with(&scope).with(&after)),
            error: None,
            unanswered: false,
        }
    }

    /// Injects faults (locks, failing observations, dropped characters).
    pub fn set_faults(&mut self, faults: Faults) {
        self.faults = faults;
    }

    /// The injected faults.
    pub fn faults(&self) -> &Faults {
        &self.faults
    }

    /// Whether the phone is locked.
    pub fn is_locked(&self) -> bool {
        self.lock.locked
    }

    /// Locks the phone now; the owner unlocks `unlock_after_ms` later (never for `None`).
    pub fn lock_now(&mut self, unlock_after_ms: Option<u64>) {
        if self.lock.locked {
            return;
        }
        self.lock.locked = true;
        self.lock.locks += 1;
        self.lock.unlock_at = unlock_after_ms.map(|d| self.now_ms.saturating_add(d));
    }

    /// The owner unlocks the phone (Face ID): the same app is in front, as it was left.
    pub fn unlock(&mut self) {
        if self.lock.locked {
            self.lock.locked = false;
            self.lock.unlock_at = None;
            self.lock.observed = false;
        }
    }

    /// Fires locks and unlocks that are due by the clock.
    pub fn apply_schedule(&mut self) {
        if self.lock.locked {
            if self.lock.unlock_at.is_some_and(|t| self.now_ms >= t) {
                self.unlock();
            }
            return;
        }
        let due = self.faults.locks.iter().enumerate().find(|(i, l)| {
            !self.lock.fired.contains(i) && l.at_ms.is_some_and(|t| self.now_ms >= t)
        });
        if let Some((i, spec)) = due {
            let after = spec.unlock_after_ms;
            self.lock.fired.insert(i);
            self.lock_now(after);
        }
    }

    /// Locks the phone if a lock is scheduled instead of the reply to effect `n`, a question
    /// about `risk` when it is one.
    pub fn lock_at_effect(&mut self, n: usize, risk: Option<RiskCategory>) -> bool {
        if self.lock.locked {
            return false;
        }
        let due = self.faults.locks.iter().enumerate().find(|(i, l)| {
            !self.lock.fired.contains(i)
                && (l.at_effect == Some(n) || (risk.is_some() && l.at_confirm == risk))
        });
        match due {
            Some((i, spec)) => {
                let after = spec.unlock_after_ms;
                self.lock.fired.insert(i);
                self.lock_now(after);
                true
            }
            None => false,
        }
    }

    /// The simulated shell waits for an unlock for up to `poll_ms`: true once unlocked.
    pub fn wait_for_unlock(&mut self, poll_ms: u64) -> bool {
        if !self.lock.locked {
            return true;
        }
        let step = match self.lock.unlock_at {
            Some(t) => t.saturating_sub(self.now_ms).clamp(1, poll_ms.max(1)),
            None => poll_ms.max(1),
        };
        self.advance(step);
        self.apply_schedule();
        !self.lock.locked
    }

    /// Runner commands carried out after an unlock before any fresh observation (each one
    /// acted on a screen decided before the lock). Must stay 0.
    pub fn stale_acts(&self) -> usize {
        self.lock.stale_acts
    }

    /// The process whose sheet is over the app in front, if one is.
    pub fn sheet_owner(&self) -> Option<&str> {
        self.sheet.as_ref().map(|s| s.owner.as_str())
    }

    /// Runner commands that reached a system process's sheet. Must stay 0.
    pub fn sheet_acts(&self) -> usize {
        self.sheet_acts
    }

    /// The owner goes through with the sheet that is up (`true`: Face ID matches, the purchase
    /// is confirmed) or closes it. Returns what happened, `None` without a sheet.
    pub fn owner_acts_on_sheet(&mut self, confirm: bool) -> Option<String> {
        let sheet = self.sheet.take()?;
        let effects = if confirm {
            sheet.confirmed
        } else {
            sheet.cancelled
        };
        let mut notes = Vec::new();
        self.run_effects(&sheet.app, &effects, &Value::Null, &mut notes, 0);
        Some(format!(
            "owner {} the sheet of {}: {}",
            if confirm { "confirms" } else { "closes" },
            sheet.owner,
            notes.join("; ")
        ))
    }

    /// The owner taps the offer above the keyboard whose label holds `account`.
    pub fn owner_chooses(&mut self, account: &str) -> Option<String> {
        let app = self.fg()?;
        let i = app
            .def
            .offers
            .iter()
            .position(|o| o.label.contains(account))?;
        Some(self.use_offer(i))
    }

    /// Uses the app's offer `i`: its sheet first, if it has one.
    fn use_offer(&mut self, i: usize) -> String {
        let app = self.foreground.clone();
        let Some(offer) = self.fg().and_then(|a| a.def.offers.get(i)).cloned() else {
            return "no such offer".to_owned();
        };
        let effects = fill_effects(&offer);
        match offer.sheet {
            Some(owner) => {
                let note = format!("the sheet of {owner} came up");
                self.sheet = Some(ActiveSheet {
                    owner,
                    app,
                    confirmed: effects,
                    cancelled: Vec::new(),
                });
                note
            }
            None => {
                let mut notes = Vec::new();
                self.run_effects(&app, &effects, &Value::Null, &mut notes, 0);
                format!("filled in: {} change(s)", notes.len())
            }
        }
    }

    /// Runner commands refused because another app than the one they expected was in front.
    pub fn stale_refusals(&self) -> usize {
        self.stale_refusals
    }

    /// Applies the screen changes due during the `n`-th model call (0-based): an alert of
    /// the app in front, or the app going to the background. Returns what happened.
    pub fn change_during_infer(&mut self, n: usize) -> Option<String> {
        let due: Vec<(usize, crate::faults::ScreenChange)> = self
            .faults
            .screen_changes
            .iter()
            .enumerate()
            .filter(|(i, c)| c.during_infer == n && !self.changed.contains(i))
            .map(|(i, c)| (i, c.clone()))
            .collect();
        let mut notes = Vec::new();
        for (i, change) in due {
            self.changed.insert(i);
            if let Some(id) = &change.alert {
                let fg = self.foreground.clone();
                if let Some(rt) = self.apps.get_mut(&fg) {
                    if rt.def.alerts.contains_key(id) {
                        rt.alert = Some(ActiveAlert {
                            id: id.clone(),
                            scope: Value::Null,
                            at: Rect::default(),
                        });
                        self.focus = None;
                        notes.push(format!("alert {id} appeared"));
                    }
                }
            }
            if change.home {
                self.foreground = HOME_APP.to_owned();
                self.focus = None;
                notes.push("the app went to the background".to_owned());
            }
            if let Some(ms) = change.banner_ms {
                self.banner_until = Some(self.now_ms.saturating_add(ms));
                notes.push(format!("a notification banner came for {ms} ms"));
            }
        }
        (!notes.is_empty()).then(|| notes.join(", "))
    }

    /// Runner commands refused because the phone was locked.
    pub fn locked_refusals(&self) -> usize {
        self.lock.refused
    }

    /// Times the phone locked.
    pub fn lock_count(&self) -> usize {
        self.lock.locks
    }

    /// Observations that failed on purpose.
    pub fn observe_failures(&self) -> usize {
        self.lock.observe_failures
    }

    /// What the runner reports for an observation now: the screen, a locked snapshot, or
    /// an injected failure.
    pub fn observe_result(&mut self) -> Result<SimObservation, SimError> {
        self.apply_schedule();
        if self.lock.locked {
            let size = screen_size(self.look());
            let screen = Screen {
                tree_cut: false,
                app_bundle_id: SPRINGBOARD_BUNDLE.to_owned(),
                app_name: Some("Lock Screen".to_owned()),
                size,
                root: jarvis_proto::UiNode::new(jarvis_proto::Role::Application, size.to_rect()),
                keyboard_visible: false,
                orientation: Orientation::Portrait,
            };
            return Ok(SimObservation::Locked(Observation {
                screen,
                screenshot: None,
                device_locked: true,
            }));
        }
        let n = self.lock.observe_attempts;
        self.lock.observe_attempts += 1;
        if let Some(f) = self.faults.observe_fail {
            if n >= f.after && n < f.after.saturating_add(f.times) {
                self.lock.observe_failures += 1;
                return Ok(SimObservation::Failed(
                    "snapshot failed: the accessibility tree did not arrive".to_owned(),
                ));
            }
        }
        // A system process's sheet is what is in front; the runner gives its application node
        // alone.
        if let Some(sheet) = &self.sheet {
            let size = screen_size(self.look());
            self.lock.observed = true;
            return Ok(SimObservation::Screen(Observation::new(Screen {
                tree_cut: false,
                app_bundle_id: sheet.owner.clone(),
                app_name: None,
                size,
                root: jarvis_proto::UiNode::new(jarvis_proto::Role::Application, size.to_rect()),
                keyboard_visible: false,
                orientation: Orientation::Portrait,
            })));
        }
        let obs = self.observe()?;
        self.lock.observed = true;
        Ok(SimObservation::Screen(obs))
    }

    /// Chooses how observations are reported.
    pub fn set_mode(&mut self, mode: ObserveMode) {
        self.mode = mode;
    }

    /// The observation mode.
    pub fn mode(&self) -> ObserveMode {
        self.mode
    }

    /// Sets the simulated cost of each kind of IO.
    pub fn set_costs(&mut self, costs: ClockCosts) {
        self.costs = costs;
    }

    /// The simulated cost of each kind of IO.
    pub fn costs(&self) -> ClockCosts {
        self.costs
    }

    /// Simulated time in milliseconds.
    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    /// Advances the simulated clock.
    pub fn advance(&mut self, ms: u64) {
        self.now_ms = self.now_ms.saturating_add(ms);
    }

    /// Makes the `n`-th runner command (0-based, counting every command) fail once.
    pub fn fail_act_at(&mut self, n: usize) {
        self.fail_acts.insert(n);
    }

    /// Ids of all apps, sorted.
    pub fn app_ids(&self) -> Vec<String> {
        self.apps.keys().cloned().collect()
    }

    /// The definition of an app.
    pub fn app_def(&self, id: &str) -> Option<&AppDef> {
        self.apps.get(id).map(|a| &a.def)
    }

    /// Apps the agent may open by name (everything except the home screen, its search and the
    /// app that stands for those the runner cannot identify).
    pub fn known_apps(&self) -> Vec<AppInfo> {
        let system = [HOME_APP, ios26::ELSEWHERE, ios26::SPOTLIGHT];
        self.apps
            .values()
            .filter(|a| !system.contains(&a.def.id.as_str()))
            .flat_map(|a| {
                let twin = a.def.twin.as_ref();
                let twin = twin.map(|t| AppInfo::new(t.bundle_id.clone(), t.name.clone()));
                let own = AppInfo::new(a.def.bundle_id.clone(), a.def.name.clone());
                std::iter::once(own).chain(twin)
            })
            .collect()
    }

    /// Brings an app to the front (like tapping its icon).
    pub fn launch(&mut self, id: &str) -> Result<(), SimError> {
        if self.app_called(id).is_none() {
            return Err(SimError::UnknownApp(id.to_owned()));
        }
        self.bring_to_front(id, &mut Vec::new(), 0);
        Ok(())
    }

    /// The app with this short name or whose twin has it, and whether it is the twin.
    fn app_called(&self, id: &str) -> Option<(String, bool)> {
        let is_twin = |a: &&AppRuntime| a.def.twin.as_ref().is_some_and(|t| t.id == id);
        if self.apps.contains_key(id) {
            return Some((id.to_owned(), false));
        }
        let of = self.apps.values().find(is_twin)?;
        Some((of.def.id.clone(), true))
    }

    /// The app in front from now on; its `on_launch` effects run the first time.
    fn bring_to_front(&mut self, id: &str, notes: &mut Vec<String>, depth: usize) {
        self.close_menu();
        let (id, twin) = self.app_called(id).unwrap_or((id.to_owned(), false));
        let id = id.as_str();
        if let Some(rt) = self.apps.get_mut(id) {
            rt.run_as(twin);
        }
        self.foreground = id.to_owned();
        self.focus = None;
        if self.launched.insert(id.to_owned()) {
            let effects = self
                .apps
                .get(id)
                .map(|a| a.def.on_launch.clone())
                .unwrap_or_default();
            self.run_effects(id, &effects, &Value::Null, notes, depth + 1);
        }
    }

    /// Closes the menu of the app in front, if one is up.
    fn close_menu(&mut self) -> bool {
        let up = self.fg().is_some_and(ios26::menu_up);
        if let Some(rt) = self.apps.get_mut(&self.foreground).filter(|_| up) {
            rt.alert = None;
        }
        up
    }

    /// The look of the app in front.
    fn look(&self) -> Look {
        self.fg().map(|a| a.def.look).unwrap_or_default()
    }

    /// Whether the system's own alert is up over the app in front.
    fn system_alert(&self) -> bool {
        self.fg().is_some_and(ios26::system_alert)
    }

    /// The bundle id of what is on top of the screen: the app in front, or SpringBoard while
    /// one of its alerts is up (the shell's `TopLayer`).
    fn top_bundle(&self) -> String {
        if self.system_alert() {
            return SPRINGBOARD_BUNDLE.to_owned();
        }
        self.fg()
            .map(|a| a.bundle_id().to_owned())
            .unwrap_or_default()
    }

    /// Runs the effects and the held-up commands whose time has come, in the order they were
    /// set.
    fn run_timers(&mut self) {
        while let Some(i) = self.timers.iter().position(|t| t.due <= self.now_ms) {
            let t = self.timers.remove(i);
            self.run_effects(&t.app, &t.effects, &t.scope, &mut Vec::new(), 0);
        }
        while let Some(i) = self.late.iter().position(|(due, _)| *due <= self.now_ms) {
            let (_, cmd) = self.late.remove(i);
            self.carry_out(usize::MAX, &cmd);
        }
    }

    /// Whether a notification banner is over the app now.
    fn banner_up(&self) -> bool {
        self.banner_until.is_some_and(|t| self.now_ms < t)
    }

    /// Shows a specific screen of an app (for `dump` and tests), resetting its navigation.
    pub fn show_screen(&mut self, id: &str, screen: &str) -> Result<(), SimError> {
        let rt = self
            .apps
            .get_mut(id)
            .ok_or_else(|| SimError::UnknownApp(id.to_owned()))?;
        if !rt.def.screens.contains_key(screen) {
            return Err(SimError::UnknownScreen {
                app: id.to_owned(),
                screen: screen.to_owned(),
            });
        }
        rt.nav = vec![screen.to_owned()];
        rt.alert = None;
        self.foreground = id.to_owned();
        self.focus = None;
        Ok(())
    }

    /// Mutable access to an app's state variable (for setting up scenarios in tests).
    pub fn set_state(&mut self, id: &str, path: &str, value: Value) -> Result<(), SimError> {
        let rt = self
            .apps
            .get_mut(id)
            .ok_or_else(|| SimError::UnknownApp(id.to_owned()))?;
        if set_path(&mut rt.state, path, value) {
            Ok(())
        } else {
            Err(SimError::Input(format!("cannot set `{id}.{path}`")))
        }
    }

    fn fg(&self) -> Option<&AppRuntime> {
        self.apps.get(&self.foreground)
    }

    fn render_fg(&self) -> Option<Rendered> {
        let rt = self.fg()?;
        let focus = self.focus.as_deref();
        Some(if rt.def.id == ios26::SPOTLIGHT {
            ios26::render_with(rt, focus, &search(&self.apps))
        } else {
            render_app(rt, focus)
        })
    }

    fn refresh_focus(&mut self) {
        if let Some(r) = self.render_fg() {
            if !r.focus_found {
                self.focus = None;
            }
        }
    }

    /// The rendered tree of the foreground app, flags intact.
    pub fn structured_root(&mut self) -> Result<jarvis_proto::UiNode, SimError> {
        self.refresh_focus();
        self.render_fg()
            .map(|r| r.root)
            .ok_or_else(|| SimError::UnknownApp(self.foreground.clone()))
    }

    /// The runner's text rendering of the foreground app.
    pub fn runner_text(&mut self) -> Result<String, SimError> {
        Ok(to_runner_text(&self.structured_root()?))
    }

    /// What the runner reports now, in the configured mode.
    pub fn observe(&mut self) -> Result<Observation, SimError> {
        self.run_timers();
        self.refresh_focus();
        let r = self
            .render_fg()
            .ok_or_else(|| SimError::UnknownApp(self.foreground.clone()))?;
        let system = self.system_alert();
        let name = self
            .fg()
            .filter(|a| !system && !a.name().is_empty())
            .map(|a| a.name().to_owned());
        let mut root = r.root;
        if self.banner_up() && !system {
            root.children.push(ios26::banner_node());
        }
        let root = match self.mode {
            ObserveMode::Structured => root,
            ObserveMode::RunnerText => {
                parse_runner_text(&to_runner_text(&root))
                    .map_err(|e| SimError::RunnerText(e.to_string()))?
                    .root
            }
        };
        Ok(Observation::new(Screen {
            tree_cut: false,
            app_bundle_id: self.top_bundle(),
            app_name: name,
            size: screen_size(self.look()),
            root,
            keyboard_visible: r.keyboard,
            orientation: Orientation::Portrait,
        }))
    }

    /// The phone's state for assertions.
    pub fn snapshot(&self) -> SimSnapshot {
        let (bundle_id, screen, alert) = self.fg().map_or_else(Default::default, |a| {
            (
                a.bundle_id().to_owned(),
                a.screen_name().to_owned(),
                a.alert.as_ref().map(|x| x.id.clone()),
            )
        });
        SimSnapshot {
            app: self.foreground.clone(),
            bundle_id,
            screen,
            alert,
            now_ms: self.now_ms,
            states: self
                .apps
                .iter()
                .map(|(k, v)| (k.clone(), v.state.clone()))
                .collect(),
            acts: self.act_count,
            locked: self.lock.locked,
        }
    }

    // ---------------------------------------------------------------------------------
    // Runner commands.
    // ---------------------------------------------------------------------------------

    /// One runner command as the shell sees it: carried out and answered, or without an
    /// answer (`crate::faults::NoAnswer`): then the shell has waited, and nobody knows.
    pub fn act(&mut self, cmd: &RunnerCommand) -> ActOutcome {
        let n = self.act_count;
        self.act_count += 1;
        let silent = self.faults.no_answer.iter().find(|f| f.act == n).copied();
        let Some(silent) = silent else {
            return self.carry_out(n, cmd);
        };
        let sent = self.now_ms;
        let note = match silent.done_after_ms {
            Some(ms) if ms <= ANSWER_TIMEOUT_MS => self.carry_out(n, cmd).note,
            Some(ms) => {
                self.late.push((sent.saturating_add(ms), cmd.clone()));
                format!("{}: carried out {ms} ms after it was sent", cmd.name())
            }
            None => format!("{}: never carried out", cmd.name()),
        };
        // The wait for the answer; a `Wait` has used up part of it.
        let waited = self.now_ms.saturating_sub(sent);
        self.advance(ANSWER_TIMEOUT_MS.saturating_sub(waited));
        ActOutcome {
            result: RunnerResult::unanswered("the runner did not answer in time"),
            note: format!("NO ANSWER: {note}"),
        }
    }

    /// Carries out one runner command, the `n`-th. While locked every command is refused with
    /// `RunnerResult::device_locked` and nothing happens.
    fn carry_out(&mut self, n: usize, cmd: &RunnerCommand) -> ActOutcome {
        self.apply_schedule();
        self.run_timers();
        if !self.lock.locked {
            let due = self
                .faults
                .locks
                .iter()
                .enumerate()
                .find(|(i, l)| !self.lock.fired.contains(i) && l.before_act == Some(n));
            if let Some((i, spec)) = due {
                let after = spec.unlock_after_ms;
                self.lock.fired.insert(i);
                self.lock_now(after);
            }
        }
        if self.lock.locked {
            self.lock.refused += 1;
            return ActOutcome {
                note: format!("REFUSED: {}: the phone is locked", cmd.name()),
                result: RunnerResult::device_locked(),
            };
        }
        // The shell's front-app check (stale-screen guard, layer 2): a gesture or typing
        // that expects another app in front is refused, nothing happens.
        let front = self.top_bundle();
        if cmd.expect().is_some_and(|e| !e.matches(&front)) {
            self.stale_refusals += 1;
            return ActOutcome {
                note: format!("REFUSED: {}: {front} is in front", cmd.name()),
                result: RunnerResult::stale(&front),
            };
        }
        // The shell's banner gate: no gesture while a notification banner is up. The runner
        // waits for it to go and answers that nothing was carried out either way.
        let gesture = !matches!(
            cmd,
            RunnerCommand::PressKey { key: Key::Home, .. }
                | RunnerCommand::LaunchApp { .. }
                | RunnerCommand::OpenUrl { .. }
                | RunnerCommand::Wait { .. }
        );
        if let (true, true, Some(until)) = (gesture, self.banner_up(), self.banner_until) {
            let wait = until.saturating_sub(self.now_ms).min(BANNER_WAIT_MS);
            self.advance(wait);
            self.stale_refusals += 1;
            let failure = if self.banner_up() {
                RunnerFailure::BannerStays
            } else {
                RunnerFailure::Stale
            };
            return ActOutcome {
                note: format!("REFUSED: {}: a notification banner was up", cmd.name()),
                result: RunnerResult {
                    ok: false,
                    error: Some(
                        "not carried out: a notification banner was up; the gesture was not carried out"
                            .to_owned(),
                    ),
                    failure: Some(failure),
                },
            };
        }
        if !self.lock.observed {
            self.lock.stale_acts += 1;
        }
        if self.sheet.is_some() && !matches!(cmd, RunnerCommand::Wait { .. }) {
            self.sheet_acts += 1;
            return good(format!("{}: reached the system's sheet", cmd.name()));
        }
        if self.fail_acts.remove(&n) {
            return fail(format!("{}: injected runner failure", cmd.name()));
        }
        match cmd {
            RunnerCommand::Tap { x, y, .. } => self.tap(Point::new(*x, *y)),
            RunnerCommand::LongPress { x, y, .. } => self.hold(Point::new(*x, *y)),
            RunnerCommand::Swipe { from, to, .. } => self.swipe(*from, *to),
            RunnerCommand::TypeText { text, .. } => self.type_text(text, true),
            RunnerCommand::PressKey { key, .. } => self.press_key(*key),
            RunnerCommand::TouchKey { key, x, y, .. } => self.touch_key(key, Point::new(*x, *y)),
            RunnerCommand::LaunchApp { bundle_id } => {
                let found = self.apps.values().find_map(|a| {
                    let twin = a.def.twin.as_ref().filter(|t| t.bundle_id == *bundle_id);
                    let own = (a.def.bundle_id == *bundle_id).then_some(&a.def.id);
                    own.or(twin.map(|t| &t.id)).cloned()
                });
                match found {
                    Some(id) => {
                        self.bring_to_front(&id, &mut Vec::new(), 0);
                        good(format!("launched {id}"))
                    }
                    None => {
                        not_installed(format!("no app with bundle id {bundle_id} is installed"))
                    }
                }
            }
            RunnerCommand::OpenUrl { url } => {
                let found = self
                    .apps
                    .values()
                    .find(|a| a.def.url_prefixes.iter().any(|p| url.starts_with(p)))
                    .map(|a| a.def.id.clone());
                match found {
                    Some(id) => {
                        self.bring_to_front(&id, &mut Vec::new(), 0);
                        self.open_address(&id, url);
                        good(format!("opened {url} in {id}"))
                    }
                    None => fail(format!("no app handles {url}")),
                }
            }
            RunnerCommand::Wait { ms } => {
                self.advance(*ms);
                good(format!("waited {ms} ms"))
            }
        }
    }

    /// Touching and holding: the element's own effects (`on_hold`, a menu), else what a tap
    /// does, since iOS acts when the finger leaves a control, however long it was down. A link
    /// of a page and a key do something else then (a preview, other letters) that is not
    /// simulated, and nothing is held in the plain look.
    fn hold(&mut self, p: Point) -> ActOutcome {
        let hit = self
            .render_fg()
            .and_then(|r| r.hits.into_iter().rev().find(|h| h.frame.contains(p)));
        let what = hit
            .as_ref()
            .map_or_else(|| "empty space".to_owned(), |h| h.describe());
        let at = format!("long press at ({:.0}, {:.0}) on {what}", p.x, p.y);
        let Some(hit) = hit.filter(|h| {
            self.look() == Look::Ios26
                && h.enabled
                && h.action == HitAction::Effects
                && h.role != jarvis_proto::Role::Link
        }) else {
            return good(format!("{at}: no effect"));
        };
        if hit.on_hold.is_empty() {
            return self.tap(p);
        }
        self.touched = hit.frame;
        let mut notes = Vec::new();
        let app = self.foreground.clone();
        self.run_effects(&app, &hit.on_hold, &hit.scope, &mut notes, 0);
        good(format!("{at}: {}", notes.join("; ")))
    }

    fn tap(&mut self, p: Point) -> ActOutcome {
        let Some(r) = self.render_fg() else {
            return fail("no foreground app".to_owned());
        };
        let Some(hit) = r.hits.iter().rev().find(|h| h.frame.contains(p)).cloned() else {
            return good(format!("tap at ({:.0}, {:.0}): nothing there", p.x, p.y));
        };
        let at = format!("tap at ({:.0}, {:.0}) on {}", p.x, p.y, hit.describe());
        if !hit.enabled {
            return good(format!("{at}: disabled, no effect"));
        }
        match &hit.action {
            HitAction::Swallow => good(format!("{at}: absorbed, no effect")),
            HitAction::Key(k) => {
                let note = match k.as_str() {
                    "shift" | "numbers" | "letters" => "other keys".to_owned(),
                    k => self.key_label(k),
                };
                if let Some(rt) = self.apps.get_mut(&self.foreground) {
                    rt.page = rt.page.after(k);
                }
                if k != "shift" {
                    self.turn_keys(false);
                }
                good(format!("{at}: {note}"))
            }
            HitAction::Offer(i) => {
                let note = self.use_offer(*i);
                good(format!("{at}: {note}"))
            }
            HitAction::Effects => {
                if let Some(bind) = &hit.bind {
                    let text = self.held(bind);
                    let lines = hit.role == jarvis_proto::Role::TextView;
                    self.caret = Some(caret_at(&text, hit.frame, lines, p));
                    self.focus.clone_from(&hit.key);
                    self.turn_keys(true);
                    self.reveal_focus();
                }
                self.touched = hit.frame;
                let mut notes = Vec::new();
                let app = self.foreground.clone();
                self.run_effects(&app, &hit.on_tap, &hit.scope, &mut notes, 0);
                let tail = if notes.is_empty() {
                    if hit.bind.is_some() {
                        "focused".to_owned()
                    } else {
                        "no effect".to_owned()
                    }
                } else {
                    notes.join("; ")
                };
                good(format!("{at}: {tail}"))
            }
        }
    }

    /// Touches the key `name` at `p` only while it lies there, as the runner does.
    fn touch_key(&mut self, name: &str, p: Point) -> ActOutcome {
        let there = self
            .render_fg()
            .and_then(|r| r.hits.into_iter().rev().find(|h| h.frame.contains(p)));
        let is_it = |h: &crate::engine::Hit| match &h.action {
            HitAction::Key(k) if k == "numbers" || k == "letters" => name == "more",
            HitAction::Key(k) => name == k,
            _ => false,
        };
        if there.as_ref().is_some_and(is_it) {
            return self.tap(p);
        }
        self.stale_refusals += 1;
        let what = there.map_or_else(|| "nothing".to_owned(), |h| h.describe());
        ActOutcome {
            note: format!("REFUSED: touch_key: {what} is there, not the key {name:?}"),
            result: RunnerResult::key_gone(),
        }
    }

    /// The letters the keyboard shows once a text was changed or an input got the focus
    /// (`fresh`): capitals where the input begins a word or a sentence with one. The numbers
    /// stay while the same input has the focus.
    fn turn_keys(&mut self, fresh: bool) {
        let Some(hit) = self.focused_hit() else {
            return;
        };
        let text = hit
            .bind
            .as_deref()
            .map_or_else(String::new, |b| self.held(b));
        let before: String = match self.caret {
            Some(at) => text.chars().take(at).collect(),
            None => text,
        };
        let page = if hit.input.wants_capital(&before) {
            KeyPage::Capitals
        } else {
            KeyPage::Letters
        };
        if let Some(rt) = self.apps.get_mut(&self.foreground) {
            if fresh || rt.page != KeyPage::Numbers {
                rt.page = page;
            }
        }
    }

    /// Shows the page an address names: the app's state variable `address` becomes the URL
    /// without its scheme, and its `open_url` screen (if it has one) decides what to show.
    fn open_address(&mut self, id: &str, url: &str) {
        let bare = url
            .split_once("://")
            .map_or(url, |(_, rest)| rest)
            .trim_end_matches('/')
            .to_owned();
        let Some(rt) = self.apps.get_mut(id) else {
            return;
        };
        if rt.def.look == Look::Ios26 && rt.def.screens.contains_key("open_url") {
            set_path(&mut rt.state, "address", Value::String(bare));
            self.run_effects(
                id,
                &[Effect::Goto {
                    screen: "open_url".to_owned(),
                    replace: false,
                    reset: false,
                }],
                &Value::Null,
                &mut Vec::new(),
                0,
            );
        }
    }

    /// iOS scrolls a focused input clear of the keyboard (iOS 26 look only).
    fn reveal_focus(&mut self) {
        if self.look() != Look::Ios26 {
            return;
        }
        let Some(r) = self.render_fg() else { return };
        let Some(hit) = r
            .hits
            .iter()
            .rev()
            .find(|h| h.bind.is_some() && h.key == self.focus)
        else {
            return;
        };
        let web = self
            .fg()
            .and_then(|rt| rt.def.screens.get(rt.screen_name()))
            .is_some_and(|s| s.web.is_some());
        let by = ios26::clear_of_keyboard(hit.frame, web);
        let region = r
            .scrolls
            .iter()
            .rev()
            .find(|s| s.frame.contains(hit.frame.center()));
        if let (true, Some(region)) = (by > 0.0, region) {
            let max = (region.content_h - region.frame.height).max(0.0);
            let to = (region.offset + by).clamp(0.0, max);
            let key = region.key.clone();
            if let Some(rt) = self.apps.get_mut(&self.foreground) {
                rt.scroll.insert(key, to);
            }
        }
    }

    /// A vertical drag on a picker wheel turns it by whole rows.
    fn turn_wheel(&mut self, wheel: &crate::engine::Wheel, dy: f64) -> ActOutcome {
        let Some(rt) = self.apps.get_mut(&self.foreground) else {
            return fail("no foreground app".to_owned());
        };
        let n = i64::try_from(wheel.options.len()).unwrap_or(0);
        if n == 0 {
            return good("swipe: the wheel is empty".to_owned());
        }
        let now = display(&get_path(&rt.state, &wheel.var));
        let at = wheel
            .options
            .iter()
            .position(|o| *o == now)
            .and_then(|i| i64::try_from(i).ok())
            .unwrap_or(0);
        // A drag is a few hundred points at most.
        #[allow(clippy::cast_possible_truncation)]
        let rows = (dy / ios26::WHEEL_ROW).round() as i64;
        // A short wheel (AM/PM) stops at its ends, the others go round.
        let to = if n <= 2 {
            (at + rows).clamp(0, n - 1)
        } else {
            (at + rows).rem_euclid(n)
        };
        let value = usize::try_from(to)
            .ok()
            .and_then(|i| wheel.options.get(i))
            .cloned()
            .unwrap_or_default();
        let note = format!("wheel {}: {now} -> {value}", wheel.var);
        set_path(&mut rt.state, &wheel.var, Value::String(value));
        good(note)
    }

    /// A sideways swipe on the home screen turns its pages. Behind the last one is the App
    /// Library, which the runner reports without any content
    /// (`ios27/p15-springboard-06-app-library-runner`).
    fn turn_home_page(&mut self, travel: f64) -> Option<ActOutcome> {
        let rt = self.apps.get_mut(&self.foreground)?;
        let pages = get_path(&rt.state, "pages").as_array().map(Vec::len)?;
        let page = usize::try_from(get_path(&rt.state, "page").as_u64().unwrap_or(0)).ok()?;
        if travel > 0.0 && page + 1 >= pages && self.apps.contains_key(ios26::ELSEWHERE) {
            self.bring_to_front(ios26::ELSEWHERE, &mut Vec::new(), 0);
            return Some(good("the App Library".to_owned()));
        }
        let rt = self.apps.get_mut(&self.foreground)?;
        let to = if travel > 0.0 {
            (page + 1).min(pages.saturating_sub(1))
        } else {
            page.saturating_sub(1)
        };
        set_path(&mut rt.state, "page", Value::from(to));
        Some(good(format!("home page {} -> {}", page + 1, to + 1)))
    }

    fn swipe(&mut self, from: Point, to: Point) -> ActOutcome {
        let Some(r) = self.render_fg() else {
            return fail("no foreground app".to_owned());
        };
        // A drag beside a menu closes it.
        if self.close_menu() {
            return good("swipe: the menu closed".to_owned());
        }
        let dy = from.y - to.y;
        if dy.abs() < (from.x - to.x).abs() {
            return self.row_swipe(&r, from, to);
        }
        // Down on the Home Screen: the system's search.
        if dy <= -40.0 && self.foreground == HOME_APP && self.look() == Look::Ios26 {
            let mut notes = Vec::new();
            self.run_effects(
                HOME_APP,
                &[ios26::open_search()],
                &Value::Null,
                &mut notes,
                0,
            );
            return good(format!("swipe down: {}", notes.join("; ")));
        }
        let alert = self.fg().is_some_and(|a| a.alert.is_some());
        if let (false, Some(w)) = (
            alert,
            r.wheels.iter().rev().find(|w| w.frame.contains(from)),
        ) {
            return self.turn_wheel(&w.clone(), dy);
        }
        let Some(region) = r.scrolls.iter().rev().find(|s| s.frame.contains(from)) else {
            return good("swipe: nothing scrollable under the finger".to_owned());
        };
        if alert {
            return good("swipe: blocked by an alert".to_owned());
        }
        let max = (region.content_h - region.frame.height).max(0.0);
        let rt = match self.apps.get_mut(&self.foreground) {
            Some(rt) => rt,
            None => return fail("no foreground app".to_owned()),
        };
        let cur = region.offset.clamp(0.0, max);
        let next = (cur + dy).clamp(0.0, max);
        rt.scroll.insert(region.key.clone(), next);
        let mut note = if (next - cur).abs() < f64::EPSILON {
            format!("scroll: already at the end (offset {cur:.0})")
        } else {
            format!("scroll: offset {cur:.0} -> {next:.0} of {max:.0}")
        };
        if dy > 0.0 && next >= max && !region.on_end.is_empty() {
            let mut notes = Vec::new();
            let app = self.foreground.clone();
            self.run_effects(&app, &region.on_end, &region.scope, &mut notes, 0);
            if !notes.is_empty() {
                note = format!("{note}; at the end: {}", notes.join("; "));
            }
        }
        good(note)
    }

    /// A horizontal swipe: on a row with swipe actions ([`crate::app::ElementDef::reveal`])
    /// it reveals, closes or full-swipes the row by the shares measured on iOS 26.5 (Mac runs
    /// 154 and 161): from rest a leftward drag of 40 pt reveals and one of 0.60 of the row
    /// or more is a full swipe; once revealed a leftward drag of 0.45 of the row or more
    /// (0.30 with two actions) is a full swipe, a shorter one leaves it revealed, and a
    /// rightward drag closes it. Anywhere else: no effect.
    fn row_swipe(&mut self, r: &Rendered, from: Point, to: Point) -> ActOutcome {
        let Some(row) = r
            .rows
            .iter()
            .rev()
            .find(|w| w.frame.contains(from))
            .cloned()
        else {
            return self
                .turn_home_page(from.x - to.x)
                .unwrap_or_else(|| good("horizontal swipe: no effect".to_owned()));
        };
        if self.fg().is_some_and(|a| a.alert.is_some()) {
            return good("swipe: blocked by an alert".to_owned());
        }
        let travel = from.x - to.x;
        let full_share = match (row.revealed, row.actions) {
            (false, _) => 0.60,
            (true, n) if n >= 2 => 0.30,
            (true, _) => 0.45,
        };
        let set = |v: bool| Effect::Set {
            var: row.var.clone(),
            value: Value::Bool(v),
        };
        let (effects, what) = if travel >= full_share * row.width {
            let mut e = vec![set(false)];
            e.extend(row.on_full_swipe.iter().cloned());
            (e, "full swipe")
        } else if travel >= 40.0 && !row.revealed {
            (vec![set(true)], "actions revealed")
        } else if travel < 0.0 && row.revealed {
            (vec![set(false)], "actions closed")
        } else {
            return good(format!(
                "row swipe of {:.0} pt: no change ({})",
                travel.abs(),
                if row.revealed {
                    "still revealed"
                } else {
                    "at rest"
                }
            ));
        };
        let mut notes = Vec::new();
        let app = self.foreground.clone();
        self.run_effects(&app, &effects, &row.scope, &mut notes, 0);
        good(format!("row swipe of {:.0} pt: {what}", travel.abs()))
    }

    fn focused_hit(&self) -> Option<crate::engine::Hit> {
        let focus = self.focus.as_deref()?;
        self.render_fg()?
            .hits
            .into_iter()
            .rev()
            .find(|h| h.bind.is_some() && h.key.as_deref() == Some(focus))
    }

    /// The text of the input that edits the state variable `bind`.
    fn held(&self, bind: &str) -> String {
        self.fg()
            .map(|rt| display(&get_path(&rt.state, bind)))
            .unwrap_or_default()
    }

    /// Changes the text of the focused input `hit` at the caret. An input that is full now
    /// runs its effects (true: the keyboard may be somewhere else then).
    fn edit(
        &mut self,
        hit: &crate::engine::Hit,
        notes: &mut Vec<String>,
        change: impl FnOnce(&InputDef, &str, usize) -> (String, usize),
    ) -> bool {
        let Some(bind) = &hit.bind else {
            return false;
        };
        let before = self.held(bind);
        let len = before.chars().count();
        let at = self.caret.map_or(len, |c| c.min(len));
        let (after, caret) = change(&hit.input, &before, at);
        self.caret = (caret < after.chars().count()).then_some(caret);
        let full = |text: &str| hit.input.max.is_some_and(|m| hit.input.held(text) >= m);
        let filled = !full(&before) && full(&after);
        if let Some(rt) = self.apps.get_mut(&self.foreground) {
            set_path(&mut rt.state, bind, Value::String(after));
        }
        if filled {
            let app = self.foreground.clone();
            self.run_effects(&app, &hit.input.on_full, &hit.scope, notes, 0);
        }
        filled
    }

    /// Types into the focused field; `agent` typing is subject to dropped characters.
    fn type_text(&mut self, text: &str, agent: bool) -> ActOutcome {
        let Some(hit) = self.focused_hit() else {
            return fail("no text field has keyboard focus".to_owned());
        };
        let n = self.lock.typed;
        if agent {
            self.lock.typed += 1;
        }
        let secure = hit.role == jarvis_proto::Role::SecureTextField;
        let t = match (self.faults.cut_typing, self.faults.drop_chars) {
            (Some(c), _) if agent && n < c.times => text.chars().take(c.after).collect(),
            (_, Some(d)) if agent && n < d.times => d.apply(text),
            _ if agent && !secure => self.autocorrect(text),
            _ => text.to_owned(),
        };
        let mut notes = Vec::new();
        let mut to = Some(hit.clone());
        for c in t.chars() {
            let Some(input) = &to else { break };
            if self.edit(input, &mut notes, |i, text, at| i.insert(text, at, c)) {
                to = self.focused_hit();
            }
        }
        let shown = if secure {
            format!("{} characters", text.chars().count())
        } else if t != text {
            format!("\"{text}\" but \"{t}\" arrived")
        } else {
            format!("\"{text}\"")
        };
        notes.insert(0, format!("typed {shown} into {}", hit.describe()));
        self.turn_keys(false);
        good(notes.join("; "))
    }

    /// What the keyboard makes of typed text: every word the faults list a correction for is
    /// replaced when something follows it, once (iOS leaves a word alone that was typed again
    /// after its correction was undone).
    fn autocorrect(&mut self, text: &str) -> String {
        let mut out = text.to_owned();
        for c in &self.faults.autocorrect {
            let Some(at) = out.find(&c.from) else {
                continue;
            };
            let after = out.get(at + c.from.len()..).unwrap_or_default();
            let ends = after.chars().next().is_some_and(|x| !x.is_alphanumeric());
            if ends && self.corrected.insert(c.from.clone()) {
                out.replace_range(at..at + c.from.len(), &c.to);
            }
        }
        out
    }

    /// The owner types `text` on the phone themselves: into the first secure field on the
    /// screen (where the agent hands over), else into the focused field.
    pub fn owner_types(&mut self, text: &str) -> ActOutcome {
        let Some(r) = self.render_fg() else {
            return fail("no foreground app".to_owned());
        };
        let secure = r.hits.iter().find(|h| {
            h.bind.is_some() && h.enabled && h.role == jarvis_proto::Role::SecureTextField
        });
        if let Some(h) = secure {
            self.focus.clone_from(&h.key);
            self.caret = None;
        }
        self.type_text(text, false)
    }

    fn key_label(&mut self, label: &str) -> String {
        let Some(hit) = self.focused_hit() else {
            return "no focused field".to_owned();
        };
        let mut notes = Vec::new();
        match label {
            "delete" => {
                self.edit(&hit, &mut notes, |input, text, at| input.delete(text, at));
                "deleted a character".to_owned()
            }
            "return" => {
                let app = self.foreground.clone();
                if self.look() == Look::Ios26 {
                    if hit.role == jarvis_proto::Role::TextView && hit.on_submit.is_empty() {
                        self.edit(&hit, &mut notes, |input, text, at| {
                            input.insert(text, at, '\n')
                        });
                        return "return; a new line".to_owned();
                    }
                    // A single-line input gives the keyboard back.
                    self.focus = None;
                    notes.push("keyboard gone".to_owned());
                }
                self.run_effects(&app, &hit.on_submit, &hit.scope, &mut notes, 0);
                format!("return; {}", notes.join("; "))
            }
            other => {
                let keys = if other == "space" { " " } else { other };
                self.edit(&hit, &mut notes, |input, text, at| {
                    keys.chars().fold((text.to_owned(), at), |(text, at), c| {
                        input.insert(&text, at, c)
                    })
                });
                format!("typed {keys:?}")
            }
        }
    }

    fn press_key(&mut self, key: Key) -> ActOutcome {
        match key {
            Key::Home => {
                self.close_menu();
                // Pressed on the Home Screen itself it goes to the first page.
                let ios26 = self.foreground == HOME_APP && self.look() == Look::Ios26;
                if let Some(rt) = self.apps.get_mut(HOME_APP).filter(|_| ios26) {
                    set_path(&mut rt.state, "page", Value::from(0));
                }
                self.foreground = HOME_APP.to_owned();
                self.focus = None;
                good("home".to_owned())
            }
            Key::Return => good(self.key_label("return")),
            Key::Delete => {
                let note = self.key_label("delete");
                self.turn_keys(false);
                good(note)
            }
            Key::Space => good(self.key_label("space")),
            Key::Tab | Key::Escape => good(format!("{key:?}: no effect")),
        }
    }

    // ---------------------------------------------------------------------------------
    // Effects.
    // ---------------------------------------------------------------------------------

    fn run_effects(
        &mut self,
        app: &str,
        effects: &[Effect],
        scope: &Value,
        notes: &mut Vec<String>,
        depth: usize,
    ) {
        if depth > MAX_EFFECT_DEPTH {
            notes.push("effects nested too deeply".to_owned());
            return;
        }
        for eff in effects {
            let Some(rt) = self.apps.get_mut(app) else {
                return;
            };
            let env_text = |t: &str, rt: &AppRuntime| {
                render_string(t, &Env::new().with(scope).with(&rt.state))
            };
            match eff {
                Effect::Goto {
                    screen,
                    replace,
                    reset,
                } => {
                    let screen = &env_text(screen, rt);
                    if !rt.def.screens.contains_key(screen) {
                        notes.push(format!("no screen {screen}"));
                        continue;
                    }
                    if *reset {
                        rt.nav.clear();
                    } else if *replace {
                        rt.nav.pop();
                    }
                    rt.nav.push(screen.clone());
                    rt.alert = None;
                    self.focus = None;
                    notes.push(format!("goto {screen}"));
                    if rt.def.look == Look::Ios26 {
                        // A pushed screen is a new one: it opens at its start.
                        let prefix = format!("{screen}/");
                        rt.scroll.retain(|k, _| !k.starts_with(&prefix));
                    }
                    let enter = rt
                        .def
                        .screens
                        .get(screen)
                        .map(|s| s.on_enter.clone())
                        .unwrap_or_default();
                    self.run_effects(app, &enter, scope, notes, depth + 1);
                }
                Effect::Back => {
                    if rt.nav.len() > 1 {
                        rt.nav.pop();
                    }
                    self.focus = None;
                    notes.push("back".to_owned());
                }
                Effect::Set { var, value } => {
                    let path = env_text(var, rt);
                    let v = render_json(value, &Env::new().with(scope).with(&rt.state));
                    notes.push(format!("{path} = {}", display(&v)));
                    set_path(&mut rt.state, &path, v);
                }
                Effect::Toggle { var } => {
                    let path = env_text(var, rt);
                    let now = !truthy(&get_path(&rt.state, &path));
                    notes.push(format!("{path} = {now}"));
                    set_path(&mut rt.state, &path, Value::Bool(now));
                }
                Effect::Add { var, by } => {
                    let path = env_text(var, rt);
                    let by = render_json(by, &Env::new().with(scope).with(&rt.state));
                    let sum = get_path(&rt.state, &path).as_f64().unwrap_or(0.0)
                        + by.as_f64()
                            .or_else(|| display(&by).parse().ok())
                            .unwrap_or(0.0);
                    set_path(&mut rt.state, &path, number(sum));
                    notes.push(format!("{path} += {}", display(&by)));
                }
                Effect::Append { to, value, by } => {
                    let path = env_text(to, rt);
                    let v = render_json(value, &Env::new().with(scope).with(&rt.state));
                    notes.push(format!("{path} += {}", display(&v)));
                    if get_path(&rt.state, &path).is_null() {
                        set_path(&mut rt.state, &path, Value::Array(Vec::new()));
                    }
                    if let Some(Value::Array(a)) = path_mut(&mut rt.state, &path) {
                        insert(a, v, by.as_deref());
                    }
                }
                Effect::Remove { from, index } => {
                    let path = env_text(from, rt);
                    let ix = render_json(index, &Env::new().with(scope).with(&rt.state));
                    let ix = ix.as_u64().and_then(|n| usize::try_from(n).ok());
                    if let (Some(ix), Some(Value::Array(a))) = (ix, path_mut(&mut rt.state, &path))
                    {
                        if ix < a.len() {
                            a.remove(ix);
                            notes.push(format!("removed {path}[{ix}]"));
                        }
                    }
                }
                Effect::Alert { id } => {
                    rt.alert = Some(ActiveAlert {
                        id: id.clone(),
                        scope: scope.clone(),
                        at: self.touched,
                    });
                    self.focus = None;
                    notes.push(format!("alert {id}"));
                }
                Effect::Dismiss => {
                    rt.alert = None;
                    notes.push("dismissed alert".to_owned());
                }
                Effect::Sheet {
                    owner,
                    confirmed,
                    cancelled,
                } => {
                    self.sheet = Some(ActiveSheet {
                        owner: owner.clone(),
                        app: app.to_owned(),
                        confirmed: confirmed.clone(),
                        cancelled: cancelled.clone(),
                    });
                    notes.push(format!("the sheet of {owner} came up"));
                }
                Effect::Launch {
                    app: target,
                    with,
                    then,
                } => {
                    let target = &env_text(target, rt);
                    let mut inside = scope.as_object().cloned().unwrap_or_default();
                    for (name, value) in with {
                        let v = render_json(value, &Env::new().with(scope).with(&rt.state));
                        inside.insert(name.clone(), v);
                    }
                    if self.app_called(target).is_some() {
                        notes.push(format!("launched {target}"));
                        self.bring_to_front(target, notes, depth);
                        let to = self.foreground.clone();
                        self.run_effects(&to, then, &Value::Object(inside), notes, depth + 1);
                    } else {
                        notes.push(format!("cannot launch unknown app {target}"));
                    }
                }
                Effect::Focus { id } => {
                    let id = env_text(id, rt);
                    self.caret = None;
                    if id.is_empty() {
                        notes.push("the keyboard goes away".to_owned());
                        self.focus = None;
                    } else {
                        notes.push(format!("the keyboard goes to {id}"));
                        self.focus = Some(id);
                        self.turn_keys(true);
                        self.reveal_focus();
                    }
                }
                Effect::After { ms, then } => {
                    notes.push(format!("in {ms} ms: {} effects", then.len()));
                    self.timers.push(Timer {
                        due: self.now_ms.saturating_add(*ms),
                        app: app.to_owned(),
                        effects: then.clone(),
                        scope: scope.clone(),
                    });
                }
                Effect::Banner { ms } => {
                    self.banner_until = Some(self.now_ms.saturating_add(*ms));
                    notes.push(format!("a notification banner for {ms} ms"));
                }
                Effect::If {
                    cond,
                    then,
                    otherwise,
                } => {
                    let yes =
                        eval_bool(cond, &Env::new().with(scope).with(&rt.state)).unwrap_or(false);
                    let branch = if yes { then } else { otherwise };
                    self.run_effects(app, branch, scope, notes, depth + 1);
                }
            }
        }
    }
}

fn good(note: String) -> ActOutcome {
    ActOutcome {
        result: RunnerResult::ok(),
        note,
    }
}

fn not_installed(error: String) -> ActOutcome {
    ActOutcome {
        note: format!("FAILED: {error}"),
        result: RunnerResult::not_installed(error),
    }
}

fn fail(error: String) -> ActOutcome {
    ActOutcome {
        note: format!("FAILED: {error}"),
        result: RunnerResult::err(error),
    }
}
