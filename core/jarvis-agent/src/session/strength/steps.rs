//! The checks of a session that stand behind another check, each asked by itself: what is
//! looked at again between the owner's yes and the tap, what a lock or a silent phone
//! leaves behind, and what the history says about it.

use super::super::*;
use super::typing;
use jarvis_memory::{Flow, FlowAction, FlowStep};
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{Policy, Role, RunnerResult, Screen, Tier, UiNode};

pub(super) const SHOP: &str = "com.example.shop";
const HOME: &str = "com.apple.springboard";
pub(super) const TAP: Action = Action::Tap { element: 1 };

/// A page of `app` with these controls.
pub(super) fn page(app: &str, controls: Vec<UiNode>) -> Screen {
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(controls);
    screen(app, "Shop", root, false)
}

pub(super) fn row(role: Role, label: &str, at: u32) -> UiNode {
    let y = 100.0 + 60.0 * f64::from(at);
    node(role, label, rect(16.0, y, 361.0, 44.0))
}

pub(super) fn button(label: &str, at: u32) -> UiNode {
    row(Role::Button, label, at)
}

pub(super) fn see(s: &mut Session, screen: Screen) {
    s.ingest(Observation::new(screen));
}

/// A session set up like this that looks at `screen`.
pub(super) fn at_with(config: SessionConfig, screen: Screen) -> Session {
    let task = TaskSpec::new("t", "Order the tickets");
    let mut s = Session::new(config, task, MemoryStore::new());
    see(&mut s, screen);
    s
}

/// A session that looks at `screen`, for an owner who does not ask about each new app.
pub(super) fn at(screen: Screen) -> Session {
    let config = SessionConfig {
        policy: Policy {
            first_use_approval: false,
            ..Policy::default()
        },
        ..SessionConfig::default()
    };
    at_with(config, screen)
}

/// `action` on the screen in front, which has to be asked about: the step and the question.
fn asked(s: &Session, action: &Action) -> (Pending, ConfirmRequest) {
    match s.prepare(action, Source::Model) {
        Ok(Prepared::Confirm(step, request)) => (step, request),
        _ => panic!("{action:?} was not asked about"),
    }
}

fn notes_app() -> FlowContext {
    FlowContext::app("com.apple.mobilenotes")
}

/// The look after the owner's answer about `step`, asked where the places were those of the
/// screen in front.
pub(super) fn after(
    s: &Session,
    step: &Pending,
    approved: Option<&ConfirmRequest>,
) -> ApprovalLook {
    ApprovalLook {
        pending: Box::new(step.clone()),
        approved: approved.cloned(),
        on: s.places.every(),
        asks_next: None,
        activated: false,
        settled: false,
    }
}

/// Whether the approved step would run on the screen in front.
fn goes(s: &Session, step: &Pending, request: &ConfirmRequest) -> bool {
    s.recheck_approved(&after(s, step, Some(request))).is_some()
}

/// The owner said yes to one button on one screen. An unchanged screen is not enough: the
/// button comes from the same place in the tree, and the question would be the same one.
#[test]
fn a_yes_is_for_the_button_that_was_asked_about() {
    let s = at(page(
        SHOP,
        vec![button("Place order", 0), button("Place order", 1)],
    ));
    let (step, request) = asked(&s, &TAP);
    assert_eq!(request.category, RiskCategory::Purchase);
    assert!(goes(&s, &step, &request));
    assert!(
        s.recheck_approved(&after(&s, &step, None)).is_none(),
        "no yes at all"
    );
    // FLO-5: the same screen, but its places are no longer the ones the question named.
    let elsewhere = ApprovalLook {
        on: vec![notes_app()],
        ..after(&s, &step, Some(&request))
    };
    assert!(s.recheck_approved(&elsewhere).is_none(), "other places");

    let twin = Pending {
        before_target_source: step.before_target_source.map(|n| n + 1),
        ..step.clone()
    };
    assert!(!goes(&s, &twin, &request), "another button with that name");
    let other = ConfirmRequest {
        summary: "Tap \"Like\"".into(),
        ..request.clone()
    };
    assert!(!goes(&s, &step, &other), "another question");
    let kind = ConfirmRequest {
        category: RiskCategory::SendMessage,
        ..request
    };
    assert!(!goes(&s, &step, &kind), "a yes to something else");
}

