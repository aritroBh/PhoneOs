//! The list of the phone's skills and workflows: what a device learns from it, and what not.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_remote::{
    CatalogEntry, CatalogParam, ClientMessage, DenyReason, LocalEvent, RemotePermissions,
    ServerMessage, MAX_CATALOG_TEXT_CHARS, MAX_SKILL_ARGS, MAX_SKILL_ARG_KEY_CHARS,
};

fn entry(id: &str, name: &str, summary: &str) -> CatalogEntry {
    CatalogEntry {
        id: id.into(),
        name: name.into(),
        summary: summary.into(),
        params: vec![],
    }
}

fn param(name: &str, description: &str, required: bool) -> CatalogParam {
    CatalogParam {
        name: name.into(),
        description: description.into(),
        required,
    }
}

/// The list as a device that may start tasks gets it.
fn listed(
    skills: Vec<CatalogEntry>,
    workflows: Vec<CatalogEntry>,
) -> (Rig, Link, Vec<CatalogEntry>, Vec<CatalogEntry>) {
    let mut rig = Rig::new();
    let (mut mac, _) = rig.pair("Mac");
    rig.local(LocalEvent::CatalogChanged { skills, workflows });
    let (_, msgs) = rig.request(&mut mac, ClientMessage::ListSkills);
    let [ServerMessage::Skills { skills, workflows }] = msgs.as_slice() else {
        panic!("{msgs:?}");
    };
    (rig, mac, skills.clone(), workflows.clone())
}

#[test]
fn the_list_says_which_values_a_skill_asks_for() {
    let mut text = entry("text-someone", "Text someone", "Sends a message");
    text.params = vec![
        param("who", "Who gets it", true),
        param("sign_off", "", false),
    ];
    let (_, _, skills, workflows) = listed(
        vec![text.clone()],
        vec![entry("morning", "Morning", "3 steps")],
    );
    assert_eq!(skills, [text]);
    // An entry that asks for nothing reads as it did before there was the field.
    let json = String::from_utf8(
        ServerMessage::Skills { skills, workflows }
            .to_bytes()
            .unwrap(),
    )
    .unwrap();
    assert!(
        json.contains(r#"{"id":"morning","name":"Morning","summary":"3 steps"}"#),
        "{json}"
    );
}

/// Fields come and go between versions: neither an older phone's entry nor a newer one's makes
/// the whole list unreadable.
#[test]
fn an_entry_of_an_older_and_of_a_newer_phone_is_read() {
    let json = br#"{"type":"skills","workflows":[],"skills":[
        {"id":"old","name":"Old","summary":""},
        {"id":"new","name":"New","summary":"","icon":"moon",
         "params":[{"name":"who","kind":"person"}]}]}"#;
    let mut new = entry("new", "New", "");
    new.params = vec![param("who", "", false)];
    assert_eq!(
        ServerMessage::from_bytes(json).unwrap(),
        ServerMessage::Skills {
            skills: vec![entry("old", "Old", ""), new],
            workflows: vec![],
        }
    );
}

/// The id is made from the name and is sent as it is, so masking the name would not do.
#[test]
fn a_secret_in_a_name_does_not_leave_the_phone() {
    let mut gate = entry("open-the-gate", "Open the gate", "The PIN is 4711");
    gate.params = vec![param("code", "Mine is: password hunter22", true)];
    let (mut rig, mut mac, skills, workflows) = listed(
        vec![
            entry(
                "log-in-with-password-hunter22",
                "Log in with password hunter22",
                "",
            ),
            // Renamed since: the id keeps the first name.
            entry("pay-with-the-pin-4711", "Pay the parking", ""),
            gate,
        ],
        vec![
            entry(
                "home-with-password-hunter22",
                "Home with password hunter22",
                "2 steps",
            ),
            entry("home", "Home", "2 steps"),
        ],
    );
    let ids = |list: &[CatalogEntry]| list.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&skills), ["open-the-gate"]);
    assert_eq!(ids(&workflows), ["home"]);
    let sent = format!("{skills:?}{workflows:?}");
    assert!(
        !sent.contains("hunter22") && !sent.contains("4711"),
        "{sent}"
    );
    // What is not listed is not started either, and its name does not reach the log.
    for msg in [
        ClientMessage::RunSkill {
            id: "log-in-with-password-hunter22".into(),
            args: Default::default(),
        },
        ClientMessage::RunWorkflow {
            id: "home-with-password-hunter22".into(),
        },
    ] {
        let (fx, msgs) = rig.request(&mut mac, msg);
        assert_eq!(
            msgs,
            [ServerMessage::Denied {
                reason: DenyReason::UnknownSkill
            }]
        );
        assert!(actions(&fx).is_empty());
        assert!(!format!("{:?}", audits(&fx)).contains("hunter22"));
    }
}

/// Everyday names stay in the list.
#[test]
fn a_harmless_name_is_listed() {
    let names = [
        "Bedtime",
        "Reset my password",
        "Report 2024",
        "Alarm 0630",
        "Text Mom",
        "Wi-Fi off",
        "Call the bank",
        "Card game night",
        "Pin the message",
    ];
    let slug = |n: &str| n.to_lowercase().replace(' ', "-");
    let all: Vec<_> = names.iter().map(|n| entry(&slug(n), n, "")).collect();
    let (_, _, skills, _) = listed(all.clone(), vec![]);
    assert_eq!(skills, all);
}

#[test]
fn a_value_that_could_not_be_sent_back_is_not_asked_for() {
    let longest = "k".repeat(MAX_SKILL_ARG_KEY_CHARS);
    let mut e = entry("a", "A", "");
    e.params = vec![
        param("", "no name", true),
        param("wh\u{200b}o", "an invisible character", true),
        param(&format!("{longest}k"), "too long", true),
        param(&longest, &"d".repeat(MAX_CATALOG_TEXT_CHARS + 1), true),
    ];
    let mut many = entry("b", "B", "");
    many.params = (0..=MAX_SKILL_ARGS)
        .map(|i| param(&format!("p{i}"), "", true))
        .collect();
    let (_, _, skills, _) = listed(vec![e, many], vec![]);
    let [a, b] = skills.as_slice() else {
        panic!("{skills:?}")
    };
    let [only] = a.params.as_slice() else {
        panic!("{a:?}")
    };
    assert_eq!(only.name, longest);
    assert_eq!(only.description.chars().count(), MAX_CATALOG_TEXT_CHARS);
    assert_eq!(b.params.len(), MAX_SKILL_ARGS);
}

/// Nothing of it reaches a device that may not start tasks, whatever else it may see.
#[test]
fn a_device_that_may_not_start_tasks_gets_no_list() {
    let mut rig = Rig::new();
    let (mut mac, creds) = rig.pair("Mac");
    rig.local(LocalEvent::CatalogChanged {
        skills: vec![entry("bedtime", "Bedtime", "")],
        workflows: vec![],
    });
    let watcher = RemotePermissions {
        start_tasks: false,
        see_progress: true,
        see_screen_text: true,
        approve: true,
    };
    rig.set_permissions(&mut mac, &creds, watcher);
    let (_, msgs) = rig.request(&mut mac, ClientMessage::ListSkills);
    assert_eq!(
        msgs,
        [ServerMessage::Denied {
            reason: DenyReason::NotPermitted
        }]
    );
}
