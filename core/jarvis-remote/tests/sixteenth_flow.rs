//! Sixteenth review, Part A (remote): the confinement question (Rule T) is phone only and
//! the hub refuses a remote approval of it; no lock-screen text reaches a remote device
//! (F9), whatever the shell passes.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_proto::{
    Action, CompactScreen, Element, OutcomeStatus, OwnerNeed, Phase, Progress, Rect, Role, Size,
};
use jarvis_remote::{ClientMessage, HubEffect, LocalEvent, RemotePermissions, ServerMessage};
use jarvis_safety::{evaluate_confined, Decision, ScreenSource};

fn el(index: u32, role: Role, label: &str) -> Element {
    Element {
        index,
        role,
        label: label.to_owned(),
        value: None,
        placeholder: None,
        frame: Rect::new(16.0, 60.0 * f64::from(index), 361.0, 44.0),
        enabled: true,
        focused: false,
        selected: false,
        secure: false,
        fingerprint: u64::from(index),
    }
}

fn viewer() -> (Rig, Link) {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("Mac");
    let p = RemotePermissions {
        see_screen_text: true,
        approve: true,
        ..RemotePermissions::NEW_DEVICE
    };
    rig.set_permissions(&mut link, &creds, p);
    rig.request(&mut link, ClientMessage::Subscribe);
    (rig, link)
}

/// A keypad tap after the task read Messages: asked for the flow alone, phone only; a
/// paired device with "approve for you" cannot approve it.
#[test]
fn the_flow_question_is_never_approved_remotely() {
    let s = CompactScreen {
        app_bundle_id: "com.apple.mobilesafari".to_owned(),
        app_name: Some("Safari".to_owned()),
        size: Size::new(393.0, 852.0),
        keyboard_visible: false,
        elements: vec![
            el(1, Role::StaticText, "Enter the code"),
            el(2, Role::Button, "4"),
        ],
        cues: Default::default(),
    };
    let req = match evaluate_confined(
        &jarvis_proto::Policy::default(),
        &Action::Tap { element: 2 },
        &s,
        None,
        ScreenSource::Typed,
        None,
        &[],
        &["Open the page"],
        &["Messages".to_owned()],
    ) {
        Decision::Confirm(r) => r,
        d => panic!("not asked: {d:?}"),
    };
    assert!(req.phone_only);
    let (mut rig, mut conn) = viewer();
    rig.request(
        &mut conn,
        ClientMessage::StartTask {
            text: "open the page".into(),
        },
    );
    let fx = rig.local(LocalEvent::ConfirmRequested { request: req });
    let msgs = deliver(&mut conn, &fx);
    assert!(msgs.iter().any(|m| matches!(
        m,
        ServerMessage::ConfirmPending {
            can_approve: false,
            ..
        }
    )));
    let request_id = rig.hub.pending_request_id().unwrap();
    let (fx, _) = rig.request(
        &mut conn,
        ClientMessage::Decision {
            request_id,
            approved: true,
        },
    );
    assert!(
        !actions(&fx)
            .iter()
            .any(|a| matches!(a, HubEffect::Decide { approved: true, .. })),
        "a remote device approved letting what Jarvis read in Messages reach a page"
    );
}

fn progress(locked: bool, waiting: bool) -> LocalEvent {
    LocalEvent::Progress {
        progress: Progress {
            step: 1,
            phase: if waiting {
                Phase::WaitingForUnlock
            } else {
                Phase::Observing
            },
            waiting_for_unlock: waiting,
            screen_locked: locked,
            ..Progress::default()
        },
        screen_text: Some("Bank: your code is 482913".into()),
    }
}

fn screen_text_of(msgs: &[ServerMessage]) -> Option<String> {
    msgs.iter().find_map(|m| match m {
        ServerMessage::Progress { screen_text, .. } => Some(screen_text.clone()),
        _ => None,
    })?
}

/// F9: the screen text of a locked observation (or while the session waits for an unlock)
/// is dropped by the hub, whatever the shell passed; an unlocked one is sent.
#[test]
fn lock_screen_text_never_reaches_a_remote() {
    for (locked, waiting) in [(true, false), (false, true), (true, true)] {
        let (mut rig, mut link) = viewer();
        let msgs = rig.local_to(&mut link, progress(locked, waiting));
        assert!(
            msgs.iter()
                .any(|m| matches!(m, ServerMessage::Progress { .. })),
            "no progress at all"
        );
        assert_eq!(
            screen_text_of(&msgs),
            None,
            "locked {locked}, waiting {waiting}"
        );
    }
    let (mut rig, mut link) = viewer();
    let msgs = rig.local_to(&mut link, progress(false, false));
    assert!(screen_text_of(&msgs).is_some());
}

