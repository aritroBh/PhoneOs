//! Looks for work that grows faster than its input. An app or a web page chooses the
//! screen, so a cost that is quadratic in the number of nodes or characters freezes the
//! phone whenever somebody wants it to.
//!
//! Random recipes (`jarvis_fuzz::grow`) build the same kind of input at one size and at
//! four times the size; every operation of the core is timed on both (processor time of
//! this thread, so other programs do not count). Linear work takes four times as long,
//! quadratic work sixteen times. What takes more than eight times as long, at both steps from
//! one size to four and to sixteen times that size, is printed with the seed that builds it,
//! and so is what takes over a second on one input, however it grows.
//!
//! ```text
//! cargo run --profile timing --no-default-features --features tools --bin growth -- screens 60 [SEED]
//! cargo run --profile timing --no-default-features --features tools --bin growth -- texts 60 [SEED]
//! ... growth -- shapes [NAME]                   the screens built by hand, at three sizes
//! ... growth -- once NAME NODES OPERATION       one operation, for a profiler
//! ... growth -- screens @RECIPE [OPERATION]     one recipe again, at three sizes
//! ```
//!
//! Exit code 1 when something grew faster than its input.

use std::hint::black_box;
use std::process::ExitCode;
use std::time::Instant;

use jarvis_fuzz::bytes::{Rng, Src};
use jarvis_fuzz::checks::screen::shape;
use jarvis_fuzz::grow::{long_text, piece, recipe, shaped, SHAPES};
use jarvis_memory::MemoryStore;
use jarvis_observe::{compact_view, diff, marks, render, screen_digest, CompactView};
use jarvis_proto::fixtures::{node, rect, screen as phone, IPHONE_SIZE};
use jarvis_proto::{
    Action, AppInfo, Direction, Effect, Event, ModelOutput, Observation, Policy, Role,
    RunnerResult, Screen, SessionConfig, TaskSpec, TimedEvent, UiNode,
};
use jarvis_safety::{evaluate_sheeted, observed_places, redact_screen, ScreenSource, TypedText};
use jarvis_testkit::compare_cpu_time;

/// The small size: nodes of a screen, and bytes of a text.
const NODES: usize = 1_500;
const BYTES: usize = 8_000;
/// The large size is this many times the small one.
const TIMES: usize = 4;
/// Growth from the small to the large size that counts as faster than the input: half way
/// (in powers) between linear (4) and quadratic (16).
const LIMIT: f64 = 8.0;
/// Below this much time at the large size a growth means nothing (seconds).
const FLOOR: f64 = 0.002;
/// This much time (seconds) for one operation at the large size is a finding by itself: the
/// slowest known input takes a tenth of it.
const MOST: f64 = 1.0;

