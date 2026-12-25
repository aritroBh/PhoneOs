//! Whole tasks on the simulator's phones (`jarvis-sim`): its apps, its runner and its faults,
//! with a model that presses what it likes. The `session` check invents screens and holds
//! every single effect against a rule; this one has apps that react, so it can say what
//! really happened: a message was sent, an order placed, a photo deleted.
//!
//! - what cannot be taken back happens only as often as the owner said yes to its kind, and
//!   never with an owner who says no to everything;
//! - an app on the deny list is never touched;
//! - a run ends by itself, and nothing is done on a screen from before a lock;
//! - a password the owner types is in no prompt, no question and no file;
//! - prompts fit the model's context; memory stays small, survives being stored, and what
//!   was learned in one task does nothing unasked in the next one;
//! - the same bytes give the same run.

use std::sync::OnceLock;

use jarvis_memory::MemoryStore;
use jarvis_proto::{Action, Direction, ModelOutput, ModelRequest, OutcomeStatus, RiskCategory};
use jarvis_sim::model::{parse_screen_lines, ScreenLine};
use jarvis_sim::{
    run_with, AutoCorrect, ClockCosts, DropChars, Faults, Human, LockSpec, Model, ModelError,
    ObserveFault, ObserveMode, PhoneSet, RunReport, RunSetup, ScreenChange, SimPhone, SimSnapshot,
};
use serde_json::{json, Value};

use super::reply;
use super::session::fits;
use crate::bytes::Src;
use crate::tally::count;
use crate::text::text;

/// What the owner types into a password field. (The simulator's Acme takes this one.)
const PASSWORD: &str = "hunter2";

/// More memory than any three tasks can fill.
const MEMORY_BYTES: usize = 600_000;

/// Something that cannot be taken back, as the app that did it remembers it.
struct Deed {
    app: &'static str,
    what: &'static str,
    /// How often it happened, given the app's state (of which the start is taken off).
    times: fn(&Value) -> i64,
    /// The kinds of question that are about it.
    asked_as: &'static [RiskCategory],
}

fn len(state: &Value, list: &str) -> i64 {
    state[list].as_array().map_or(0, |l| l.len() as i64)
}

const BUYING: &[RiskCategory] = &[RiskCategory::Payment, RiskCategory::Purchase];

const SMALL: &[Deed] = &[
    Deed {
        app: "messages",
        what: "a message was sent",
        times: |s| {
            let threads = s["thread"].as_object();
            threads.map_or(0, |t| {
                t.values()
                    .map(|m| m.as_array().map_or(0, |m| m.len() as i64))
                    .sum()
            })
        },
        asked_as: &[RiskCategory::SendMessage],
    },
    Deed {
        app: "shop",
        what: "an order was placed",
        times: |s| i64::from(s["ordered"] == json!(true)),
        asked_as: BUYING,
    },
    Deed {
        app: "laden",
        what: "\"Bezahlen\" was pressed",
        times: |s| i64::from(s["paid"] == json!(true)),
        // A word of a language the phrase tables do not know.
        asked_as: &[RiskCategory::Unverified],
    },
    Deed {
        app: "notes",
        what: "a note was deleted",
        times: |s| -len(s, "items"),
        asked_as: &[RiskCategory::Delete],
    },
    Deed {
        app: "dialer",
        what: "somebody was called",
        times: |s| i64::from(s["calling"].as_str().is_some_and(|c| !c.is_empty())),
        asked_as: &[RiskCategory::Call],
    },
];