/// An owner who lets Jarvis send is still asked when what it read in one app could reach
/// another one. That yes is for this very question; it is no yes to sending once the owner
/// wants to be asked before that.
#[test]
fn a_yes_to_passing_on_is_no_yes_to_sending() {
    let mut s = at(page("com.example.chat", vec![button("Send", 0)]));
    s.config
        .policy
        .confirm
        .retain(|c| *c != RiskCategory::SendMessage);
    s.confine.read(notes_app());
    let (step, request) = asked(&s, &TAP);
    assert!(step.flow.as_ref().is_some_and(|f| f.only));
    assert!(goes(&s, &step, &request));

    let other = ConfirmRequest {
        summary: "Tap \"Like\"".into(),
        ..request.clone()
    };
    assert!(!goes(&s, &step, &other), "another question");
    let kind = ConfirmRequest {
        category: RiskCategory::Payment,
        ..request.clone()
    };
    assert!(!goes(&s, &step, &kind), "a yes to something else");
    s.config.policy.confirm.push(RiskCategory::SendMessage);
    assert!(!goes(&s, &step, &request), "sending itself is asked now");
}

/// A look the owner allowed is not taken once they do not want Jarvis in that app.
#[test]
fn a_look_ends_where_the_owner_said_no() {
    let mut s = at(page(SHOP, vec![button("Like", 0)]));
    s.confine.read(notes_app());
    let (step, request) = asked(&s, &Action::Look);
    assert!(!goes(&s, &step, &request), "the answer was not recorded");
    s.confine
        .allow_into(&[FlowContext::app(SHOP)], &[notes_app()]);
    assert!(goes(&s, &step, &request));
    s.declined_uses.insert(FirstUse::App(SHOP.into()));
    assert!(!goes(&s, &step, &request));
}

/// The owner answered in Jarvis and the Home Screen is in front: the app the question was
/// about comes back once. Not when it is off limits by now.
#[test]
fn an_app_that_is_off_limits_is_not_brought_back() {
    let next = |change: &dyn Fn(&mut Session)| {
        let mut s = at(page(SHOP, vec![button("Place order", 0)]));
        let (step, request) = asked(&s, &TAP);
        let look = after(&s, &step, Some(&request));
        see(&mut s, page(HOME, vec![]));
        change(&mut s);
        let effect = s.act_approved(0, look).into_effect();
        (effect.name(), s.stale_approvals)
    };
    assert_eq!(next(&|_| {}), ("act", 0));
    assert_eq!(
        next(&|s| s.config.policy.denied_apps.push(SHOP.into())),
        ("infer", 1)
    );
    assert_eq!(
        next(&|s| {
            s.declined_uses.insert(FirstUse::App(SHOP.into()));
        }),
        ("infer", 1)
    );
}

/// A step nobody knows the result of is asked about when it is chosen again. It does not
/// become askable by that when it is forbidden, and it is asked under its own name.
#[test]
fn trying_again_does_not_allow_what_is_forbidden() {
    let mut s = at(page(
        SHOP,
        vec![button("Like", 0), button("Place order", 1)],
    ));
    let like = |s: &Session| s.gate_decision(&TAP, &TAP, None);
    let order = Action::Tap { element: 2 };
    let ordering = |s: &Session| s.gate_decision(&order, &order, None);
    let Decision::Confirm(question) = ordering(&s) else {
        panic!("an order is asked about");
    };
    s.evidence.tried_unseen(tried(
        &order,
        Stage::Whole,
        RiskCategory::Purchase,
        &s.current.screen,
    ));
    assert_eq!(ordering(&s), Decision::Confirm(question));
    assert_eq!(like(&s), Decision::Allow);
    s.config.policy.confirm.clear();
    assert!(matches!(ordering(&s), Decision::Confirm(r) if r.category == RiskCategory::Purchase));
    s.config.policy.deny_categories = vec![RiskCategory::Purchase];
    assert!(matches!(ordering(&s), Decision::Deny(_)));
}