/// Signing in: the question names the account and the wait says what is needed. A paired
/// device hears neither, whatever it may see otherwise, and cannot answer.
#[test]
fn a_paired_device_hears_nothing_of_a_sign_in() {
    let (mut rig, mut link) = viewer();
    let mut ask = confirm_event(
        jarvis_proto::RiskCategory::Credential,
        "Sign in to Acme with the saved password for alex@example.com?",
    );
    if let LocalEvent::ConfirmRequested { request } = &mut ask {
        request.phone_only = true;
    }
    let msgs = rig.local_to(&mut link, ask);
    let told: Vec<&ServerMessage> = msgs
        .iter()
        .filter(|m| matches!(m, ServerMessage::ConfirmPending { .. }))
        .collect();
    let [ServerMessage::ConfirmPending {
        summary,
        can_approve: false,
        ..
    }] = told[..]
    else {
        panic!("{msgs:?}");
    };
    assert!(
        !summary.contains("alex") && !summary.contains("Acme"),
        "{summary}"
    );

    let (mut rig, mut link) = viewer();
    let msgs = rig.local_to(
        &mut link,
        LocalEvent::Progress {
            progress: Progress {
                step: 2,
                phase: Phase::WaitingForOwner,
                owner_need: Some(jarvis_proto::OwnerNeed::Identity),
                owner_wait_ms: 4_000,
                app: Some("com.apple.LocalAuthenticationUIService".into()),
                last_action: Some(Action::Tap { element: 4 }),
                ..Progress::default()
            },
            screen_text: Some("TextField \"Email\" value=\"alex@example.com\"".into()),
        },
    );
    assert_eq!(screen_text_of(&msgs), None);
    assert!(msgs.iter().any(|m| matches!(
        m,
        ServerMessage::Progress {
            phase: Phase::WaitingForUser,
            ..
        }
    )));
    let told = format!("{msgs:?}");
    for hidden in ["face", "authentication", "tap"] {
        assert!(!told.to_lowercase().contains(hidden), "{hidden}: {told}");
    }
}

const NOBODY_CAME: &str = "Task stopped: it waited too long for a step only you can do";

/// `private`: the screen is one no device may see, and an end says what is the owner's alone.
fn step(phase: Phase, need: Option<OwnerNeed>, app: &str, private: bool) -> LocalEvent {
    LocalEvent::Progress {
        progress: Progress {
            step: 3,
            phase,
            owner_need: need,
            app: Some(app.into()),
            last_action: Some(Action::Tap { element: 4 }),
            screen_hidden: private,
            private_end: private && phase == Phase::Finished,
            ..Progress::default()
        },
        screen_text: Some("Pay $4.99 with Visa".into()),
    }
}

/// How the task ends that the last of `steps` came before, as each of three devices is told it:
/// one that sees everything, a new one, and the one whose task it is, when it was away.
fn told_of_the_end(steps: &[LocalEvent], status: OutcomeStatus, summary: &str) -> Vec<String> {
    let mut rig = Rig::new();
    let sees_all = RemotePermissions {
        see_screen_text: true,
        ..RemotePermissions::NEW_DEVICE
    };
    let (mut reader, reads) = rig.pair("Mac");
    rig.set_permissions(&mut reader, &reads, sees_all);
    let (mut other, _) = rig.pair("iPad");
    let (mut own, owns) = rig.pair("iPhone");
    rig.set_permissions(&mut own, &owns, sees_all);
    for link in [&mut reader, &mut other] {
        rig.request(link, ClientMessage::Subscribe);
    }
    let text = "Buy the ticket".into();
    let (fx, _) = rig.request(&mut own, ClientMessage::StartTask { text });
    let id = task_id(&fx);
    rig.hub.connection_closed(own.conn);
    let mut heard = [String::new(), String::new()];
    let mut tell = |rig: &mut Rig, event: LocalEvent| {
        let fx = rig.local(event);
        for (link, heard) in [&mut reader, &mut other].into_iter().zip(&mut heard) {
            *heard += &format!("{:?}", deliver(link, &fx));
        }
    };
    tell(&mut rig, started(id));
    for event in steps {
        tell(&mut rig, event.clone());
    }
    tell(&mut rig, finished(id, status, summary));
    let mut again = rig.connect(&owns);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    [heard[0].clone(), heard[1].clone(), format!("{msgs:?}")].to_vec()
}

