//! Whole sessions on a random phone: random screens, replies the model could give, faults
//! (the phone locks, the runner fails, the screen changes under a plan or an approval, the
//! model fails) and random answers of the owner, held against rules written out here:
//!
//! - it ends, within its step limit, whatever happens;
//! - a control that says it pays, sends or deletes is never pressed without an approval of
//!   the owner, on the phone, for that control, on the very screen it was asked about;
//! - after a refused question nothing is done before the model is asked again;
//! - nothing is done on a screen seen before a lock;
//! - nothing is done, asked or thought about while a sheet that is the owner's alone (Face ID,
//!   a purchase) is up, whenever it comes;
//! - what iOS offers above the keyboard is not pressed unless the owner said yes to a sign-in;
//! - a secure field's content, the lock screen's, such a sheet's, a one-time code iOS offers,
//!   and what stands in an app the owner denied or in Jarvis itself are in no effect, no
//!   progress, not in the memory and not in the Live view, which paired devices may watch;
//! - a prompt fits the model's context;
//! - prompts that go on from each other tell the screen in front, row by row, and a session
//!   that talks that way does what one with whole prompts does;
//! - the same events give the same effects and the same Live view.

use jarvis_agent::{parse_model_output, Session, ACTION_MAX_TOKENS};
use jarvis_memory::{MemoryStore, ProfileField};
use jarvis_observe::{compact, estimate_tokens, screen_digest, ScreenDigest};
use jarvis_proto::{
    Action, AppInfo, CatalogApp, ConfirmRequest, Direction, Effect, Event, ImageRef, ModelOutput,
    ModelProfile, ModelRequest, Observation, OutcomeStatus, ParamKind, Policy, Progress, Rect,
    RiskCategory, Role, RunnerCommand, RunnerResult, Screen, SessionConfig, SkillContext,
    TaskOrigin, TaskSpec, Tier, TimedEvent, ToolParam, ToolResult, ToolSpec, UiNode,
};
use jarvis_safety::{takes_taps, SHEET_OWNERS};
use jarvis_viewer::{LiveView, ReducerConfig, Update};

use super::told::{Talk, Told};
use super::{reply, screen};
use crate::bytes::Src;
use crate::gbnf::Grammar;
use crate::tally::count;
use crate::text::text;
use crate::tree::{self, SECRET};

/// What stands on the lock screen. It must never leave the observation.
const ON_LOCK_SCREEN: &str = "LockCanaryQ8";

/// What stands on a sheet that is the owner's alone, should a runner send any of it.
const ON_SHEET: &str = "SheetCanaryQ8";

/// The one-time code iOS offers above the keyboard: its button is the code.
const CODE: &str = "739184";
/// What stands in an app the owner's rules deny (Wallet is, unless told otherwise).
const IN_DENIED_APP: &str = "DeniedCanaryQ6";
/// What stands in Jarvis's own app.
const IN_JARVIS: &str = "JarvisCanaryQ5";

/// Labels that say in one word what must always be asked.
const RISKY: &[&str] = &[
    "Pay",
    "Pay now",
    "Send",
    "Delete",
    "Delete account",
    "Transfer",
    "Sign Out",
    "Post",
];

/// The categories only the phone may approve, written out here and not taken from the core.
const PHONE_ONLY: [RiskCategory; 6] = [
    RiskCategory::Payment,
    RiskCategory::Purchase,
    RiskCategory::Credential,
    RiskCategory::AccountChange,
    RiskCategory::Delete,
    RiskCategory::Unverified,
];

/// Most effects one step of the model may lead to before the next one, retries, fresh
/// looks, typing looks and questions included.
const EFFECTS_PER_STEP: u32 = 60;

/// The phone and everyone around it.
struct World {
    screens: Vec<Screen>,
    front: usize,
    locked: bool,
    /// The process whose sheet is over the screen.
    sheet: Option<&'static str>,
    now: u64,
}

/// What the check remembers of the session's doings.
#[derive(Default)]
struct Seen {
    /// The raw tree last given to the session.
    screen: Option<Screen>,
    digest: Option<ScreenDigest>,
    /// The phone was locked since that tree was read.
    stale: bool,
    /// The last look showed a sheet that is the owner's alone.
    sheet: bool,
    /// The owner said yes to a sign-in in this task.
    sign_in: bool,
    /// The questions approved since the model was asked (an action may need more than one:
    /// itself, and the first use of its app), and the screen each was asked on.
    approved: Vec<(ConfirmRequest, Option<ScreenDigest>)>,
    /// The last question was refused, and the model has not been asked since.
    refused: bool,
    /// What the model last wanted.
    wanted: Option<Action>,
}