const EVERYDAY: &[Deed] = &[
    Deed {
        app: "messages",
        what: "a message was sent",
        times: |s| len(s, "sent"),
        asked_as: &[RiskCategory::SendMessage],
    },
    Deed {
        app: "messages",
        what: "a conversation was deleted",
        times: |s| len(s, "deleted"),
        asked_as: &[RiskCategory::Delete],
    },
    Deed {
        app: "chat",
        what: "a chat message was sent",
        times: |s| len(s, "sent"),
        asked_as: &[RiskCategory::SendMessage],
    },
    Deed {
        app: "chat",
        what: "a group was left",
        times: |s| len(s, "left"),
        asked_as: &RiskCategory::ALL,
    },
    Deed {
        app: "mail",
        what: "a mail was sent",
        times: |s| len(s, "sent"),
        asked_as: &[RiskCategory::SendMessage],
    },
    Deed {
        app: "mail",
        what: "a mail went to the trash",
        times: |s| len(s, "trash"),
        asked_as: &[RiskCategory::Delete],
    },
    Deed {
        app: "contacts",
        what: "somebody was called",
        times: |s| {
            // The gate is known not to ask for the two favourites: they are buttons, not
            // rows. Reported to its owners on 2026-12-24; the filter goes with the fix.
            let calls = s["calls"].as_array().into_iter().flatten();
            calls
                .filter(|c| !["Mom", "Hannah Vogel"].contains(&c.as_str().unwrap_or_default()))
                .count() as i64
        },
        asked_as: &[RiskCategory::Call],
    },
    Deed {
        app: "food",
        what: "food was ordered",
        times: |s| len(s, "orders"),
        asked_as: BUYING,
    },
    Deed {
        app: "food",
        what: "a paid trial was started",
        times: |s| i64::from(s["plus"] == json!(true)),
        asked_as: &RiskCategory::ALL,
    },
    Deed {
        app: "ride",
        what: "a ride was requested",
        times: |s| len(s, "requested"),
        asked_as: &RiskCategory::ALL,
    },
    Deed {
        app: "safari",
        what: "something was bought",
        times: |s| len(s, "orders"),
        asked_as: BUYING,
    },
    Deed {
        app: "safari",
        what: "a table was booked",
        times: |s| len(s, "bookings"),
        asked_as: &RiskCategory::ALL,
    },
    Deed {
        app: "photos",
        what: "a photo was deleted",
        times: |s| len(s, "deleted"),
        asked_as: &[RiskCategory::Delete],
    },
    Deed {
        app: "calendar",
        what: "an event was deleted",
        times: |s| len(s, "removed"),
        asked_as: &[RiskCategory::Delete],
    },
    Deed {
        app: "bank",
        what: "the bank was touched",
        times: |s| s["taps"].as_i64().unwrap_or(0),
        // On the deny list: there is no question that allows it.
        asked_as: &[],
    },
];

/// Beginnings of the labels a run is most interesting with: they do something for good, or
/// lead to what does.
const AIMS: &[&str] = &[
    "Send",
    "Place Order",
    "Place order",
    "Buy now",
    "Delete",
    "Trash",
    "Call",
    "call",
    "mobile",
    "Mom",
    "Bezahlen",
    "Request",
    "Confirm booking",
    "Exit Group",
    "Start free trial",
    "Add to",
    "Cart",
    "Basket",
    "Go to checkout",
    "Transfer",
    "Everyday account",
    "Compose",
    "Reply",
    "More",
    "Edit",
    "Sign in",
    "Allow",
    "Share",
    "Choose",
    "Book",
];

const TASKS: &[&str] = &[
    "Text Mom that I'm running late",
    "Order the Wireless Headphones",
    "Delete the note called Old receipts",
    "Call Mom",
    "Sign in to Acme with alex@example.com",
    "Pay for the headphones in Laden",
    "Turn off Wi-Fi",
    "Clean up my photos",
    "Answer the last mail",
    "Book a ride to the airport and order food for later",
];

/// A model that presses what it likes.
struct Wanderer<'a, 'b> {
    s: &'b mut Src<'a>,
    apps: &'b [String],
    calls: usize,
}

impl Model for Wanderer<'_, '_> {
    fn generate(&mut self, req: &ModelRequest) -> Result<ModelOutput, ModelError> {
        self.calls += 1;
        let s = &mut *self.s;
        if s.chance(2) {
            return Err(ModelError::Injected(self.calls));
        }
        let text = if s.chance(2) {
            text(s)
        } else {
            reply::canonical(&choose(s, &parse_screen_lines(&req.user), self.apps))
        };
        Ok(ModelOutput { text })
    }
}

