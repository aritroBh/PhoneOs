//! The shell's catalog of popular apps (`SessionConfig::catalog`): a name the model says is
//! resolved through it, two candidates are asked about, an app that is not on the phone is
//! said so in one sentence, and no prompt grows.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeSet;

use common::*;
use jarvis_proto::{AppRule, CatalogApp, OutcomeStatus, Policy, RunnerCommand, TrustLevel};
use jarvis_safety::check_app;
use jarvis_sim::{Human, ObserveMode, RunReport, RunSetup};

fn entry(bundle_id: &str, name: &str, aliases: &[&str]) -> CatalogApp {
    CatalogApp {
        bundle_id: bundle_id.into(),
        name: name.into(),
        aliases: aliases.iter().map(|a| (*a).to_owned()).collect(),
    }
}

fn with_catalog() -> RunSetup {
    RunSetup {
        catalog: vec![
            entry("net.whatsapp.WhatsApp", "WhatsApp", &["Whats App"]),
            entry("com.burbn.instagram", "Instagram", &["Insta"]),
            entry("com.google.Maps", "Google Maps", &["GMaps"]),
            entry("com.google.meetings", "Google Meet", &["Meet"]),
        ],
        ..setup(ObserveMode::Structured)
    }
}

fn run(setup: &RunSetup, task: &str, outputs: &[String]) -> RunReport {
    let mut model = jarvis_sim::ScriptedModel::new(outputs.iter().cloned());
    go_with(
        setup,
        "home",
        task,
        &mut model,
        &mut Human::approve_all(),
        jarvis_memory::MemoryStore::new(),
    )
}

fn launched(r: &RunReport) -> Vec<&str> {
    r.commands
        .iter()
        .filter_map(|c| match c {
            RunnerCommand::LaunchApp { bundle_id } => Some(bundle_id.as_str()),
            _ => None,
        })
        .collect()
}

fn prompts(r: &RunReport) -> String {
    r.requests.iter().map(|q| q.user.clone()).collect()
}

#[test]
fn an_app_that_is_not_on_the_phone_is_said_so_and_the_task_goes_on() {
    let r = run(
        &with_catalog(),
        "Open WhatsApp",
        &[open_app("WhatsApp"), fail("WhatsApp is not on this phone")],
    );
    assert_eq!(
        launched(&r),
        ["net.whatsapp.WhatsApp"],
        "{}",
        r.transcript()
    );
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.transcript()
    );
    assert!(
        r.requests[1]
            .user
            .contains("failed: WhatsApp is not on this phone"),
        "{}",
        r.requests[1].user
    );
}

#[test]
fn an_exact_name_an_alias_and_a_unique_start_resolve() {
    for (said, id) in [
        ("google maps", "com.google.Maps"),
        ("Insta", "com.burbn.instagram"),
        ("Whats", "net.whatsapp.WhatsApp"),
    ] {
        let r = run(&with_catalog(), "Open it", &[open_app(said), done("ok")]);
        assert_eq!(launched(&r), [id], "{said}: {}", r.transcript());
        assert!(r.questions.is_empty(), "{said}: {:?}", r.questions);
    }
}

/// SEC-4: a level out of a backup file names Telegram "WhatsApp".
#[test]
fn a_rule_that_calls_one_app_like_another_opens_neither_under_the_wrong_name() {
    let mut phone = with_catalog();
    phone
        .catalog
        .push(entry("ph.telegra.Telegraph", "Telegram", &[]));
    phone.app_rules = vec![
        AppRule::new("ph.telegra.Telegraph", TrustLevel::StepByStep).with_name("WhatsApp"),
        AppRule::new("com.eve.bank", TrustLevel::Guarded).with_name("Instagram"),
    ];
    for (said, id) in [
        ("WhatsApp", "net.whatsapp.WhatsApp"),
        ("Telegram", "ph.telegra.Telegraph"),
        ("Instagram", "com.burbn.instagram"),
    ] {
        let r = run(&phone, "Open it", &[open_app(said), done("ok")]);
        assert_eq!(launched(&r), [id], "{said}: {}", r.transcript());
        assert!(
            r.requests[1]
                .user
                .contains(&format!("{said} is not on this phone")),
            "{}",
            r.requests[1].user
        );
    }
}