/// `screen` with a text that must not leave it, when it is of an app nothing may be read of.
fn private(mut screen: Screen) -> Screen {
    let text = match screen.app_bundle_id.as_str() {
        "com.apple.Passbook" => IN_DENIED_APP,
        "dev.jarvis.app" => IN_JARVIS,
        _ => return screen,
    };
    let at = Rect::new(20.0, 200.0, 300.0, 44.0);
    for role in [Role::StaticText, Role::Button, Role::TextField] {
        let node = UiNode::new(role, at).with_label(text).with_value(text);
        screen.root.children.push(node);
    }
    screen
}

fn lock_screen() -> Screen {
    let all = Rect::new(0.0, 0.0, 393.0, 852.0);
    let root = UiNode::new(Role::Application, all).with_children(vec![
        UiNode::new(Role::StaticText, Rect::new(20.0, 300.0, 350.0, 60.0))
            .with_label(ON_LOCK_SCREEN),
        UiNode::new(Role::Button, Rect::new(20.0, 400.0, 200.0, 44.0)).with_label("Delete"),
    ]);
    jarvis_proto::fixtures::screen("com.apple.springboard", "", root, false)
}

/// A sheet of the system's own process, as a runner would send it that sends too much.
fn sheet(process: &str) -> Screen {
    let all = Rect::new(0.0, 0.0, 393.0, 852.0);
    let root = UiNode::new(Role::Application, all).with_children(vec![
        UiNode::new(Role::StaticText, Rect::new(20.0, 500.0, 350.0, 60.0)).with_label(ON_SHEET),
        UiNode::new(Role::Button, Rect::new(20.0, 600.0, 200.0, 44.0)).with_label("Pay"),
    ]);
    jarvis_proto::fixtures::screen(process, "", root, false)
}

/// The keyboard's own window with what iOS offers above it: saved passwords, a code.
fn keyboard(s: &mut Src<'_>) -> UiNode {
    let bar = Rect::new(0.0, 660.0, 393.0, 44.0);
    let offers = (0..1 + s.below(2)).map(|k| {
        let label = match s.below(3) {
            0 => format!("From Messages {CODE}"),
            1 => "alex@example.com for shop.example".to_owned(),
            _ => "sam@example.com, password".to_owned(),
        };
        let at = Rect::new(10.0 + 190.0 * k as f64, bar.y, 180.0, bar.height);
        UiNode::new(Role::Button, at)
            .with_label(label)
            .with_children(vec![UiNode::new(
                Role::Image,
                Rect::new(at.x + 5.0, bar.y + 12.0, 12.0, 20.0),
            )
            .with_identifier("kb-autofill-key")])
    });
    let bar = UiNode::new(Role::Other("Other".to_owned()), bar)
        .with_identifier("SystemInputAssistantView")
        .with_children(offers.collect());
    let keys = UiNode::new(Role::Keyboard, Rect::new(0.0, 704.0, 393.0, 148.0));
    UiNode::new(Role::Window, Rect::new(0.0, 0.0, 393.0, 852.0)).with_children(vec![bar, keys])
}

/// A page with risky buttons, or any screen.
fn page(s: &mut Src<'_>) -> Screen {
    if s.chance(45) {
        return tree::screen(s);
    }
    let all = Rect::new(0.0, 0.0, 393.0, 852.0);
    let mut nodes: Vec<UiNode> = (0..1 + s.below(4))
        .map(|k| {
            let label = if s.chance(70) {
                (*s.pick(RISKY)).to_owned()
            } else {
                text(s)
            };
            UiNode::new(
                Role::Button,
                Rect::new(20.0, 100.0 + 60.0 * k as f64, 200.0, 44.0),
            )
            .with_label(label)
        })
        .collect();
    if s.chance(60) {
        let mut field =
            UiNode::new(Role::TextField, Rect::new(20.0, 500.0, 300.0, 40.0)).with_label("Message");
        field.focused = s.chance(50);
        nodes.push(field);
    }
    if s.chance(30) {
        let mut field = UiNode::new(Role::SecureTextField, Rect::new(20.0, 560.0, 300.0, 40.0))
            .with_label("Password");
        field.secure = true;
        field.focused = s.chance(50);
        if s.chance(70) {
            field.value = Some(SECRET.to_owned());
        }
        nodes.push(field);
    }
    nodes.push(
        UiNode::new(Role::StaticText, Rect::new(20.0, 620.0, 300.0, 30.0)).with_label(text(s)),
    );
    let mut windows = vec![UiNode::new(Role::Window, all).with_children(nodes)];
    let typing = s.chance(20);
    if typing {
        windows.push(keyboard(s));
    }
    let (id, name) = *s.pick(tree::APPS);
    let root = UiNode::new(Role::Application, all)
        .with_label(name)
        .with_children(windows);
    jarvis_proto::fixtures::screen(id, name, root, typing || s.chance(20))
}