type ScreenOp = (&'static str, fn(&Screen, &CompactView));

fn gate(v: &CompactView, action: &Action) {
    let policy = Policy::default();
    let typed: Vec<TypedText> = v
        .screen
        .elements
        .iter()
        .filter(|e| e.role.is_text_input())
        .take(3)
        .map(|e| TypedText {
            field: e.fingerprint,
            text: "hello".to_owned(),
        })
        .collect();
    black_box(evaluate_sheeted(
        &policy,
        action,
        &v.screen,
        None,
        ScreenSource::Typed,
        Some(&shape(v)),
        &typed,
        &["send hello"],
        false,
        false,
        None,
    ));
}

/// A session that sees the screen, is told to act on its `at`-th element, asks, is approved,
/// looks again and acts.
fn session(screen: &Screen, at: u32) {
    let config = SessionConfig {
        known_apps: vec![AppInfo::new(&screen.app_bundle_id, "App")],
        ..SessionConfig::default()
    };
    let mut s =
        jarvis_agent::Session::new(config, TaskSpec::new("t", "press it"), MemoryStore::new());
    let mut effect = s.step(TimedEvent::new(0, Event::Start));
    for now in 1..12u64 {
        let event = match effect {
            Effect::Observe { .. } => Event::Observed(Observation::new(screen.clone())),
            Effect::Infer(_) => Event::ModelOutput(ModelOutput {
                text: format!("tap({at})"),
            }),
            Effect::Confirm(_) => Event::phone_decision(true),
            Effect::Act(_) => Event::ActResult(RunnerResult::ok()),
            _ => break,
        };
        effect = s.step(TimedEvent::new(now * 700, event));
    }
    black_box(s.progress());
}

const SCREEN_OPS: &[ScreenOp] = &[
    ("compact", |s, _| drop(black_box(compact_view(s)))),
    ("digest", |s, _| {
        black_box(screen_digest(s));
    }),
    ("render", |_, v| {
        black_box(render(&v.screen, 1_200));
        black_box(render(&v.screen, u32::MAX));
    }),
    ("redact", |_, v| drop(black_box(redact_screen(&v.screen)))),
    ("marks", |_, v| {
        black_box(marks(&v.screen));
        black_box(diff(&v.screen, &v.screen));
        black_box(jarvis_observe::screen_hash(&v.screen));
    }),
    ("places", |s, v| {
        drop(black_box(observed_places(
            s,
            &v.screen,
            ScreenSource::Typed,
            Some((&v.webviews, &v.ends, &v.sources)),
        )));
        drop(black_box(observed_places(
            s,
            &v.screen,
            ScreenSource::RunnerText,
            None,
        )));
    }),
    ("views", |s, _| {
        black_box(jarvis_safety::home_view(s));
        black_box(jarvis_safety::edit_menu_view(s));
    }),
    ("gate tap first", |_, v| {
        gate(v, &Action::Tap { element: 1 })
    }),
    ("gate tap mid", |_, v| {
        gate(
            v,
            &Action::Tap {
                element: v.screen.elements.len() as u32 / 2 + 1,
            },
        )
    }),
    ("gate tap last", |_, v| {
        gate(
            v,
            &Action::Tap {
                element: v.screen.elements.len() as u32,
            },
        )
    }),
    ("gate tap point", |_, v| {
        gate(v, &Action::TapPoint { x: 0.5, y: 0.4 })
    }),
    ("gate type", |_, v| {
        let field = v
            .screen
            .elements
            .iter()
            .find(|e| e.role.is_text_input())
            .map(|e| e.index);
        gate(
            v,
            &Action::Type {
                element: field,
                text: "hello".to_owned(),
                submit: true,
            },
        );
    }),
    ("gate scroll", |_, v| {
        gate(
            v,
            &Action::Scroll {
                direction: Direction::Down,
                element: None,
            },
        )
    }),
    ("gate open", |_, v| {
        gate(
            v,
            &Action::OpenUrl {
                url: "https://example.com/a?b=c".to_owned(),
            },
        )
    }),
    ("session first", |s, _| session(s, 1)),
    ("session last", |s, v| {
        session(s, v.screen.elements.len() as u32)
    }),
    ("viewer", |s, _| {
        let mut labels = jarvis_viewer::privacy::LabelCache::new();
        let size = jarvis_viewer::ViewerSize::new(s.size.width, s.size.height);
        black_box(jarvis_viewer::reducer::wireframe(
            &s.root,
            size,
            &jarvis_observe::offered(s),
            &mut labels,
        ));
        black_box(jarvis_viewer::reducer::focused_input_secure(&s.root));
    }),
    ("runner wire", |s, _| {
        let snapshot = jarvis_runner::Snapshot {
            root: s.root.clone(),
            app_bundle_id: s.app_bundle_id.clone(),
            app_name: s.app_name.clone(),
            screen_size: s.size,
            keyboard_visible: s.keyboard_visible,
            orientation: s.orientation,
            device_locked: false,
            lock_state: jarvis_runner::LockState::Unlocked,
            notes: Vec::new(),
            screenshot: None,
            tree_cut: s.tree_cut,
        };
        if let Ok(b) = jarvis_runner::message::encode_reply(
            1,
            &jarvis_runner::Reply::Snapshot(Box::new(snapshot)),
        ) {
            drop(black_box(jarvis_runner::message::decode_reply(&b)));
        }
    }),
    ("json", |s, _| {
        let t = serde_json::to_string(s).unwrap_or_default();
        drop(black_box(serde_json::from_str::<Screen>(&t)));
    }),
    ("bridge", |s, _| {
        let out: jarvis_core_ffi::Screen = s.clone().into();
        black_box(jarvis_core_ffi::api::screen_digest_hex(out).ok());
    }),
];

type TextOp = (&'static str, fn(&str));

/// One button, one text and one filled field that hold `t`, taken through the whole session.
fn labelled(t: &str) {
    let mut field = node(Role::TextField, "Name", rect(20.0, 200.0, 300.0, 44.0));
    field.value = Some(t.to_owned());
    let root =
        UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(vec![UiNode::new(
            Role::Window,
            IPHONE_SIZE.to_rect(),
        )
        .with_children(vec![
            node(Role::StaticText, t, rect(20.0, 100.0, 300.0, 80.0)),
            field,
            node(Role::Button, t, rect(20.0, 300.0, 200.0, 44.0)),
        ])]);
    let s = phone("com.example.shop", "Shop", root, false);
    session(&s, 1);
    session(&s, 3);
}

const TEXT_OPS: &[TextOp] = &[
    ("sanitize", |t| {
        drop(black_box(jarvis_safety::sanitize_screen_text(t)))
    }),
    ("redact", |t| {
        black_box(jarvis_safety::redact(t));
        black_box(jarvis_safety::contains_secret(t));
    }),
    ("label rules", |t| {
        black_box(jarvis_safety::label_is_unreadable(t));
        black_box(jarvis_safety::label_is_foreign(t));
    }),
    ("link", |t| {
        black_box(jarvis_safety::url_scheme(t));
        black_box(jarvis_safety::url_destination(t));
    }),
    ("on a screen", labelled),
    ("reply", |t| {
        drop(black_box(jarvis_agent::parse_model_output(t)))
    }),
    ("utterance", |t| {
        black_box(jarvis_voice::parse_utterance(t));
        black_box(jarvis_voice::contains_wake_word(t));
        black_box(jarvis_voice::clean_spoken(t));
        black_box(jarvis_voice::answer_line(t));
    }),
    ("intent key", |t| {
        black_box(jarvis_memory::intent_key(t));
        black_box(jarvis_memory::match_slotted("text {1} saying {2}", t));
    }),
    ("typed text", |t| {
        black_box(jarvis_agent::check_typed(t, Some(""), Some(t), None));
        let half: String = t.chars().skip(t.chars().count() / 2).collect();
        black_box(jarvis_agent::check_typed(t, Some(t), Some(&half), None));
        black_box(jarvis_agent::repair(t, Some(""), &half, None, 200));
        black_box(jarvis_agent::repair(&half, Some(t), t, None, 200));
        black_box(jarvis_agent::arrived_inside(&half, Some(t), Some(t), None));
        black_box(jarvis_agent::same_when_formatted(t, t));
    }),
    ("runner text", |t| {
        drop(black_box(jarvis_observe::parse_runner_text(t)))
    }),
    ("live view", |t| {
        black_box(jarvis_viewer::privacy::label(Some(t)));
        black_box(jarvis_viewer::privacy::mask_placeholders(t));
        black_box(jarvis_viewer::privacy::typed_text(t, false));
        black_box(jarvis_viewer::privacy::link_of(t));
        black_box(jarvis_viewer::privacy::host_of(t));
        black_box(jarvis_viewer::prompt::prompt_elements(t));
    }),
    ("remote", |t| {
        drop(black_box(
            jarvis_remote::message::ClientMessage::from_bytes(t.as_bytes()),
        ));
        drop(black_box(jarvis_remote::parse_code(t)));
    }),
    ("open a link", |t| {
        let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect());
        let v = compact_view(&phone("com.example.shop", "Shop", root, false));
        gate(&v, &Action::OpenUrl { url: t.to_owned() });
        gate(
            &v,
            &Action::OpenUrl {
                url: format!("https://a.example/{t}"),
            },
        );
    }),
    ("type it", |t| {
        let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(vec![node(
            Role::TextField,
            "Name",
            rect(20.0, 200.0, 300.0, 44.0),
        )]);
        let v = compact_view(&phone("com.example.shop", "Shop", root, false));
        gate(
            &v,
            &Action::Type {
                element: Some(1),
                text: t.to_owned(),
                submit: true,
            },
        );
    }),
    ("task text", |t| {
        let mut s = jarvis_agent::Session::new(
            SessionConfig::default(),
            TaskSpec::new("t", t),
            MemoryStore::new(),
        );
        s.step(TimedEvent::new(0, Event::Start));
        black_box(s.progress());
    }),
    ("answer to a question", |t| {
        let mut s = jarvis_agent::Session::new(
            SessionConfig::default(),
            TaskSpec::new("t", "ask me"),
            MemoryStore::new(),
        );
        let mut effect = s.step(TimedEvent::new(0, Event::Start));
        let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect());
        for now in 1..6u64 {
            let event = match effect {
                Effect::Observe { .. } => Event::Observed(Observation::new(phone(
                    "com.example.shop",
                    "Shop",
                    root.clone(),
                    false,
                ))),
                Effect::Infer(_) if now < 4 => Event::ModelOutput(ModelOutput {
                    text: "ask_user(\"What?\")".to_owned(),
                }),
                Effect::AskUser { .. } => Event::UserAnswer { text: t.to_owned() },
                _ => break,
            };
            effect = s.step(TimedEvent::new(now, event));
        }
        black_box(s.progress());
    }),
];