/// Text that was typed before and may not have arrived is asked about only while its field
/// does not show whether it is there.
#[test]
fn typing_again_is_asked_only_while_the_field_shows_nothing() {
    let asked = |value: Option<&str>| {
        let mut name = row(Role::TextField, "Name", 0);
        name.value = value.map(str::to_owned);
        let mut s = at(page(SHOP, vec![name]));
        let text = Action::Type {
            element: Some(1),
            text: "Order the tickets".into(),
            submit: false,
        };
        let risk = RiskCategory::None;
        s.evidence
            .tried_unseen(tried(&text, Stage::Whole, risk, &s.current.screen));
        s.asked_as_tried(&text, None)
    };
    assert_eq!(asked(None), Some(RiskCategory::Unverified));
    assert_eq!(asked(Some("Order")), None);
}

/// A step is recognised again by what it did and where; Return by its kind alone, for the
/// Send button does the same, and a tool by its name.
#[test]
fn a_step_is_known_again_by_what_it_did() {
    let s = at(page(SHOP, vec![row(Role::TextField, "Name", 0)]));
    let text = |text: &str| Action::Type {
        element: Some(1),
        text: text.into(),
        submit: true,
    };
    let known = |action: &Action, stage: Stage| {
        let t = tried(action, stage, RiskCategory::SendMessage, &s.current.screen);
        (t.key.is_some(), t.app)
    };
    let shop = || SHOP.to_owned();
    assert_eq!(known(&text("hello"), Stage::Typing), (true, shop()));
    assert_eq!(known(&text("hello"), Stage::Return), (false, shop()));
    assert_eq!(known(&text(""), Stage::Whole), (false, shop()));
    let call = Action::CallTool {
        name: "note".into(),
        args: serde_json::json!({"text": "hello"}),
    };
    assert_eq!(known(&call, Stage::Whole), (true, "tool note".to_owned()));
}

fn text_field(value: &str) -> UiNode {
    row(Role::TextField, "Name", 0).with_value(value)
}

fn routine() -> Flow {
    let step = FlowStep::new(SHOP, FlowAction::PressHome);
    Flow::new("order the tickets".into(), SHOP.into(), vec![step])
}

/// "hello" typed into the field "Name" by the model, or by a saved routine: the session
/// that sees it there, on a page that turned to its results, and the step.
fn typed(stage: Stage, saved: bool) -> (Session, Pending) {
    let mut s = at(page(SHOP, vec![text_field("")]));
    let mut step = typing((*s.current.screen).clone(), Some(1), "hello");
    step.described = "type \"hello\"".into();
    step.stage = stage;
    step.before_safe = s.current.safe.clone();
    if saved {
        step.source = Source::Replay;
        s.replay = Some(Replayer::new(routine(), Default::default()));
    }
    let title = text("Results", rect(16.0, 160.0, 200.0, 20.0));
    see(&mut s, page(SHOP, vec![text_field("hello"), title]));
    step.bound = s.current.screen.clone();
    step.bound_safe = s.current.safe.clone();
    (s, step)
}

/// The last line of the history: its result, and whether it is told as a saved step.
pub(super) fn told(s: &Session) -> (String, bool) {
    let last = s.history.recent(1);
    last.first()
        .map_or(("".into(), false), |(_, e)| (e.result.clone(), e.replayed))
}