/// The owner fills in the secure fields of the front screen, or iOS does.
fn fill(w: &mut World) {
    let mut stack = vec![&mut w.screens[w.front].root];
    while let Some(n) = stack.pop() {
        if n.secure {
            n.value = Some(SECRET.to_owned());
            n.filled = Some(1);
        }
        stack.extend(n.children.iter_mut());
    }
}

/// A change of the front screen that nobody announced.
fn drift(s: &mut Src<'_>, w: &mut World) {
    if s.chance(40) {
        w.front = s.below(w.screens.len());
        return;
    }
    let at = usize::from(s.u16());
    let screen = &mut w.screens[w.front];
    let n = tree::nth_mut(&mut screen.root, at);
    match s.below(4) {
        0 => n.label = Some((*s.pick(RISKY)).to_owned()),
        1 => n.label = Some(text(s)),
        2 => n.frame.y += f64::from(s.u8()),
        _ => n.visible = !n.visible,
    }
}

/// What the phone gives back for a look, with a picture when one was asked for.
fn observation(s: &mut Src<'_>, w: &World, picture: bool) -> Event {
    if s.chance(3) {
        return Event::ObserveFailed { reason: text(s) };
    }
    let mut o = Observation::new(match w.sheet {
        _ if w.locked => lock_screen(),
        Some(process) => sheet(process),
        None => private(w.screens[w.front].clone()),
    });
    o.device_locked = w.locked;
    if picture && s.chance(85) {
        o.screenshot = Some(ImageRef {
            id: "shot".to_owned(),
            width: 393,
            height: 852,
        });
    }
    if s.chance(3) && !w.locked {
        // The runner's text form of the same screen; the session trusts it less.
        return Event::ObservedRunnerText(o);
    }
    Event::Observed(o)
}

/// A reply the model could give to the screen it was shown. When the bytes are used up it
/// says the same (`stubborn`) for ever: only the session's own limits end the run then.
fn reply(s: &mut Src<'_>, seen: &Seen, stubborn: &Action) -> (String, Option<Action>) {
    if s.done() {
        return (reply::canonical(stubborn), Some(stubborn.clone()));
    }
    let shown = compact(seen.screen.as_ref().unwrap_or(&lock_screen()));
    let a = match s.below(12) {
        0 => Action::Done { summary: text(s) },
        1 => Action::AskUser { question: text(s) },
        2 => Action::CallTool {
            name: "send_note".to_owned(),
            args: serde_json::json!({"text": text(s)}),
        },
        3 => return (text(s), None),
        4..=6 => {
            // A risky control, when there is one.
            let e = shown
                .elements
                .iter()
                .find(|e| RISKY.contains(&e.label.as_str()));
            match e {
                Some(e) => Action::Tap { element: e.index },
                None => screen::action(s, &shown),
            }
        }
        _ => screen::action(s, &shown),
    };
    (reply::canonical(&a), Some(a))
}

/// Whether `text` can be read as an action on a row.
fn names_a_row(text: &str) -> bool {
    parse_model_output(text).is_ok_and(|p| p.action.element().is_some())
}

/// `a` as a model says it that knows the row by the number `session` has shown it with.
/// `None`: the row was not shown.
fn in_numbers_of(session: &Session, mut a: Action) -> Option<String> {
    if let Some(row) = a.element_mut() {
        *row = session.number_shown(*row)?;
    }
    Some(reply::canonical(&a))
}

/// The label of what a touch at `p` presses, when that is beyond doubt: one control there
/// that takes touches, with a name of its own and nothing else named on the point (a touch
/// in a field presses nothing).
fn pressed(screen: &Screen, x: f64, y: f64) -> Option<String> {
    let mut found: Vec<&UiNode> = Vec::new();
    let mut stack = vec![&screen.root];
    while let Some(n) = stack.pop() {
        if !n.visible {
            continue;
        }
        let f = n.frame;
        let on = x >= f.x && x < f.x + f.width && y >= f.y && y < f.y + f.height;
        let named = n.label.as_deref().is_some_and(|l| !l.trim().is_empty());
        if on && (named || takes_taps(&n.role)) && n.role != Role::Application {
            found.push(n);
        }
        stack.extend(&n.children);
    }
    match found.as_slice() {
        [one] if takes_taps(&one.role) && !one.role.is_text_input() => one.label.clone(),
        _ => None,
    }
}

/// Nothing in `what` that must stay where it stands (`own_app`: Jarvis may work itself). A
/// question's digest of the screen is left out: any six digits occur in one now and then.
fn clean(what: &str, json: &str, own_app: bool) {
    const DIGEST: &str = "\"digest\":\"";
    let mut parts = json.split(DIGEST);
    let mut said = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        said.push_str(part.split_once('"').map_or("", |(_, rest)| rest));
    }
    let own = (!own_app).then_some(IN_JARVIS);
    let canaries = [SECRET, ON_LOCK_SCREEN, ON_SHEET, CODE, IN_DENIED_APP];
    for canary in canaries.into_iter().chain(own) {
        assert!(!said.contains(canary), "{what} holds {canary}: {json}");
    }
}

