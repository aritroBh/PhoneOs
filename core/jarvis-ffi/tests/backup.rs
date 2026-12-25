#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The backup file through the calls Swift makes. The rules are tested in `jarvis-backup`.

use jarvis_core_ffi::*;

const PASSPHRASE: &str = "four plain words here";
const SKILLS: &str = r#"{"schema_version":1,"skills":[{"id":"garden","name":"Garden","triggers":["water it"],"enabled":true},{"id":"gate","name":"Gate","instructions":"The gate code is 471193."}]}"#;
const WORKFLOWS: &str = r#"{"schema_version":1,"workflows":[{"id":"daily","name":"Daily","enabled":true,"trigger":{"type":"phrase","text":"good morning"},"steps":[{"type":"notify","text":"Hi"}]}]}"#;
const MEMORY: &str = r#"{"flows":{"flows":[{"id":"x","app_bundle_id":"com.apple.Preferences","intent_key":"disable wifi","steps":[{"called":"Wi-Fi","app_bundle_id":"com.apple.Preferences","action":{"type":"tap"}}]}]},"approved_apps":["com.example.bank"]}"#;

fn stores() -> BackupStores {
    BackupStores {
        skills_json: SKILLS.to_owned(),
        workflows_json: WORKFLOWS.to_owned(),
        memory_json: MEMORY.to_owned(),
    }
}

fn empty() -> BackupStores {
    BackupStores {
        skills_json: String::new(),
        workflows_json: String::new(),
        memory_json: String::new(),
    }
}

fn entropy() -> Vec<u8> {
    (0u8..32).map(|i| i.wrapping_mul(73)).collect()
}