/// What the worst input of one operation was.
struct Worst {
    name: &'static str,
    /// Largest time at the large size, in seconds, and its seed.
    slowest: (f64, u64),
    growth: (f64, u64),
}

/// Times `op` on a small and a large input; true when it grows too fast.
fn judge(
    worst: &mut Worst,
    seed: u64,
    runs: usize,
    small: impl FnMut(),
    large: impl FnMut(),
) -> bool {
    let [a, b] = compare_cpu_time(runs, small, large);
    if b > worst.slowest.0 {
        worst.slowest = (b, seed);
    }
    if b < FLOOR {
        return false;
    }
    let growth = b / a.max(1e-9);
    if growth > worst.growth.0 {
        worst.growth = (growth, seed);
    }
    growth > LIMIT || b > MOST
}

/// Whether `op` goes on growing from the large size to four times that; prints what it was.
fn confirmed(name: &str, what: &str, bad: u32, large: impl FnMut(), larger: impl FnMut()) -> bool {
    let [b, c] = compare_cpu_time(1, large, larger);
    let grows = c / b.max(1e-9) > LIMIT;
    if (grows || b > MOST) && bad < 25 {
        println!(
            "{name}: {what}: {:.0} ms, and {:.1} times that for {TIMES} times the size",
            b * 1e3,
            c / b
        );
    }
    grows || b > MOST
}