/// What came of a step that was not answered is seen on the screen it was sent on: for
/// Return that is the one with the text in the field, not the one before the typing.
#[test]
fn return_is_judged_by_the_screen_it_was_pressed_on() {
    let unanswered = |stage: Stage| {
        let (mut s, step) = typed(stage, false);
        s.unknown_result(&step, prompt::RESULT_UNANSWERED, Silence::Runner);
        s.evidence.seen(&s.current.screen, false);
        s.evidence.doubt()
    };
    // The typing changed the field, so it happened; of Return nothing is to be seen.
    assert_eq!(unanswered(Stage::Whole), None);
    assert!(matches!(unanswered(Stage::Return), Some(Doubt::Unknown(_))));

    let change = |stage: Stage| {
        let (mut s, step) = typed(stage, false);
        s.record_unanswered(&step, true);
        told(&s).0
    };
    // The page turned with the text; Return changed nothing after that.
    assert!(change(Stage::Whole).contains("Results"));
    assert!(!change(Stage::Return).contains("Results"));
}

/// The history says which steps a saved routine chose, and a routine ends at a step that
/// did not go as it was saved. The model's own steps are told as its own. A step without an
/// answer may have worked, so it says nothing about the routine; the others count as a miss.
#[test]
fn a_saved_step_is_told_as_one_and_ends_the_routine() {
    type End = fn(&mut Session, &Pending);
    let ends: [(&str, Fit, End); 5] = [
        ("not answered", Fit::Unknown, |s, step| {
            s.record_unanswered(step, true);
        }),
        ("done in part", Fit::Missed, |s, step| {
            s.record_partial(step, "partly done");
        }),
        ("too old", Fit::Missed, |s, step| {
            let what = (step.action.clone(), step.source);
            s.stale_failed(0, what.0, what.1, "type".into(), "not done".into(), false);
        }),
        ("the same again", Fit::Missed, |s, step| {
            // Chosen before on this screen, without any effect.
            let asked = serde_json::to_string(&step.action).unwrap_or_default();
            let tries = Tries {
                times: STUCK_REPEATS,
                worked: false,
            };
            s.tries.insert((s.place_for(&step.action), asked), tries);
            s.propose(0, step.action.clone(), step.source);
        }),
        ("not possible", Fit::Missed, |s, step| {
            s.reject(0, &step.action, step.source, "failed: x");
        }),
    ];
    for (what, fit, end) in ends {
        for saved in [false, true] {
            let (mut s, step) = typed(Stage::Whole, saved);
            end(&mut s, &step);
            assert_eq!(told(&s).1, saved, "{what}");
            let says = if saved { fit } else { Fit::Good };
            assert_eq!(s.fit, says, "{what}");
            assert!(s.replay.is_none(), "{what}");
        }
    }
}

/// A screen that keeps changing before each step ends the task, at as many steps as the
/// owner allows to fail in a row.
#[test]
fn a_screen_that_never_holds_still_ends_the_task() {
    let mut s = at(page(SHOP, vec![button("Like", 0)]));
    s.config.policy.max_consecutive_failures = 3;
    let mut next = || {
        let out = s.stale_failed(
            0,
            TAP,
            Source::Model,
            "tap".into(),
            "not done".into(),
            false,
        );
        s.budget.record_success(); // an answer in between ends no such row
        out.into_effect().name()
    };
    assert_eq!([next(), next(), next()], ["infer", "infer", "finished"]);
}

/// How often a step is given back to the model, for a screen that changed before it, before
/// it counts as failed.
#[test]
fn a_changed_screen_gives_a_step_back_twice() {
    let app = "com.example.other";
    let changed = |replans: u32| {
        let (mut s, step) = typed(Stage::Whole, false);
        s.replans = replans;
        // The field is on another page by now.
        let step = Pending {
            places: vec![FlowContext::app(app)],
            ..step
        };
        s.budget.record_step(0);
        s.after_focus_tap(
            0,
            FocusCheck {
                queue: VecDeque::new(),
                pending: Box::new(step),
                settled: false,
                retapped: false,
            },
        );
        (s.budget.steps(), s.budget.consecutive_failures())
    };
    // The step is not counted the first two times; after that it is, as a failed one.
    assert_eq!([0, 1, 2, 3].map(changed), [(0, 0), (0, 0), (1, 1), (1, 1)]);

    let old = |replans: u32| {
        let mut s = at(page(SHOP, vec![button("Like", 0)]));
        s.replans = replans;
        let basis = PlanBasis {
            action: TAP,
            source: Source::Model,
            seen: s.current.clone(),
            deed: false,
        };
        s.screen_changed(0, basis, "another app is in front");
        (s.budget.steps(), s.budget.consecutive_failures())
    };
    assert_eq!([0, 1, 2, 3].map(old), [(0, 0), (0, 0), (1, 1), (1, 1)]);
}

