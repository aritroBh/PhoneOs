//! The shell's catalog of popular apps (`SessionConfig::catalog`): a name the model says is
//! resolved through it, two candidates are asked about, an app that is not on the phone is
//! said so in one sentence, and no prompt grows.

mod common;

use common::*;
use jarvis_proto::{CatalogApp, OutcomeStatus, RunnerCommand};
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