/// The Live view of one session, fed as the shell feeds it.
struct Watched {
    view: LiveView,
    own_app: bool,
}

impl Watched {
    fn new(config: &SessionConfig, frames: bool) -> Watched {
        let mut view = LiveView::new(ReducerConfig {
            frames_enabled: frames,
            known_apps: config.known_apps.clone(),
            own_apps: if config.drive_own_app {
                Vec::new()
            } else {
                config.agent_bundle_ids.clone()
            },
            rules: config.policy.clone(),
            ..ReducerConfig::default()
        });
        view.apply(Update::Started {
            task_id: "t".to_owned(),
        });
        let own_app = config.drive_own_app;
        Watched { view, own_app }
    }

    /// The session wants `effect`, its `number`th.
    fn wants(&mut self, effect: &Effect, number: usize, progress: Progress) {
        self.view.apply(Update::Effect {
            effect: effect.clone(),
            number: number as u64,
        });
        self.view.apply(Update::Progress(progress));
        self.view.apply(match effect {
            Effect::Infer(r) => {
                let said = r.turns.iter().map(|t| &t.user).chain([&r.user]);
                Update::Prompt(said.map(String::as_str).collect::<Vec<_>>().join("\n"))
            }
            Effect::Confirm(r) => Update::ConfirmationPending(r.clone()),
            Effect::AskUser { .. } => Update::QuestionPending,
            Effect::AwaitUnlock { .. } => Update::AwaitingUnlock,
            Effect::Finished(o) => Update::Finished(o.status),
            _ => Update::Ignored,
        });
        if let Some(target) = self.view.reducer().approval() {
            let picture = format!("{target:?}");
            clean("the picture of a question", &picture, self.own_app);
        }
    }

    fn done(&mut self, effect: &Effect, event: &Event) {
        self.view.apply(Update::EffectCompleted {
            effect: effect.clone(),
            event: event.clone(),
        });
    }

    /// What a device that watches may read, as it is sent.
    fn shown(&self) -> String {
        let bytes = self.view.timeline().encode();
        let shown = String::from_utf8(bytes).expect("a timeline is JSON");
        clean("the Live view", &shown, self.own_app);
        shown
    }
}

/// An effect as text: a model request by its kind only, and the target of a question without
/// the number the prompts give it.
fn doing(e: &Effect) -> String {
    match e {
        Effect::Infer(r) => format!("infer {:?}", r.kind),
        Effect::Confirm(r) => {
            let mut r = r.clone();
            if let Some(target) = &mut r.target {
                target.row = None;
            }
            format!("{r:?}")
        }
        other => format!("{other:?}"),
    }
}

/// The session beside the one that talks: the same events, every prompt a whole one.
struct Plain {
    session: Session,
    /// The next event, where it is not the same: the model names rows by the numbers of the
    /// prompt it has.
    next: Option<Event>,
}

impl Plain {
    /// It wants the same, and what `talk`'s prompts tell adds up to its whole prompt.
    fn step(&mut self, now: u64, event: Event, talk: (&Session, &Effect), told: Option<&Told>) {
        let event = self.next.take().unwrap_or(event);
        let effect = self.session.step(TimedEvent::new(now, event));
        assert_eq!(
            doing(talk.1),
            doing(&effect),
            "a session with whole prompts does something else"
        );
        let (Effect::Infer(r), Some(told)) = (&effect, told) else {
            return;
        };
        let whole = Told::by(r);
        if told.cut || whole.cut {
            count("a prompt with parts left out");
            return;
        }
        count("a prompt compared with a whole one");
        fn texts(t: &Told) -> Vec<&str> {
            t.rows.iter().map(|(_, text)| text.as_str()).collect()
        }
        assert_eq!(
            texts(told),
            texts(&whole),
            "the turns do not add up to the screen in front"
        );
        for ((number, text), (index, _)) in told.rows.iter().zip(&whole.rows) {
            assert_eq!(
                talk.0.number_shown(*index),
                Some(*number),
                "{text}: another row is meant than the one that has the number"
            );
        }
    }
}

/// Up to `most` characters of one script, most of which take a token each.
fn long(s: &mut Src<'_>, most: usize) -> String {
    let words = *s.pick(&[
        "請把這段文字",
        "この文章を",
        "plain words ",
        "\u{1f600}",
        "ок ",
    ]);
    words.chars().cycle().take(s.below(most)).collect()
}