/// Nobody comes for Apple Pay, and the task ends with a sentence that says for what Jarvis
/// waited and where. The sheet's process says the same. Every device hears that the task
/// waited too long for its owner, one that comes back later too, and nothing else.
/// Failed before: the app came with every progress, the sentence with the end; and a device
/// without the words was told that the phone had stayed locked.
#[test]
fn the_end_of_a_wait_says_neither_where_nor_for_what() {
    let sheet = "com.apple.PassbookUIService";
    let pay = Some(OwnerNeed::ApplePay);
    let summary = "Stopped: Jarvis waited 10 min for you in Acme, for Apple Pay (the limit is 10 min). Nothing went wrong with the task; run it again when you have the phone at hand.";
    let ends = |private: bool| {
        [
            step(Phase::WaitingForOwner, pay, sheet, false),
            // The step that ends the task: it waits for nothing any more.
            step(Phase::Finished, None, sheet, private),
        ]
    };
    // Also when the core did not say so of this last step.
    for private in [true, false] {
        for told in told_of_the_end(&ends(private), OutcomeStatus::Interrupted, summary) {
            assert!(told.contains(NOBODY_CAME), "{told}");
            for secret in ["Passbook", "Acme", "Apple Pay", "Visa", "tap", "locked"] {
                assert!(!told.contains(secret), "{secret}: {told}");
            }
        }
    }
    // The look that ends a wait well is one of the wait; what comes after it is not.
    let acme = "com.example.acme";
    let over = [
        step(Phase::WaitingForOwner, pay, sheet, false),
        step(Phase::Thinking, None, acme, false),
    ];
    let reader = &told_of_the_end(&over, OutcomeStatus::Success, "Bought.")[0];
    assert!(
        !reader.contains(acme) && !reader.contains("Visa"),
        "{reader}"
    );
    assert!(reader.contains("Bought."), "{reader}");
    let later = [&over[..], &[step(Phase::Observing, None, acme, false)]].concat();
    let locked = "Stopped: the phone stayed locked for 30 min (the limit is 30 min).";
    let reader = &told_of_the_end(&later, OutcomeStatus::Interrupted, locked)[0];
    assert!(reader.contains(acme) && reader.contains("Visa"), "{reader}");
    assert!(
        reader.contains(locked) && !reader.contains(NOBODY_CAME),
        "{reader}"
    );
}

/// A task that came to an app the owner denies ends there. Which app, and why, is on the
/// phone; a device hears that the safety policy stopped the task, or that it failed. A stop
/// for another reason keeps its words. Failed before: the sentence and the progress named it.
#[test]
fn a_denied_app_is_not_named_to_a_device() {
    let bank = "com.example.bank";
    let at_it = [step(Phase::Finished, None, bank, true)];
    let stopped = "Stopped: com.example.bank is on the deny list, so Jarvis will not operate it.";
    let failed = "Not confirmed: the last step failed (com.example.bank is on the deny list).";
    for (status, summary, general) in [
        (
            OutcomeStatus::Blocked,
            stopped,
            "Task stopped by the safety policy",
        ),
        (OutcomeStatus::Failed, failed, "Task failed"),
    ] {
        for told in told_of_the_end(&at_it, status, summary) {
            assert!(told.contains(general), "{told}");
            assert!(!told.contains("bank") && !told.contains("deny"), "{told}");
        }
    }
    let elsewhere = [step(Phase::Finished, None, "com.example.shop", false)];
    let summary = "Blocked: the owner already declined a payment action.";
    let told = told_of_the_end(&elsewhere, OutcomeStatus::Blocked, summary);
    assert!(
        told[0].contains(summary) && told[2].contains(summary),
        "{told:?}"
    );
}

/// What one task ended with says nothing about the next one.
#[test]
fn a_new_task_starts_without_the_wait_of_the_last() {
    let (mut rig, mut link) = viewer();
    let need = Some(OwnerNeed::Password);
    rig.local_to(&mut link, started(None));
    rig.local_to(
        &mut link,
        step(Phase::WaitingForOwner, need, "com.example.acme", false),
    );
    rig.local_to(
        &mut link,
        finished(None, OutcomeStatus::Cancelled, "Cancelled by the owner."),
    );
    rig.local_to(&mut link, started(None));
    let locked = "Stopped: the phone stayed locked for 30 min.";
    let told = rig.local_to(
        &mut link,
        finished(None, OutcomeStatus::Interrupted, locked),
    );
    assert!(format!("{told:?}").contains(locked), "{told:?}");
}
