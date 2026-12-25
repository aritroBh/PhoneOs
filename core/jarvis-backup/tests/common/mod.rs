//! A phone with something in every store, random content, and files nobody at Jarvis made.
#![allow(dead_code)]

use std::collections::BTreeMap;

use jarvis_backup::format::seal_at_cost;
use jarvis_backup::{Backup, Collected, Cost, Made, Merged, Part, Phone, Protection, Take};
use jarvis_memory::{fnv1a64, Flow, FlowAction, FlowStep, FlowText, MemoryStore};
use jarvis_proto::{Direction, OutcomeStatus, Role};
use jarvis_skills::{
    Condition, OnFailure, Schedule, Skill, SkillKind, SkillParam, SkillStore, Step, Trigger,
    Weekday, Workflow, WorkflowOutcome, WorkflowStatus, WorkflowStore,
};
use sha2::{Digest, Sha256};

/// The least Argon2 takes: the tests make thousands of files.
pub const FAST: Cost = Cost {
    memory_kib: 8,
    passes: 1,
    lanes: 1,
};
pub const PASSPHRASE: &str = "four plain words here";
pub const NOW: u64 = 1_800_000_000_000;

pub fn made() -> Made {
    Made {
        at_ms: 1_766_600_000_000,
        app: "0.1.0".to_owned(),
    }
}

/// Fixed "random" bytes: a test that fails makes the same file again.
pub fn entropy(seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    (0..32).map(|_| rng.byte()).collect()
}

pub fn encrypted(parts: &[Part], seed: u64) -> Vec<u8> {
    seal_at_cost(
        &made(),
        parts,
        Protection::Passphrase(PASSPHRASE),
        FAST,
        &entropy(seed),
    )
    .unwrap()
}

pub fn plain(parts: &[Part]) -> Vec<u8> {
    seal_at_cost(&made(), parts, Protection::None, FAST, &[]).unwrap()
}

/// xorshift64: fixed seeds, so every run checks the same files.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn byte(&mut self) -> u8 {
        self.next().to_be_bytes()[0]
    }

    /// 0 to `n` - 1.
    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap()
    }

    pub fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// Words in several scripts, with emoji, quotes and a backslash: nothing a name may not
    /// hold.
    pub fn text(&mut self, most: usize) -> String {
        const WORDS: &[&str] = &[
            "garden",
            "Licht",
            "свет",
            "照明",
            "🌻🏡",
            "Zoë's",
            "\"quoted\"",
            "back\\slash",
            "مصباح",
            "naïve",
            "{",
            "}",
            "0",
            "a,b",
            "[x]",
        ];
        let n = 1 + self.below(6);
        let words: Vec<&str> = (0..n).map(|_| *self.pick(WORDS)).collect();
        words.join(" ").chars().take(most).collect()
    }

    /// The same without braces, which a trigger reads as a slot.
    pub fn phrase(&mut self, most: usize) -> String {
        let text: String = self
            .text(most)
            .chars()
            .filter(|c| !matches!(c, '{' | '}'))
            .collect();
        format!("say {}", text.trim())
    }

    pub fn id(&mut self) -> String {
        let n = 1 + self.below(12);
        (0..n)
            .map(|_| *self.pick(&['a', 'b', 'c', 'd', 'x', '0', '7', '-']))
            .collect()
    }

    pub fn app(&mut self) -> String {
        (*self.pick(&[
            "com.apple.Preferences",
            "com.apple.MobileSMS",
            "com.example.garden",
            "org.example.a-b",
        ]))
        .to_owned()
    }
}

pub fn skill(rng: &mut Rng) -> Skill {
    let slotted = rng.chance(2);
    let mut triggers: Vec<String> = (0..rng.below(4)).map(|_| rng.phrase(60)).collect();
    if slotted {
        triggers.push("text {contact} {message}".to_owned());
    }
    let apps: Vec<String> = (0..rng.below(3)).map(|_| rng.app()).collect();
    Skill {
        id: rng.id(),
        name: rng.text(60),
        summary: rng.text(200),
        kind: *rng.pick(&[SkillKind::Written, SkillKind::Learned]),
        triggers,
        instructions: format!("{}\n{}", rng.text(300), rng.text(300)),
        confine_to_apps: !apps.is_empty() && rng.chance(2),
        apps,
        tools: vec!["clock_now".to_owned()],
        params: if slotted {
            ["contact", "message"]
                .map(|name| SkillParam {
                    name: name.to_owned(),
                    description: "who or what".to_owned(),
                    required: true,
                })
                .to_vec()
        } else {
            Vec::new()
        },
        flow_keys: vec!["disable wifi".to_owned()],
        enabled: rng.chance(2),
        created_ms: rng.next() >> 20,
        updated_ms: rng.next() >> 20,
        runs: 3,
        last_run_ms: Some(17),
        from_file: false,
    }
}