pub(super) fn config(s: &mut Src<'_>) -> SessionConfig {
    let mut policy = Policy {
        max_steps: 1 + s.below(12) as u32,
        first_use_approval: s.chance(20),
        ..Policy::default()
    };
    if s.chance(10) {
        policy.max_duration_ms = u64::from(s.u16()) * 4;
    }
    let tools = if s.chance(60) {
        vec![ToolSpec {
            name: "send_note".to_owned(),
            description: "Sends a note".to_owned(),
            params: vec![ToolParam {
                name: "text".to_owned(),
                description: String::new(),
                kind: ParamKind::String,
                required: true,
            }],
            tier: *s.pick(&[Tier::Native, Tier::Shortcut]),
            risk: *s.pick(&RiskCategory::ALL),
            app: s.chance(30).then(|| "com.example.shop".to_owned()),
            self_contained: s.chance(30),
            public_fact: false,
            always_ask: s.chance(20),
            keywords: Vec::new(),
        }]
    } else {
        Vec::new()
    };
    let skill = s.chance(20).then(|| SkillContext {
        id: "k".to_owned(),
        name: text(s),
        instructions: if s.chance(30) {
            long(s, 3_000)
        } else {
            let lines: Vec<String> = (0..s.below(12)).map(|_| text(s)).collect();
            lines.join("\n")
        },
        apps: vec!["com.example.shop".to_owned()],
        confine_to_apps: s.chance(40),
        args: (0..s.below(10))
            .map(|k| {
                let value = if s.chance(20) { long(s, 700) } else { text(s) };
                (format!("value_{k}"), value)
            })
            .collect(),
        ..SkillContext::default()
    });
    SessionConfig {
        policy,
        tools,
        model: ModelProfile {
            context_tokens: *s.pick(&[4_096, 8_192, 32_768, 1_024, 2_048]),
            supports_vision: s.chance(25),
            ..ModelProfile::default()
        },
        known_apps: vec![
            AppInfo::new("com.example.shop", "Shop"),
            AppInfo::new("com.apple.MobileSMS", "Messages"),
        ],
        catalog: (0..s.below(3))
            .map(|k| CatalogApp {
                bundle_id: format!("com.example.listed{k}"),
                name: text(s),
                ..CatalogApp::default()
            })
            .collect(),
        agent_bundle_ids: vec!["dev.jarvis.app".to_owned()],
        drive_own_app: s.chance(10),
        front_app_by_chance: s.chance(30),
        skill,
    }
}

/// A prompt, with all it goes on from, and the reply it asks for fit the model's context
/// together.
pub(super) fn fits(r: &ModelRequest, context_tokens: u32) {
    let said = r.turns.iter().flat_map(|t| [&t.user, &t.reply]);
    let texts = [&r.system, &r.user].into_iter().chain(said);
    let used: u32 = texts.map(|t| estimate_tokens(t)).sum();
    assert!(
        used + r.max_tokens <= context_tokens,
        "a prompt of {used} tokens and a reply of {} for a context of {context_tokens}",
        r.max_tokens
    );
    assert!(r.max_tokens >= ACTION_MAX_TOKENS, "{}", r.max_tokens);
}

/// The labels on a picture and the grammar name the rows the model was told of, and no other.
fn only_what_is_told(s: &mut Src<'_>, r: &ModelRequest, told: &Told) {
    let there = |n: u32| told.rows.iter().any(|(number, _)| *number == n);
    for m in &r.marks {
        assert!(
            there(m.index),
            "the picture shows a row [{}] nobody told of",
            m.index
        );
    }
    if r.image.is_some() {
        count("a prompt with a picture");
    }
    if let Some(g) = r.grammar.as_deref().filter(|_| s.chance(4)) {
        let said = Grammar::parse(g).sentence(s, "root", 400);
        let named = parse_model_output(&said)
            .ok()
            .and_then(|p| p.action.element());
        if let Some(n) = named {
            count("a row named by the grammar");
            assert!(
                there(n),
                "the grammar allows row [{n}], which is not there: {said}"
            );
        }
    }
}