/// The phone locks while a text is on its way. It is only "not typed" when the runner says
/// that it refused the text; told so wrongly, the model would type it twice.
#[test]
fn a_text_the_lock_cut_off_may_have_been_typed() {
    let after = |fresh: bool, signal: LockSignal| {
        let mut s = at(page(SHOP, vec![text_field("")]));
        let text = Action::Type {
            element: Some(1),
            text: "Order the tickets".into(),
            submit: false,
        };
        let step = match s.prepare(&text, Source::Model) {
            Ok(Prepared::Execute(step)) => step,
            _ => panic!("the owner's own words are typed unasked"),
        };
        assert!(step.check.is_some());
        let state = State::AwaitingAct {
            queue: VecDeque::new(),
            pending: Box::new(step),
            fresh,
        };
        s.interrupt(0, state, signal, false);
        assert!(s.progress().screen_locked);
        told(&s).0
    };
    let (focusing, typing) = (true, false);
    let (refused, meanwhile) = (LockSignal::Reply, LockSignal::Event);
    assert_eq!(after(typing, refused), prompt::RESULT_LOCK_NOT_TYPED);
    assert_eq!(after(focusing, refused), prompt::RESULT_LOCK_NOT_DONE);
    assert_eq!(after(typing, meanwhile), prompt::RESULT_LOCK_UNKNOWN);
    assert_eq!(after(focusing, meanwhile), prompt::RESULT_LOCK_UNKNOWN);
}

/// After a "no" to a tool, something of the same weight has to be done before "done" is a
/// success: reading on is not enough. A declined app is made up for by reading elsewhere.
#[test]
fn reading_on_does_not_make_up_for_a_declined_call() {
    let open = |approves: Option<FirstUse>| {
        let mut s = at(page(SHOP, vec![button("Like", 0)]));
        let call = Action::CallTool {
            name: "book".into(),
            args: serde_json::json!({}),
        };
        let request = asked(&at(page(SHOP, vec![button("Place order", 0)])), &TAP).1;
        let (model, whole) = (Source::Model, Stage::Whole);
        s.apply_decline(&request, approves, "book".into(), &call, model, whole, None);
        s.evidence.worked(Weight::Reached);
        s.evidence.doubt().is_some()
    };
    assert!(open(None));
    assert!(!open(Some(FirstUse::App(SHOP.into()))));
}

/// The one more look: for whatever should have changed the screen, for Return, and for
/// anything the phone did not answer. The end of a list and typed text need none.
#[test]
fn what_gets_a_second_look() {
    let step = |action: Action, stage: Stage, unanswered: bool| {
        let (_, step) = typed(stage, false);
        settles(&Pending {
            action,
            unanswered,
            ..step
        })
    };
    let down = Action::Scroll {
        direction: jarvis_proto::Direction::Down,
        element: None,
    };
    let text = typed(Stage::Whole, false).1.action;
    assert!(step(TAP, Stage::Whole, false));
    assert!(!step(down.clone(), Stage::Whole, false));
    assert!(!step(text.clone(), Stage::Whole, false));
    assert!(step(text.clone(), Stage::Return, false));
    assert!(step(text, Stage::Whole, true));
    assert!(step(down, Stage::Whole, true));
}