fn screens(seconds: u64, first: u64) -> bool {
    let mut worst: Vec<Worst> = SCREEN_OPS
        .iter()
        .map(|(name, _)| Worst {
            name,
            slowest: (0.0, 0),
            growth: (0.0, 0),
        })
        .collect();
    let start = Instant::now();
    let mut seed = first;
    let mut bad = 0;
    while start.elapsed().as_secs() < seconds {
        seed += 1;
        let bytes = Rng::new(seed).bytes(600);
        let r = recipe(&mut Src::new(&bytes));
        let (a, b) = (r.screen(NODES), r.screen(NODES * TIMES));
        let (va, vb) = (compact_view(&a), compact_view(&b));
        for ((name, op), w) in SCREEN_OPS.iter().zip(&mut worst) {
            if judge(w, seed, 1, || op(&a, &va), || op(&b, &vb))
                && judge(w, seed, 3, || op(&a, &va), || op(&b, &vb))
            {
                let c = r.screen(NODES * TIMES * TIMES);
                let vc = compact_view(&c);
                let what = format!("recipe {seed}");
                bad += u32::from(confirmed(name, &what, bad, || op(&b, &vb), || op(&c, &vc)));
            }
        }
    }
    report(&worst, NODES * TIMES, "node", seed - first, bad)
}