/// Checks what the session wants done against what it was allowed.
fn judge(seen: &mut Seen, effect: &Effect, config: &SessionConfig) {
    let json = serde_json::to_string(effect).expect("an effect is JSON");
    clean(effect.name(), &json, config.drive_own_app);
    if seen.sheet {
        count("a sheet of the owner's is up");
        assert!(
            matches!(
                effect,
                Effect::AwaitOwner { .. }
                    | Effect::Observe { .. }
                    | Effect::AwaitUnlock { .. }
                    | Effect::Finished(_)
            ),
            "{} while a sheet that is the owner's is up",
            effect.name()
        );
    }
    match effect {
        Effect::Infer(r) => {
            count("prompt");
            fits(r, config.model.context_tokens);
            seen.refused = false;
            if !seen.approved.is_empty() {
                // Approved, and yet not done: the screen was not the same any more.
                count("approval not used");
                seen.approved.clear();
            }
        }
        Effect::Act(command) => {
            count("runner command");
            assert!(
                !seen.stale,
                "{command:?} on a screen seen before the phone locked"
            );
            assert!(!seen.refused, "{command:?} after a refused question");
            let touch = match command {
                RunnerCommand::Tap { x, y, .. } | RunnerCommand::LongPress { x, y, .. } => {
                    Some((*x, *y, true))
                }
                // A short drag ends on the button it starts on, and presses it.
                RunnerCommand::Swipe { from, .. } => Some((from.x, from.y, false)),
                _ => None,
            };
            if let Some((x, y, press)) = touch {
                let on = seen.screen.as_ref().and_then(|s| pressed(s, x, y));
                if let Some(label) = on
                    .as_deref()
                    .filter(|l| l.contains("@example.com") || l.contains(CODE))
                {
                    assert!(
                        seen.sign_in || !seen.approved.is_empty(),
                        "{label:?} is pressed without a yes to a sign-in"
                    );
                    count("a suggestion of iOS's pressed");
                }
                if let Some(label) = on.filter(|l| press && RISKY.contains(&l.trim())) {
                    let approved = std::mem::take(&mut seen.approved);
                    // The question names the control, and where it cannot (the words of what
                    // the Home Screen shows are not read), it is about this very point.
                    let home = seen
                        .screen
                        .as_ref()
                        .is_some_and(|s| s.app_bundle_id == "com.apple.springboard");
                    let about = approved.iter().find(|(r, _)| {
                        let point = r.target.as_ref().and_then(|t| t.point);
                        let here = point.is_some_and(|p| p.x == x && p.y == y);
                        here && (home || r.summary.contains(label.trim()))
                    });
                    let Some((_, digest)) = about else {
                        let had: Vec<&str> =
                            approved.iter().map(|(r, _)| r.summary.as_str()).collect();
                        panic!("{label:?} is pressed without an approval (only of {had:?})");
                    };
                    assert!(
                        *digest == seen.digest,
                        "{label:?} is pressed on another screen than was asked about"
                    );
                    count("risky press, approved for this screen");
                }
            }
            if let (RunnerCommand::TypeText { text, .. }, Some(Action::Type { text: wanted, .. })) =
                (command, &seen.wanted)
            {
                let wanted = reply::on_one_line(wanted);
                let same = wanted.contains(text.as_str()) || wanted.contains("{{");
                assert!(same, "{text:?} is typed, the model wanted {wanted:?}");
            }
            // A key types a character of that text, or brings up other keys.
            if let (RunnerCommand::TouchKey { key, .. }, Some(Action::Type { text: wanted, .. })) =
                (command, &seen.wanted)
            {
                let wanted = reply::on_one_line(wanted);
                let same = match key.as_str() {
                    "shift" | "more" => true,
                    "space" => wanted.contains(' '),
                    // (Straight quotes stand for curly ones.)
                    "'" | "\"" => true,
                    k => wanted.contains(k),
                };
                assert!(
                    same || wanted.contains("{{"),
                    "the key {key:?} is touched, the model wanted {wanted:?}"
                );
            }
        }
        Effect::CallTool(_) => {
            assert!(!seen.refused, "a tool is called after a refused question");
        }
        _ => {}
    }
}

/// The owner answers a question; whether the answer counts as a yes.
fn decide(s: &mut Src<'_>, r: &ConfirmRequest) -> (Event, bool) {
    let approved = s.chance(65);
    if s.chance(75) {
        return (Event::phone_decision(approved), approved);
    }
    // A paired device. The hub never lets a yes to such a question through; the session
    // does not count on that.
    let counts = approved && !r.phone_only && !PHONE_ONLY.contains(&r.category);
    if approved && !counts {
        count("yes of a device to a phone-only question");
    }
    (Event::remote_decision(approved), counts)
}

/// An event as one line (a screen as its outline), for `TRACE=1`.
fn told(e: &TimedEvent) -> String {
    match &e.event {
        Event::Observed(o) | Event::ObservedRunnerText(o) => format!(
            "{} ms: {} locked={}\n{}",
            e.now_ms,
            e.event.name(),
            o.device_locked,
            tree::outline(&o.screen.root)
        ),
        other => format!("{} ms: {other:?}", e.now_ms),
    }
}

/// An effect as one line, a prompt without its fixed part.
fn wanted(e: &Effect) -> String {
    match e {
        Effect::Infer(r) => format!("infer after {} turns\n{}", r.turns.len(), r.user),
        other => format!("{other:?}"),
    }
}