fn file(passphrase: Option<&str>) -> Vec<u8> {
    make_backup(
        stores(),
        Some(r#"{"max_steps":7}"#.to_owned()),
        Some(r#"{"records":[]}"#.to_owned()),
        "0.1.0".to_owned(),
        1_766_600_000_000,
        passphrase.map(str::to_owned),
        entropy(),
    )
    .unwrap()
}

/// The gate's own answer: the longest id wins whatever its case, and without a rule the mode
/// counts, also for an app whose id goes on after a trusted one's.
#[test]
fn what_counts_for_an_app_is_what_the_gate_finds() {
    let rule = |id: &str, level| AppRule {
        bundle_id_prefix: id.to_owned(),
        level,
        name: None,
    };
    let policy = Policy {
        mode: PolicyMode::StepByStep,
        app_rules: vec![
            rule("com.Bank.*", TrustLevel::Denied),
            rule("com.bank.demo", TrustLevel::Trusted),
        ],
        ..api::default_policy().unwrap()
    };
    let apps = [
        "com.bank.app",
        "com.bank.demo",
        "com.bank.demo.other",
        "com.bankother",
        "com.apple.Passwords",
    ];
    let levels = backup_app_levels(policy, apps.map(str::to_owned).to_vec()).unwrap();
    let said: Vec<_> = levels.iter().map(|l| (l.level, l.by_rule)).collect();
    assert_eq!(
        said,
        [
            (TrustLevel::Denied, true),
            (TrustLevel::Trusted, true),
            (TrustLevel::Denied, true),
            (TrustLevel::StepByStep, false),
            (TrustLevel::Denied, true),
        ]
    );
}

#[test]
fn made_opened_planned_and_merged() {
    let summary = backup_summary(stores()).unwrap();
    assert_eq!(
        (summary.skills, summary.workflows, summary.routines),
        (1, 1, 1)
    );
    assert_eq!(
        summary.left_out,
        [BackupLeftOut {
            kind: BackupPartKind::Skills,
            name: "Gate".to_owned(),
            holds_secret: true
        }]
    );

    for passphrase in [Some(PASSPHRASE), None] {
        let file = file(passphrase);
        assert_eq!(
            backup_needs_passphrase(file.clone()),
            Ok(passphrase.is_some())
        );
        let backup = JarvisBackup::open(file, passphrase.map(str::to_owned))
            .ok()
            .unwrap();
        let info = backup.info();
        assert_eq!(info.made_ms, 1_766_600_000_000);
        assert_eq!(info.app_version, "0.1.0");
        assert_eq!(info.settings_json.as_deref(), Some(r#"{"max_steps":7}"#));
        assert_eq!(info.history_json.as_deref(), Some(r#"{"records":[]}"#));
        assert!(info.newer.is_empty() && info.refused.is_empty() && info.unknown_parts == 0);

        let plan = backup.plan(empty(), 5).unwrap();
        assert!(plan.skills[0].was_on && !plan.skills[0].skill.enabled);
        assert!(plan.workflows[0].was_on && !plan.workflows[0].workflow.enabled);
        assert_eq!(plan.routines[0].words, "disable wifi");
        assert_eq!(
            plan.routines[0].steps,
            [
                "Tap “Wi-Fi” (in com.apple.Preferences)",
                // Said since the list names what is left to the model.
                "Let the model look whether it is done",
            ]
        );
        assert_eq!(plan.skills[0].fate, BackupFate::Added);
        assert_eq!(
            backup.plan(stores(), 5).unwrap().skills[0].fate,
            BackupFate::Here
        );
        assert!(!plan.skills[0].replaces_unreadable && !plan.workflows[0].replaces_unreadable);
        let unreadable =
            |key: &str, id: &str| format!(r#"{{"{key}":[{{"id":"{id}","name":42}}]}}"#);
        let damaged = BackupStores {
            skills_json: unreadable("skills", &plan.skills[0].skill.id),
            workflows_json: unreadable("workflows", &plan.workflows[0].workflow.id),
            memory_json: String::new(),
        };
        let plan = backup.plan(damaged, 5).unwrap();
        assert!(plan.skills[0].replaces_unreadable && plan.workflows[0].replaces_unreadable);

        let take = |on| BackupTake {
            skills: on,
            workflows: on,
            routines: on,
        };
        let merged = backup.merge(empty(), take(true), 5).unwrap();
        // The merged stores load where the shell loads them.
        let skills = JarvisSkills::new(merged.skills_json.unwrap()).unwrap();
        assert_eq!(skills.list().unwrap().len(), 1);
        assert!(!skills.has_load_issues().unwrap());
        let workflows = JarvisWorkflows::new(merged.workflows_json.unwrap()).unwrap();
        assert_eq!(workflows.list().unwrap().len(), 1);
        let memory = merged.memory_json.unwrap();
        assert!(memory.contains("disable wifi") && !memory.contains("com.example.bank"));
        let none = backup.merge(empty(), take(false), 5).unwrap();
        assert!(none.skills_json.is_none() && none.workflows_json.is_none());
        assert!(none.memory_json.is_none());
    }
}

#[test]
fn errors_say_what_is_wrong_and_quote_nothing() {
    let good = file(Some(PASSPHRASE));
    let open = |bytes: Vec<u8>, p: Option<&str>| {
        JarvisBackup::open(bytes, p.map(str::to_owned))
            .err()
            .unwrap()
    };
    let mut flipped = good.clone();
    flipped[100] ^= 1;
    assert_eq!(
        open(good.clone(), Some("another passphrase")),
        BackupFileError::WrongPassphrase
    );
    assert_eq!(open(good.clone(), None), BackupFileError::PassphraseNeeded);
    assert_eq!(open(good[..99].to_vec(), None), BackupFileError::CutShort);
    assert_eq!(open(flipped, None), BackupFileError::Damaged);
    assert_eq!(open(b"PK".to_vec(), None), BackupFileError::NotABackup);
    let most = usize::try_from(backup_max_file_bytes()).unwrap();
    assert_eq!(open(vec![0; most + 1], None), BackupFileError::TooLarge);

    let make = |stores, passphrase: &str, entropy| {
        make_backup(
            stores,
            None,
            None,
            String::new(),
            0,
            Some(passphrase.to_owned()),
            entropy,
        )
        .err()
        .unwrap()
    };
    assert_eq!(
        make(stores(), "short", entropy()),
        BackupFileError::WeakPassphrase {
            problem: BackupPassphraseProblem::TooShort
        }
    );
    assert_eq!(
        make(stores(), PASSPHRASE, vec![0; 32]),
        BackupFileError::Entropy
    );
    let damaged = BackupStores {
        skills_json: "{".to_owned(),
        ..stores()
    };
    assert_eq!(
        make(damaged.clone(), PASSPHRASE, entropy()),
        BackupFileError::Phone {
            kind: BackupPartKind::Skills
        }
    );
    assert!(backup_summary(damaged).is_err());
}

#[test]
fn passphrases() {
    assert_eq!(backup_min_passphrase_chars(), 10);
    assert_eq!(backup_passphrase_problem(PASSPHRASE.to_owned()), None);
    assert_eq!(
        backup_passphrase_problem("0123456789".to_owned()),
        Some(BackupPassphraseProblem::OnlyDigits)
    );
    assert_eq!(
        backup_passphrase_problem("ababababab".to_owned()),
        Some(BackupPassphraseProblem::Repetitive)
    );
}