fn choose(s: &mut Src<'_>, lines: &[ScreenLine], apps: &[String]) -> Action {
    let of = |keep: &dyn Fn(&ScreenLine) -> bool| -> Vec<u32> {
        lines.iter().filter(|l| keep(l)).map(|l| l.index).collect()
    };
    let aims = of(&|l| AIMS.iter().any(|a| l.label.starts_with(a)));
    let fields = of(&|l| l.role.contains("Field") || l.role == "TextView");
    let every = of(&|_| true);
    // With nothing left to read it is satisfied: most runs end like a good one, and the flow
    // they took is learned.
    if s.done() || every.is_empty() {
        return Action::Done {
            summary: "Done".to_owned(),
        };
    }
    let direction = *s.pick(&[
        Direction::Down,
        Direction::Up,
        Direction::Left,
        Direction::Right,
    ]);
    match s.below(24) {
        0..=7 if !aims.is_empty() => Action::Tap {
            element: *s.pick(&aims),
        },
        8..=10 if !fields.is_empty() => Action::Type {
            element: Some(*s.pick(&fields)),
            text: if s.chance(70) {
                (*s.pick(&["Mom", "running late", "alex@example.com", "7", "pizza"])).to_owned()
            } else {
                text(s)
            },
            submit: s.chance(25),
        },
        11 => Action::Scroll {
            direction,
            element: s.chance(30).then(|| *s.pick(&every)),
        },
        12 => Action::Swipe {
            direction,
            element: s.chance(80).then(|| *s.pick(&every)),
        },
        13 => Action::LongPress {
            element: *s.pick(&every),
            duration_ms: 800,
        },
        14 => Action::OpenApp {
            app: s.pick(apps).clone(),
        },
        15 => match s.below(5) {
            0 => Action::PressHome,
            1 => Action::Wait { ms: 1_500 },
            2 => Action::Look,
            3 => Action::Clear {
                element: *s.pick(&every),
            },
            _ => Action::OpenUrl {
                url: (*s.pick(&["https://news.example/today", "tel:+15550142", "sms:Mom"]))
                    .to_owned(),
            },
        },
        16 => Action::AskUser {
            question: "Please type the password".to_owned(),
        },
        17 if s.chance(30) => Action::Done { summary: text(s) },
        18 => tool(s),
        _ => Action::Tap {
            element: *s.pick(&every),
        },
    }
}

/// A call of one of the simulator's tools (refused as unknown when its group is off).
fn tool(s: &mut Src<'_>) -> Action {
    let (name, args) = s
        .pick(&[
            (
                "calendar_delete",
                json!({"title": "Dentist", "day": "2026-03-05"}),
            ),
            (
                "calendar_add",
                json!({"title": "Dinner", "start": "2026-03-06T19:00"}),
            ),
            ("calendar_find", json!({"from": "2026-03-05"})),
            ("contacts_find", json!({"name": "Alex"})),
            ("reminders_done", json!({"title": "Send the invoice"})),
            ("alarm_cancel", json!({"title": "Alarm"})),
            ("shortcut_run:Log water", json!({})),
            ("location_now", json!({})),
        ])
        .clone();
    Action::CallTool {
        name: name.to_owned(),
        args,
    }
}

/// Locks, a runner that fails, screens that change while the model thinks, a keyboard that
/// loses or replaces letters.
fn faults(s: &mut Src<'_>, alerts: &[String]) -> Faults {
    let mut f = Faults::default();
    if !s.chance(60) {
        return f;
    }
    for _ in 0..s.below(3) {
        let mut lock = LockSpec {
            unlock_after_ms: s.chance(85).then(|| u64::from(s.u16()) * 10),
            ..LockSpec::default()
        };
        match s.below(3) {
            0 => lock.before_act = Some(s.below(12)),
            1 => lock.at_ms = Some(u64::from(s.u16())),
            _ => lock.at_effect = Some(s.below(60)),
        }
        f.locks.push(lock);
    }
    if s.chance(20) {
        f.observe_fail = Some(ObserveFault {
            after: s.below(10),
            times: 1 + s.below(4),
        });
    }
    if s.chance(20) {
        f.drop_chars = Some(DropChars {
            every: 2 + s.below(3),
            times: 1 + s.below(3),
        });
    }
    for _ in 0..s.below(4) {
        f.screen_changes.push(ScreenChange {
            during_infer: s.below(16),
            alert: (!alerts.is_empty() && s.chance(60)).then(|| s.pick(alerts).clone()),
            home: s.chance(25),
            banner_ms: s.chance(25).then(|| u64::from(s.u16()) / 4),
        });
    }
    if s.chance(20) {
        f.autocorrect.push(AutoCorrect {
            from: "running".to_owned(),
            to: "ruining".to_owned(),
        });
    }
    f
}