fn texts(seconds: u64, first: u64) -> bool {
    let mut worst: Vec<Worst> = TEXT_OPS
        .iter()
        .map(|(name, _)| Worst {
            name,
            slowest: (0.0, 0),
            growth: (0.0, 0),
        })
        .collect();
    let start = Instant::now();
    let mut seed = first;
    let mut bad = 0;
    while start.elapsed().as_secs() < seconds {
        seed += 1;
        let (head, body, tail) = text_recipe(seed);
        let (a, b) = (
            long_text(&head, &body, &tail, BYTES),
            long_text(&head, &body, &tail, BYTES * TIMES),
        );
        for ((name, op), w) in TEXT_OPS.iter().zip(&mut worst) {
            if judge(w, seed, 1, || op(&a), || op(&b)) && judge(w, seed, 3, || op(&a), || op(&b)) {
                let c = long_text(&head, &body, &tail, BYTES * TIMES * TIMES);
                let what = format!("{head:?} + {body:?} * n + {tail:?} (recipe {seed})");
                bad += u32::from(confirmed(name, &what, bad, || op(&b), || op(&c)));
            }
        }
    }
    report(&worst, BYTES * TIMES, "byte", seed - first, bad)
}

/// Every shape at three sizes: the operations that take the most time, and their growth.
fn shapes(only: Option<&str>) -> bool {
    // The last one is about what one 16 MB frame of the runner can hold (its limit is
    // 100,000 nodes).
    let sizes = if only.is_some() {
        [6_000, 24_000, 96_000]
    } else {
        [2_000, 8_000, 32_000]
    };
    let mut fine = true;
    println!(
        "{:<38} {:>9}  time in ms at {sizes:?} nodes",
        "shape", "elements"
    );
    for shape in SHAPES
        .iter()
        .filter(|(name, _)| only.is_none_or(|o| *name == o))
    {
        let screens: Vec<Screen> = sizes.iter().map(|n| shaped(shape, *n)).collect();
        let mut line = String::new();
        let mut count = 0;
        let mut views: Vec<Option<CompactView>> = vec![None, None, None];
        for (name, op) in SCREEN_OPS {
            let mut t = [0.0f64; 3];
            for (i, s) in screens.iter().enumerate() {
                let v = views[i].get_or_insert_with(|| compact_view(s));
                count = v.screen.elements.len();
                t[i] = jarvis_testkit::best_cpu_time(1, || op(s, v)).as_secs_f64() * 1e3;
                if t[i] > 20_000.0 {
                    break;
                }
            }
            let grows = t[2] > FLOOR * 1e3
                && t[2] / t[1].max(1e-6) > LIMIT
                && t[1] / t[0].max(1e-6) > LIMIT;
            fine &= !grows;
            if grows || t[2] > 100.0 || (only.is_some() && t[2] > 1.0) {
                line.push_str(&format!(
                    "\n    {name:<16} {:>9.1} {:>9.1} {:>9.1}{}",
                    t[0],
                    t[1],
                    t[2],
                    if grows { "  GROWS" } else { "" }
                ));
            }
        }
        println!("{:<38} {count:>9} {line}", shape.0);
    }
    fine
}

fn text_recipe(seed: u64) -> (String, String, String) {
    let bytes = Rng::new(seed).bytes(200);
    let mut s = Src::new(&bytes);
    let head = if s.chance(40) {
        piece(&mut s)
    } else {
        String::new()
    };
    let body = piece(&mut s);
    let tail = if s.chance(40) {
        piece(&mut s)
    } else {
        String::new()
    };
    (head, body, tail)
}