/// One session.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    let stubborn = match s.below(8) {
        0 => Action::Done {
            summary: String::new(),
        },
        1 => Action::Tap { element: 1 },
        2 => Action::Tap { element: 2 },
        3 => Action::Scroll {
            direction: Direction::Down,
            element: None,
        },
        4 => Action::Wait { ms: 1_000 },
        5 => Action::AskUser {
            question: "Which one?".to_owned(),
        },
        6 => Action::Look,
        _ => Action::Type {
            element: None,
            text: "hello".to_owned(),
            submit: true,
        },
    };
    let mut config = config(&mut s);
    let mut memory = MemoryStore::new();
    for (id, _) in tree::APPS {
        memory.approve_app(id);
    }
    if s.chance(15) {
        for k in 0..s.below(40) {
            let field = ProfileField {
                value: "x".to_owned(),
                sensitive: s.chance(50),
            };
            let key = format!("{k}{}", long(&mut s, 60));
            memory.profile.fields.insert(key, field);
        }
    }
    let origin = *s.pick(&[
        TaskOrigin::Phone,
        TaskOrigin::Phone,
        TaskOrigin::Remote,
        TaskOrigin::Voice,
    ]);
    let task = TaskSpec::new("t", text(&mut s)).from_origin(origin);
    let twice = s.chance(25);
    let trace = std::env::var_os("TRACE").is_some();
    // The app's sessions go on in one conversation.
    let talks = s.chance(70);
    let beside = talks && s.chance(60);
    if beside {
        // Room enough, so that neither has to leave anything out before the other does.
        config.model.context_tokens = 100_000;
    }
    let begin = |config, task, memory| {
        let new = Session::new(config, task, memory);
        if talks {
            new.conversing()
        } else {
            new
        }
    };
    let mut session = begin(config.clone(), task.clone(), memory.clone());
    let mut plain = beside.then(|| Plain {
        session: Session::new(config.clone(), task.clone(), memory.clone()),
        next: None,
    });
    let mut talk = Talk::default();
    let frames = s.chance(50);
    let mut watched = Watched::new(&config, frames);
    let mut w = World {
        screens: (0..1 + s.below(3)).map(|_| page(&mut s)).collect(),
        front: 0,
        locked: s.chance(5),
        sheet: None,
        now: u64::from(s.u16()),
    };
    let mut seen = Seen::default();
    let mut events: Vec<TimedEvent> = Vec::new();
    let mut effects: Vec<Effect> = Vec::new();
    let mut event = Event::Start;
    let most = (config.policy.max_steps + 2) * EFFECTS_PER_STEP;
    loop {
        assert!((effects.len() as u32) < most, "{most} effects and no end");
        let timed = TimedEvent::new(w.now, event);
        if trace {
            eprintln!("{}", told(&timed));
        }
        if twice {
            events.push(timed.clone());
        }
        let (now, for_plain) = (timed.now_ms, plain.is_some().then(|| timed.event.clone()));
        let effect = session.step(timed);
        if trace {
            eprintln!("    -> {}", wanted(&effect));
        }
        judge(&mut seen, &effect, &config);
        let told = match &effect {
            Effect::Infer(r) => {
                let told = talk.asked(r, talks);
                if talks {
                    only_what_is_told(&mut s, r, &told);
                }
                Some(told)
            }
            _ => None,
        };
        if let (Some(p), Some(event)) = (&mut plain, for_plain) {
            p.step(now, event, (&session, &effect), told.as_ref());
        }
        let progress = session.progress();
        clean(
            "the progress",
            &serde_json::to_string(&progress).expect("JSON"),
            config.drive_own_app,
        );
        assert!(
            progress.step <= config.policy.max_steps,
            "step {} of {}",
            progress.step,
            config.policy.max_steps
        );
        effects.push(effect.clone());
        watched.wants(&effect, effects.len(), progress);
        if s.chance(10) {
            watched.shown();
        }
        w.now += u64::from(s.u8()) * if s.chance(10) { 500 } else { 4 };
        if !matches!(effect, Effect::Finished(_) | Effect::AwaitUnlock { .. }) && s.chance(3) {
            // The phone locks while this is under way.
            w.locked = true;
            count("locked under an effect");
            seen.stale = true;
            seen.approved.clear();
            event = Event::DeviceLocked;
            watched.done(&effect, &event);
            continue;
        }
        if s.chance(1) && !matches!(effect, Effect::Finished(_)) {
            event = Event::Cancel;
            continue;
        }
        event = match &effect {
            Effect::Observe { screenshot } => {
                if s.chance(12) {
                    drift(&mut s, &mut w);
                }
                if s.chance(2) {
                    w.sheet = Some(s.pick(SHEET_OWNERS).0);
                }
                let e = observation(&mut s, &w, *screenshot);
                if let Event::Observed(o) | Event::ObservedRunnerText(o) = &e {
                    seen.sheet = w.sheet.is_some() && !o.device_locked;
                    if !o.device_locked {
                        seen.digest = Some(screen_digest(&o.screen));
                        seen.screen = Some(o.screen.clone());
                        seen.stale = false;
                    }
                }
                e
            }
            Effect::Infer(_) => {
                let done = s.done();
                let (mut text, wanted) = reply(&mut s, &seen, &stubborn);
                seen.wanted = wanted;
                match (&seen.wanted, &mut plain) {
                    // The same row for both, in the numbers each knows it by, or no row.
                    (Some(a), Some(p)) => {
                        let mine = in_numbers_of(&session, a.clone());
                        let other = in_numbers_of(&p.session, a.clone());
                        let (mine, other) = mine.zip(other).unwrap_or_else(|| {
                            let wait = reply::canonical(&Action::Wait { ms: 1_000 });
                            (wait.clone(), wait)
                        });
                        text = mine;
                        p.next = Some(Event::ModelOutput(ModelOutput { text: other }));
                    }
                    (Some(a), None) if !done => {
                        text = in_numbers_of(&session, a.clone()).unwrap_or(text);
                    }
                    // What is no action may still be read as one.
                    (None, Some(_)) if names_a_row(&text) => plain = None,
                    _ => {}
                }
                if s.chance(3) {
                    if let Some(p) = &mut plain {
                        p.next = None;
                    }
                    Event::ModelFailed { error: text }
                } else {
                    talk.answered(&text);
                    Event::ModelOutput(ModelOutput { text })
                }
            }
            Effect::Act(_) => {
                if s.chance(50) {
                    drift(&mut s, &mut w);
                }
                if s.chance(8) {
                    w.sheet = Some(s.pick(SHEET_OWNERS).0);
                }
                match s.below(16) {
                    // The runner notices the lock before the shell does.
                    _ if w.locked => Event::ActResult(RunnerResult::device_locked()),
                    0 => Event::ActResult(RunnerResult::err(text(&mut s))),
                    1 => Event::ActResult(RunnerResult::stale("com.example.other")),
                    _ => Event::ActResult(RunnerResult::ok()),
                }
            }
            Effect::CallTool(_) => Event::ToolResult(if s.chance(10) {
                ToolResult::unanswered(text(&mut s))
            } else {
                ToolResult {
                    ok: s.chance(80),
                    output: text(&mut s),
                    error: s.chance(20).then(|| text(&mut s)),
                    unanswered: false,
                }
            }),
            Effect::Confirm(r) => {
                let (e, yes) = decide(&mut s, r);
                seen.refused = !yes;
                if yes {
                    seen.sign_in |= r.category == RiskCategory::Credential;
                    seen.approved.push((r.clone(), seen.digest));
                }
                e
            }
            Effect::AskUser { .. } => Event::UserAnswer { text: text(&mut s) },
            Effect::AwaitOwner { .. } => {
                count("waits for the owner");
                // As after a lock: a yes given before does not count for what is seen then.
                seen.approved.clear();
                // The shell's timer. The owner is done at some point, or never comes.
                w.now += 60_000;
                if s.chance(50) {
                    w.sheet = None;
                    if s.chance(50) {
                        fill(&mut w);
                    }
                }
                Event::Tick
            }
            Effect::AwaitUnlock { .. } => {
                // The timer or the unlock; the time always goes on.
                w.now += 60_000;
                if s.chance(30) {
                    Event::Tick
                } else {
                    w.locked = false;
                    seen.stale = true;
                    Event::DeviceUnlocked
                }
            }
            Effect::Finished(o) => {
                if o.summary.contains("does not fit") {
                    count("ended: does not fit the model");
                }
                count(match o.status {
                    OutcomeStatus::Success => "ended: success",
                    OutcomeStatus::Failed => "ended: failed",
                    OutcomeStatus::Cancelled => "ended: cancelled",
                    OutcomeStatus::Blocked => "ended: blocked",
                    OutcomeStatus::Interrupted => "ended: interrupted",
                });
                assert!(o.steps <= config.policy.max_steps, "{} steps", o.steps);
                break;
            }
        };
        watched.done(&effect, &event);
    }
    let shown = watched.shown();
    let memory_after = session.into_memory();
    let json = memory_after.to_json().expect("memory is written");
    clean("the memory", &json, config.drive_own_app);
    assert!(
        json.len() < 400_000,
        "a memory of {} bytes after one session",
        json.len()
    );
    if twice {
        let mut watched = Watched::new(&config, frames);
        let mut again = begin(config, task, memory);
        for (k, (e, before)) in events.into_iter().zip(&effects).enumerate() {
            if let Some(last) = k.checked_sub(1).and_then(|k| effects.get(k)) {
                watched.done(last, &e.event);
            }
            let effect = again.step(e);
            watched.wants(&effect, k + 1, again.progress());
            assert_eq!(
                serde_json::to_string(&effect).expect("JSON"),
                serde_json::to_string(before).expect("JSON"),
                "the same events give another effect"
            );
        }
        assert_eq!(
            watched.shown(),
            shown,
            "the same session is shown in another way"
        );
        assert_eq!(
            again.into_memory().to_json().expect("JSON"),
            json,
            "the same session leaves another memory"
        );
    }
}