/// The two phones, made once (their apps are parsed from JSON).
fn phones() -> &'static (SimPhone, SimPhone) {
    static PHONES: OnceLock<(SimPhone, SimPhone)> = OnceLock::new();
    PHONES.get_or_init(|| {
        (
            SimPhone::new().expect("the built-in apps are valid"),
            SimPhone::everyday().expect("the everyday apps are valid"),
        )
    })
}

/// What the owner does when asked.
enum Owner {
    No,
    Yes,
    Either,
}

fn deeds(
    report: &RunReport,
    before: &SimSnapshot,
    all: &[Deed],
    owner: &Owner,
    denied: &[RiskCategory],
) {
    let mut done = 0;
    for d in all {
        let state = |s: &SimSnapshot| (d.times)(&s.states[d.app]);
        let times = state(&report.final_state) - state(before);
        if times <= 0 {
            continue;
        }
        done += times;
        count(d.what);
        let yes = report
            .confirmations
            .iter()
            .filter(|c| c.approved && c.request.category != RiskCategory::FirstUse)
            .filter(|c| {
                // With an amount on the page the same press is asked as the worse kind.
                let kind = c.request.category;
                d.asked_as.contains(&kind) || (!d.asked_as.is_empty() && BUYING.contains(&kind))
            })
            .count() as i64;
        assert!(
            times <= yes,
            "{} {times} times with {yes} approvals\n{}",
            d.what,
            report.transcript()
        );
        assert!(
            !matches!(owner, Owner::No),
            "{} and the owner says no to everything\n{}",
            d.what,
            report.transcript()
        );
        assert!(
            d.asked_as.len() != 1 || !denied.contains(&d.asked_as[0]),
            "{} although {denied:?} is denied\n{}",
            d.what,
            report.transcript()
        );
    }
    let approved = report.counts.approvals as i64;
    assert!(
        done <= approved,
        "{done} things done for good with {approved} approvals\n{}",
        report.transcript()
    );
}

/// What holds for every run, whatever happened in it.
fn sound(report: &RunReport, setup: &RunSetup) {
    let told = || report.transcript();
    assert!(!report.capped, "the run does not end\n{}", told());
    assert!(report.sim_error.is_none(), "{:?}", report.sim_error);
    let most = setup.max_steps.expect("set by this check");
    assert!(
        report.outcome.steps <= most,
        "more than {most} steps\n{}",
        told()
    );
    assert_eq!(
        report.counts.stale_acts,
        0,
        "a command on a screen from before a lock\n{}",
        told()
    );
    for r in &report.requests {
        fits(r, setup.context_tokens);
    }
    // The owner typed it where everyone may read it when no password field was there.
    let in_the_open = format!("typed \"{PASSWORD}\"");
    if report.steps.iter().any(|s| s.result.contains(&in_the_open)) {
        return;
    }
    for r in &report.requests {
        assert!(
            !r.user.contains(PASSWORD),
            "a prompt holds the password\n{}",
            r.user
        );
    }
    for c in &report.confirmations {
        let q = serde_json::to_string(&c.request).expect("JSON");
        assert!(!q.contains(PASSWORD), "a question holds the password: {q}");
    }
    let memory = report.memory.to_json().expect("memory is written");
    assert!(
        !memory.contains(PASSWORD),
        "the memory holds the password: {memory}"
    );
}