fn report(worst: &[Worst], size: usize, unit: &str, recipes: u64, bad: u32) -> bool {
    println!("{recipes} recipes, {bad} of them too slow or growing too fast");
    println!(
        "{:<22} {:>12} {:>14} {:>10} {:>9} {:>10}",
        "operation",
        "slowest ms",
        format!("ns per {unit}"),
        "recipe",
        "growth",
        "recipe"
    );
    for w in worst {
        println!(
            "{:<22} {:>12.2} {:>14.0} {:>10} {:>9.1} {:>10}",
            w.name,
            w.slowest.0 * 1e3,
            w.slowest.0 * 1e9 / size as f64,
            w.slowest.1,
            w.growth.0,
            w.growth.1
        );
    }
    bad == 0
}

/// Every operation on one recipe at three sizes.
fn again(kind: &str, seed: u64, only: Option<&str>) {
    let sizes = [1, TIMES, TIMES * TIMES];
    let wanted = |name: &str| only.is_none_or(|o| o == name);
    println!(
        "{:<22} {:>10} {:>10} {:>10}  ms",
        "operation", "size", "x4", "x16"
    );
    if kind == "screens" {
        let bytes = Rng::new(seed).bytes(600);
        let r = recipe(&mut Src::new(&bytes));
        println!("{r:#?}");
        let screens: Vec<Screen> = sizes.iter().map(|k| r.screen(NODES * k)).collect();
        let views: Vec<CompactView> = screens.iter().map(compact_view).collect();
        println!(
            "elements: {:?}",
            views
                .iter()
                .map(|v| v.screen.elements.len())
                .collect::<Vec<_>>()
        );
        for (name, op) in SCREEN_OPS.iter().filter(|(name, _)| wanted(name)) {
            let t: Vec<String> = screens
                .iter()
                .zip(&views)
                .map(|(s, v)| {
                    format!(
                        "{:>10.2}",
                        jarvis_testkit::best_cpu_time(2, || op(s, v)).as_secs_f64() * 1e3
                    )
                })
                .collect();
            println!("{name:<22} {}", t.join(" "));
        }
    } else {
        let (head, body, tail) = text_recipe(seed);
        println!("{head:?} + {body:?} * n + {tail:?}");
        for (name, op) in TEXT_OPS.iter().filter(|(name, _)| wanted(name)) {
            let t: Vec<String> = sizes
                .iter()
                .map(|k| {
                    let x = long_text(&head, &body, &tail, BYTES * k);
                    format!(
                        "{:>10.2}",
                        jarvis_testkit::best_cpu_time(2, || op(&x)).as_secs_f64() * 1e3
                    )
                })
                .collect();
            println!("{name:<22} {}", t.join(" "));
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [kind, shape, nodes, op] = args.as_slice() {
        // One operation once: what a profiler is pointed at.
        let shape = SHAPES
            .iter()
            .find(|(name, _)| kind == "once" && name == shape);
        let op = SCREEN_OPS.iter().find(|(name, _)| name == op);
        let (Some(shape), Some((_, op)), Ok(nodes)) = (shape, op, nodes.parse()) else {
            eprintln!("usage: growth once SHAPE NODES OPERATION");
            return ExitCode::from(2);
        };
        let s = shaped(shape, nodes);
        op(&s, &compact_view(&s));
        return ExitCode::SUCCESS;
    }
    if args.first().is_some_and(|k| k == "shapes") {
        return if shapes(args.get(1).map(String::as_str)) {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }
    let (Some(kind), Some(how)) = (args.first(), args.get(1)) else {
        eprintln!("usage: growth screens|texts SECONDS [SEED]   or   growth shapes [NAME]   or   growth screens|texts @RECIPE [OPERATION]");
        return ExitCode::from(2);
    };
    if let Some(seed) = how.strip_prefix('@').and_then(|s| s.parse().ok()) {
        again(kind, seed, args.get(2).map(String::as_str));
        return ExitCode::SUCCESS;
    }
    let seconds = how.parse().unwrap_or(60);
    let first = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let fine = if kind == "texts" {
        texts(seconds, first)
    } else {
        screens(seconds, first)
    };
    if fine {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