pub fn workflow(rng: &mut Rng) -> Workflow {
    let trigger = match rng.below(4) {
        0 => Trigger::Manual,
        1 => Trigger::Phrase {
            text: rng.phrase(60),
        },
        2 => Trigger::External {
            key: "arrive.home".to_owned(),
        },
        _ => Trigger::Schedule(Schedule {
            days: [Weekday::Mon, Weekday::Fri].into(),
            hour: 7,
            minute: 30,
        }),
    };
    let steps = (0..1 + rng.below(6))
        .map(|_| match rng.below(6) {
            0 => Step::RunSkill {
                skill_id: rng.id(),
                args: BTreeMap::from([("contact".to_owned(), rng.text(40))]),
                on_screen: false,
            },
            1 => Step::RunTask {
                text: rng.text(200),
                on_screen: false,
            },
            2 => Step::AskOwner {
                question: rng.text(200),
            },
            3 => Step::Notify {
                text: rng.text(200),
                with_result: false,
            },
            4 => Step::Wait { ms: 1_000 },
            _ => Step::StopUnless {
                condition: Condition::LastSummaryContains { text: rng.text(40) },
            },
        })
        .collect();
    Workflow {
        id: rng.id(),
        name: rng.text(60),
        enabled: rng.chance(2),
        trigger,
        steps,
        on_failure: *rng.pick(&[OnFailure::Stop, OnFailure::Continue]),
        created_ms: 5,
        updated_ms: 6,
        runs: 7,
        last_run_ms: Some(8),
        last_outcome: Some(WorkflowOutcome {
            status: WorkflowStatus::Succeeded,
            steps_run: 1,
            summary: "Read the message from Ana".to_owned(),
            failed_step: None,
        }),
        from_file: false,
    }
}

/// A step as a memory of this version keeps it: of its place only a hash.
fn step(app: &str, called: &str, action: FlowAction) -> FlowStep {
    let place = fnv1a64(format!("app:{app}").as_bytes());
    FlowStep {
        fingerprint: Some(42),
        role: Some(Role::Button),
        called: called.to_owned(),
        screen_hash_before: 99,
        place: Some(format!("{place:016x}")),
        ..FlowStep::new(app, action)
    }
}

/// A routine that opens `app` and types the first of `words` there (a memory keeps no typed
/// text that is not in the request).
pub fn flow(words: &str, app: &str) -> Flow {
    let typed = words.split(' ').next().unwrap();
    Flow {
        successes: 5,
        failures: 1,
        last_used_ms: 1_000,
        ..Flow::new(
            words.to_owned(),
            app.to_owned(),
            vec![
                step(
                    "com.apple.springboard",
                    "",
                    FlowAction::OpenApp {
                        app: app.to_owned(),
                    },
                ),
                step(app, "Wi-Fi", FlowAction::Tap),
                step(
                    app,
                    "Search",
                    FlowAction::Type {
                        text: FlowText::Literal {
                            text: typed.to_owned(),
                        },
                        submit: true,
                    },
                ),
                step(
                    app,
                    "",
                    FlowAction::Scroll {
                        direction: Direction::Down,
                    },
                ),
            ],
        )
    }
}

pub fn random_flow(rng: &mut Rng) -> Flow {
    let words = jarvis_memory::intent_key(&format!("{} {}", rng.phrase(80), rng.below(50)));
    let app = rng.app();
    let mut out = flow(&words, &app);
    out.steps.truncate(2 + rng.below(3));
    out
}

/// A phone in use: every store holds something, also what is never in a backup.
pub fn phone(seed: u64) -> Phone {
    let mut rng = Rng::new(seed);
    let mut skills = SkillStore::new();
    let mut workflows = WorkflowStore::new();
    let mut memory = MemoryStore::new();
    for _ in 0..1 + rng.below(8) {
        // An id that is taken is no matter: the next one is another.
        let _ = skills.add(skill(&mut rng));
        let _ = workflows.add(workflow(&mut rng));
        memory.flows.upsert(random_flow(&mut rng));
    }
    memory.approve_app("com.apple.MobileSMS");
    memory.profile.set("email", "owner@example.com", false);
    memory.log.push(jarvis_memory::LogEntry {
        task: "text Ana that I am late".to_owned(),
        steps: Vec::new(),
        outcome: OutcomeStatus::Success,
        summary: "Sent".to_owned(),
        started_ms: 1,
        finished_ms: 2,
        lock_waits: 0,
        locked_ms: 0,
        origin: None,
        plain: false,
    });
    Phone {
        skills,
        workflows,
        memory,
    }
}