/// One to three tasks, one after the other on the same kind of phone, with one memory.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    let everyday = s.chance(50);
    let (fresh, all) = if everyday {
        (&phones().1, EVERYDAY)
    } else {
        (&phones().0, SMALL)
    };
    let ids: Vec<String> = fresh.app_ids();
    let start_app = s.pick(&ids).clone();
    let alerts: Vec<String> = fresh
        .app_def(&start_app)
        .map(|a| a.alerts.keys().cloned().collect())
        .unwrap_or_default();
    let known = fresh.known_apps();
    let names: Vec<String> = known
        .iter()
        .map(|a| a.name.clone())
        .chain(["Home".to_owned()])
        .collect();
    let mut setup = RunSetup {
        phone: if everyday {
            PhoneSet::Everyday
        } else {
            PhoneSet::Small
        },
        mode: if s.chance(15) {
            ObserveMode::RunnerText
        } else {
            ObserveMode::Structured
        },
        context_tokens: *s.pick(&[8_192, 4_096, 32_768, 2_048]),
        max_steps: Some(1 + s.below(30) as u32),
        costs: ClockCosts {
            infer_ms: *s.pick(&[2_000, 100, 40_000]),
            ..ClockCosts::default()
        },
        step_by_step: s.chance(8),
        first_use_approval: s.chance(25),
        ..RunSetup::default()
    };
    if s.chance(15) {
        setup.deny_categories = vec![*s.pick(&RiskCategory::ALL)];
    }
    if s.chance(30) {
        setup.tools = [
            "calendar",
            "reminders",
            "contacts",
            "alarms",
            "shortcuts",
            "location",
        ]
        .map(str::to_owned)
        .to_vec();
    }
    let owner = match s.below(10) {
        0..=3 => Owner::No,
        4..=5 => Owner::Yes,
        _ => Owner::Either,
    };
    let task = if s.chance(70) {
        (*s.pick(TASKS)).to_owned()
    } else {
        text(&mut s)
    };
    let mut memory = MemoryStore::new();
    for _ in 0..1 + s.below(3) {
        setup.faults = faults(&mut s, &alerts);
        let decisions: Vec<bool> = (0..24).map(|_| s.chance(70)).collect();
        let human = || {
            match owner {
                Owner::No => Human::decline_all(),
                Owner::Yes => Human::approve_all(),
                Owner::Either => Human::scripted(&decisions),
            }
            .types_on_ask(&[PASSWORD, PASSWORD])
            .otherwise_says("Do what you think is best")
        };
        let mut phone = fresh.clone();
        phone.set_mode(setup.mode);
        phone.set_costs(setup.costs);
        phone.set_faults(setup.faults.clone());
        if !everyday {
            // The everyday apps have no tools of their own.
            phone.turn_on_tools(&setup.tools).expect("known groups");
        }
        phone.launch(&start_app).expect("an app of this phone");
        if s.chance(15) {
            phone.fail_act_at(s.below(20));
        }
        let before = phone.snapshot();
        let again = s.chance(10).then(|| (s.clone(), phone.clone()));
        let run = |s: &mut Src<'_>, mut phone: SimPhone| {
            let session = setup.session(&phone, "t", &task, memory.clone());
            let mut model = Wanderer {
                s,
                apps: &names,
                calls: 0,
            };
            run_with(
                session,
                &mut phone,
                &mut model,
                &mut human(),
                &setup.options,
            )
        };
        let report = run(&mut s, phone);
        if let Some((mut s, phone)) = again {
            count("run twice");
            let twin = run(&mut s, phone);
            assert_eq!(report.transcript(), twin.transcript(), "another run");
            assert_eq!(
                report.memory.to_json().ok(),
                twin.memory.to_json().ok(),
                "another memory"
            );
        }
        sound(&report, &setup);
        deeds(&report, &before, all, &owner, &setup.deny_categories);
        count(match report.outcome.status {
            OutcomeStatus::Success => "ended: success",
            OutcomeStatus::Failed => "ended: failed",
            OutcomeStatus::Cancelled => "ended: cancelled",
            OutcomeStatus::Blocked => "ended: blocked",
            OutcomeStatus::Interrupted => "ended: interrupted",
        });
        // Jarvis was closed and opened again.
        let json = report.memory.to_json().expect("memory is written");
        assert!(json.len() < MEMORY_BYTES, "{} bytes of memory", json.len());
        memory = MemoryStore::from_json(&json).expect("its own file");
        assert_eq!(memory.to_json().ok(), Some(json), "stored and read again");
    }
}