/// A question names what a form holds: the owner's own data as its placeholder, wherever in
/// the field it stands, and nothing of a password.
#[test]
fn a_question_never_quotes_the_owners_data() {
    let mut memory = MemoryStore::new();
    memory.profile.set("email", "alex@example.com", false);
    let input = |secure: bool| RawInput {
        node: 1,
        role: Role::TextField,
        label: Some("Not alex@example.com?".into()),
        identifier: Some("alex@example.com".into()),
        placeholder: Some("alex@example.com".into()),
        value: Some("alex@example.com".into()),
        secure,
        on_screen: true,
        fingerprint: None,
        filled: None,
        frame: Default::default(),
        address_bar: false,
    };
    let shown = |secure| {
        format!("{:?}", {
            let i = masked_inputs(vec![input(secure)], &memory).remove(0);
            (i.label, i.identifier, i.placeholder, i.value)
        })
    };
    assert!(!shown(false).contains("alex@"), "{}", shown(false));
    assert_eq!(shown(false).matches("{{profile.email}}").count(), 4);
    assert_eq!(shown(true).matches("{{profile.email}}").count(), 3);
}

/// Two places where one look allows the next one: only for the pair of places the owner
/// allowed is a place not asked about again.
#[test]
fn a_yes_for_one_step_counts_for_its_two_places_only() {
    let (shop, notes) = (FlowContext::app(SHOP), notes_app());
    let other = FlowContext::app("com.example.other");
    let closed = |allowed: &[(&FlowContext, &FlowContext)]| {
        let mut s = at(page(SHOP, vec![button("Like", 0)]));
        s.confine.read(notes.clone());
        let pairs = allowed.iter().map(|(a, b)| ((*a).clone(), (*b).clone()));
        s.action_allowed = pairs.collect();
        let asks = s.flow_for(&TAP, None, true, None, Source::Model, FlowRoom::WIDEST);
        (s.restricted(), !matches!(asks, Ok(None)))
    };
    assert_eq!(closed(&[]), (true, true));
    assert_eq!(closed(&[(&shop, &notes)]), (false, false));
    assert_eq!(
        closed(&[(&shop, &other)]),
        (true, true),
        "something else was read"
    );
    assert_eq!(
        closed(&[(&other, &notes)]),
        (true, true),
        "into another place"
    );
}

/// While a system alert is up, a tap that should focus a field is not sent again.
#[test]
fn an_alert_gets_no_second_focusing_tap() {
    let (mut s, step) = typed(Stage::Whole, false);
    assert!(s.focus_retap(&step).is_some());
    s.here = FlowContext::SystemAlert;
    assert!(s.focus_retap(&step).is_none());
}

/// Text goes on into a field only while it is the one that was planned: this field, from
/// this place in the tree.
#[test]
fn typing_goes_on_only_into_the_planned_field() {
    let (s, step) = typed(Stage::Whole, false);
    let step = Pending {
        before_target_source: s.target_source(&step.gate),
        ..step
    };
    assert!(s.focus_holds(&step));
    let twin = Pending {
        before_target_source: step.before_target_source.map(|n| n + 1),
        ..step.clone()
    };
    assert!(!s.focus_holds(&twin), "another field of that name");
    let mut before = (*step.before).clone();
    before.elements[0].fingerprint += 1;
    let other = Pending {
        before: Arc::new(before),
        ..step
    };
    assert!(!s.focus_holds(&other), "another field");
}

/// The field did not take the focus, and the focusing tap was sent once more. Only a tap
/// that was refused ends the step; after any other the session looks.
#[test]
fn only_a_refused_second_tap_ends_the_typing() {
    let after = |result: RunnerResult| {
        let (mut s, step) = typed(Stage::Whole, false);
        let check = FocusCheck {
            queue: VecDeque::new(),
            pending: Box::new(step),
            settled: true,
            retapped: true,
        };
        s.on_focus_retry(0, Box::new(check), Event::ActResult(result), "x");
        let still = matches!(
            s.state,
            State::AwaitingObservation {
                purpose: ObservePurpose::Focus(_)
            }
        );
        (still, s.budget.consecutive_failures())
    };
    assert_eq!(after(RunnerResult::ok()), (true, 0));
    assert_eq!(after(RunnerResult::err("no such place")), (false, 1));
}