pub fn empty_phone() -> Phone {
    Phone::read("", "", "").unwrap()
}

pub fn collected(phone: &Phone) -> Collected {
    jarvis_backup::collect(phone).unwrap()
}

/// A backup of `phone`, opened again.
pub fn backup_of(phone: &Phone, seed: u64) -> Backup {
    Backup::open(&encrypted(&collected(phone).parts, seed), Some(PASSPHRASE)).unwrap()
}

/// A file whose bytes and checksums are right and whose content is whatever `parts` says:
/// what somebody who read the format can make.
pub fn forged(parts: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let entries: Vec<serde_json::Value> = parts
        .iter()
        .map(|(kind, version, bytes)| {
            serde_json::json!({"kind": kind, "version": version, "bytes": bytes.len(), "sha256": hex(bytes)})
        })
        .collect();
    let list = serde_json::json!({"made_ms": 1u64, "app": "9.9", "parts": entries}).to_string();
    let content: Vec<u8> = parts
        .iter()
        .flat_map(|(_, _, b)| b.iter().copied())
        .collect();
    forged_with_list(list.as_bytes(), &content)
}

pub fn forged_with_list(list: &[u8], content: &[u8]) -> Vec<u8> {
    let mut body = u32::try_from(list.len()).unwrap().to_be_bytes().to_vec();
    body.extend(list);
    body.extend(content);
    forged_body(&body)
}

pub fn forged_body(body: &[u8]) -> Vec<u8> {
    let mut file = b"JARVISBK".to_vec();
    file.extend(1u16.to_be_bytes());
    file.extend([0u8; 42]);
    file.extend(u32::try_from(body.len()).unwrap().to_be_bytes());
    file.extend(body);
    with_checksum(file)
}

/// `file` with the checksum of what is in it at its end.
pub fn with_checksum(mut file: Vec<u8>) -> Vec<u8> {
    let sum = Sha256::digest(&file);
    file.extend(sum);
    file
}

/// `file` with its last 32 bytes made right again.
pub fn rechecked(file: &[u8]) -> Vec<u8> {
    with_checksum(file[..file.len() - 32].to_vec())
}

pub fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub const EVERYTHING: Take = Take {
    skills: true,
    workflows: true,
    routines: true,
};

/// `phone` after taking `take` over from `backup`, read back from the JSON the shell saves.
pub fn restored(phone: &Phone, backup: &Backup, take: Take) -> Phone {
    let Merged {
        skills,
        workflows,
        memory,
    } = backup.merge(phone, take, NOW).unwrap();
    Phone::read(
        &skills.unwrap_or_else(|| phone.skills.to_json().unwrap()),
        &workflows.unwrap_or_else(|| phone.workflows.to_json().unwrap()),
        &memory.unwrap_or_else(|| phone.memory.to_json().unwrap()),
    )
    .unwrap()
}

/// Everything `before` holds is in `after`, unchanged, and what came with it is switched off.
pub fn only_added(before: &Phone, after: &Phone) {
    for s in before.skills.list() {
        assert_eq!(after.skills.get(&s.id), Some(s));
    }
    for s in after.skills.list() {
        assert!(before.skills.get(&s.id).is_some() || !s.enabled);
    }
    for w in before.workflows.list() {
        assert_eq!(after.workflows.get(&w.id), Some(w));
    }
    for w in after.workflows.list() {
        assert!(before.workflows.get(&w.id).is_some() || !w.enabled);
    }
    for f in before.memory.flows.flows() {
        assert_eq!(after.memory.flows.get(&f.id), Some(f));
    }
    for f in after.memory.flows.flows() {
        let own = before.memory.flows.get(&f.id).is_some();
        assert!(own || f.steps.iter().all(|s| s.place.is_none()));
    }
    assert_eq!(before.memory.approved_apps, after.memory.approved_apps);
    assert_eq!(before.memory.profile, after.memory.profile);
    assert_eq!(before.memory.log, after.memory.log);
}