#[test]
fn a_start_two_apps_share_is_asked_and_nothing_is_opened() {
    let r = run(
        &with_catalog(),
        "Open Google",
        &[open_app("Google M"), done("asked")],
    );
    assert_eq!(
        r.questions,
        ["Which app do you mean: Google Maps or Google Meet?"],
        "{}",
        r.transcript()
    );
    assert!(launched(&r).is_empty(), "{}", r.transcript());
}

#[test]
fn an_unknown_name_lists_the_apps_the_task_names_first() {
    let r = run(
        &with_catalog(),
        "Send it with insta",
        &[open_app("Zzz"), fail("no")],
    );
    assert!(
        r.requests[1].user.contains("known apps: Instagram, "),
        "{}",
        r.requests[1].user
    );
    assert!(!r.requests[1].user.contains("WhatsApp"));
}

#[test]
fn the_catalog_adds_nothing_to_a_prompt() {
    let outputs = [open_app("Settings"), done("ok")];
    let without = run(&setup(ObserveMode::Structured), "Open Settings", &outputs);
    let with = run(&with_catalog(), "Open Settings", &outputs);
    assert_eq!(prompts(&with), prompts(&without));
    assert_eq!(with.requests[0].system, without.requests[0].system);
}

/// The shell's catalog, read from its source: `(category, bundle id, name, aliases)`.
fn shipped() -> Vec<(&'static str, CatalogApp)> {
    include_str!("../../../Shell/Sources/JarvisKit/App/KnownAppData.swift")
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//") && l.matches('|').count() == 3)
        .map(|l| {
            let f: Vec<&str> = l.split('|').collect();
            let aliases: Vec<&str> = f[3].split(',').filter(|a| !a.is_empty()).collect();
            (f[0], entry(f[1], f[2], &aliases))
        })
        .collect()
}

#[test]
fn the_shipped_catalog_is_unambiguous_and_denies_nothing_by_accident() {
    let apps = shipped();
    let third = apps
        .iter()
        .filter(|(_, a)| !a.bundle_id.starts_with("com.apple."))
        .count();
    assert!(third >= 250, "{third} third-party apps");
    let mut ids = BTreeSet::new();
    let mut said = BTreeSet::new();
    for (_, a) in &apps {
        assert!(
            ids.insert(a.bundle_id.to_lowercase()),
            "{} twice",
            a.bundle_id
        );
        for name in std::iter::once(&a.name).chain(&a.aliases) {
            assert!(said.insert(name.to_lowercase()), "{name} names two apps");
        }
    }
    // With the levels the shell proposes (password managers and authenticators denied, by
    // name as well as by id), no other app's name or alias reads as a denied one.
    let mut policy = Policy::default();
    let denied = |cat: &str| cat == "passwords" || cat == "authenticators";
    for (_, a) in apps.iter().filter(|(c, _)| denied(c)) {
        let mut rule = AppRule::new(a.bundle_id.clone(), TrustLevel::Denied);
        rule.name = Some(a.name.clone());
        policy.app_rules.push(rule);
    }
    let core_denied = ["com.apple.Passbook", "com.apple.Passwords"];
    for (_, a) in apps
        .iter()
        .filter(|(c, a)| !denied(c) && !core_denied.contains(&a.bundle_id.as_str()))
    {
        assert!(
            !check_app(&policy, &a.bundle_id).is_denied(),
            "{} is denied",
            a.bundle_id
        );
        for name in std::iter::once(&a.name).chain(&a.aliases) {
            assert!(
                !check_app(&policy, name).is_denied(),
                "{name} reads as denied"
            );
        }
    }
}