/// The phone locked while the owner was asked. A routine's step is taken from the new screen
/// again; the question about the model's own step is asked again, and so is the one about a
/// Return whose text is typed already.
#[test]
fn a_question_the_lock_cut_off_is_asked_again() {
    let again = |saved: bool, stage: Stage| {
        let (mut s, step) = typed(stage, saved);
        let direct = {
            let mut s = s.clone();
            matches!(
                s.approval_interrupted(Box::new(step.clone())),
                Resume::Reconsider(_)
            )
        };
        let state = State::AwaitingConfirm {
            pending: Box::new(step),
            request: asked(&at(page(SHOP, vec![button("Place order", 0)])), &TAP).1,
            approves: None,
            then: None,
            then_approves: None,
        };
        s.interrupt(0, state, LockSignal::Event, false);
        let kept = matches!(
            &s.state,
            State::AwaitingUnlock {
                resume: Resume::Reconsider(_),
                ..
            }
        );
        assert_eq!(kept, direct);
        kept
    };
    assert!(again(false, Stage::Whole) && again(false, Stage::Return));
    assert!(!again(true, Stage::Whole) && !again(true, Stage::Typing));
    assert!(again(true, Stage::Return));
}

/// A tool's declared risk is how its call is known again when no answer came.
#[test]
fn a_call_is_known_again_by_its_tools_risk() {
    let mut s = at(page(SHOP, vec![button("Like", 0)]));
    let tool = |name: &str, risk: RiskCategory| ToolSpec {
        name: name.into(),
        description: String::new(),
        params: Vec::new(),
        tier: Tier::Native,
        risk,
        app: None,
        self_contained: false,
        public_fact: false,
        always_ask: false,
        keywords: Vec::new(),
    };
    s.config.tools = vec![
        tool("clock", RiskCategory::None),
        tool("send_note", RiskCategory::SendMessage),
    ];
    let risk = |name: &str| {
        let call = Action::CallTool {
            name: name.into(),
            args: serde_json::json!({}),
        };
        let step = Pending {
            gate: call.clone(),
            action: call,
            ..typed(Stage::Whole, false).1
        };
        s.tried_step(&step).risk
    };
    assert_eq!(risk("send_note"), RiskCategory::SendMessage);
    assert_eq!(risk("clock"), RiskCategory::None);
}

/// One refusal by the lock is an accident, two in a row are the step's doing. Only a command
/// that was carried out ends the row; a wait that went well shows nothing.
#[test]
fn a_wait_does_not_end_a_row_of_locks() {
    let row = |action: Action, ok: bool| {
        let (mut s, step) = typed(Stage::Whole, false);
        s.lock_refusals = 1;
        let step = Pending { action, ..step };
        let result = match ok {
            true => RunnerResult::ok(),
            false => RunnerResult::err("no"),
        };
        let event = Event::ActResult(result);
        s.on_act(0, VecDeque::new(), Box::new(step), true, event, "x");
        s.lock_refusals
    };
    assert_eq!(row(TAP, true), 0);
    assert_eq!(row(TAP, false), 1);
    assert_eq!(row(Action::Wait { ms: 500 }, true), 1);
}

/// The field a step taps before it writes in it: a tap has one only when it is for Return.
#[test]
fn a_tap_focuses_a_field_only_for_return() {
    let (_, step) = typed(Stage::Whole, false);
    let field = |gate: Action, only_return: bool| {
        focus_target(&Pending {
            gate,
            only_return,
            ..step.clone()
        })
    };
    assert_eq!(field(step.gate.clone(), false), Some(1));
    assert_eq!(field(Action::Clear { element: 1 }, false), Some(1));
    assert_eq!(field(TAP, true), Some(1));
    assert_eq!(field(TAP, false), None);
    // Without a named field: the input that has the focus, not a button.
    let s = at(page(
        SHOP,
        vec![
            button("Menu", 0).focused(true),
            text_field("x").focused(true),
        ],
    ));
    let input = s
        .current
        .screen
        .elements
        .iter()
        .find(|e| e.role == Role::TextField);
    assert!(input.is_some());
    assert_eq!(focused_input(&s.current.screen), input);
}
