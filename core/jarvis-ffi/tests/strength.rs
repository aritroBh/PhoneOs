//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md): what leaves the
//! bridge while the phone is locked, and calls whose answer nothing looked at.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_core_ffi::*;
use jarvis_remote as r;

/// Test entropy (splitmix64): looks random to the hub's check. The app passes fresh bytes
/// from the system.
struct Rng(u64);

impl Rng {
    fn bytes(&mut self) -> Vec<u8> {
        let mut out = Vec::with_capacity(32);
        while out.len() < 32 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            out.extend_from_slice(&(z ^ (z >> 31)).to_le_bytes());
        }
        out
    }
}

/// Nothing of the screen is handed to the hub while the phone is locked, while the run waits
/// for the unlock, or while the screen is one the owner keeps out: each of the three is
/// enough. (The hub drops the text once more by the same three.)
#[test]
fn no_screen_text_leaves_the_bridge_while_the_phone_is_locked() {
    let text = |locked: bool, waiting: bool, hidden: bool| {
        let progress = SessionProgress {
            step: 3,
            phase: Phase::Acting,
            last_action: None,
            app: Some(SETTINGS.into()),
            model_calls: 3,
            parse_retries: 0,
            waiting_for_unlock: waiting,
            locked_wait_ms: 0,
            locked_total_ms: 0,
            fresh_looks: 0,
            stale_plans: 0,
            screen_locked: locked,
            screen_hidden: hidden,
            owner_need: None,
            owner_wait_ms: 0,
        };
        let event = LocalEvent::Progress {
            progress,
            screen: Some(settings_screen()),
        };
        match r::LocalEvent::try_from(event) {
            Ok(r::LocalEvent::Progress { screen_text, .. }) => screen_text,
            _ => panic!("a progress"),
        }
    };
    let open = text(false, false, false).expect("the screen's text");
    assert!(open.contains("Wi-Fi"), "{open}");
    assert_eq!(text(true, false, false), None, "locked");
    assert_eq!(text(false, true, false), None, "waiting for the unlock");
    assert_eq!(text(false, false, true), None, "kept out");
}

/// A lock screen that arrives as the runner's text shows messages; the live view draws none
/// of them and keeps none.
#[test]
fn a_lock_screen_read_as_text_is_not_drawn() {
    let drawn = |locked: bool| {
        let v = JarvisViewer::new(CoreViewerConfig {
            max_steps: 200,
            frames_enabled: false,
            known_apps: vec![],
            own_apps: vec![],
            rules: None,
        })
        .unwrap();
        let look = Effect::Observe { screenshot: false };
        let snapshot = RunnerSnapshot {
            device_locked: locked,
            ..snapshot(wifi_text(true))
        };
        v.feed(CoreViewerUpdate::EffectCompleted {
            effect: look,
            event: Event::ObservedRunnerText { snapshot },
        })
        .unwrap();
        let kept = String::from_utf8(v.encode().unwrap()).unwrap();
        (v.timeline().unwrap().screens[0].element_count, kept)
    };
    let (elements, kept) = drawn(false);
    assert!(elements > 0 && kept.contains("Wi-Fi"));
    let (elements, kept) = drawn(true);
    assert_eq!(elements, 0);
    assert!(!kept.contains("Wi-Fi"), "{kept}");
}

/// Carries bytes both ways until neither side has anything to say; what the client reports.
fn talk(
    hub: &JarvisRemoteHub,
    conn: u64,
    client: &JarvisRemoteClient,
    fx: Vec<HubEffect>,
) -> Vec<ClientEvent> {
    let mut seen = Vec::new();
    let mut to_client = fx;
    while !to_client.is_empty() {
        let mut to_phone = Vec::new();
        for e in to_client.drain(..) {
            if let HubEffect::Send { bytes, .. } = e {
                for ev in client.receive(bytes).unwrap() {
                    match ev {
                        ClientEvent::Send { bytes } => to_phone.push(bytes),
                        other => seen.push(other),
                    }
                }
            }
        }
        for bytes in to_phone {
            to_client.extend(hub.receive(conn, bytes, 2_000).unwrap());
        }
    }
    seen
}

/// A device that asked to be paired: who is connected is told as it is, and the owner can
/// turn the device away before it is confirmed.
#[test]
fn the_phone_knows_who_is_connected_and_turns_a_device_away() {
    let mut rng = Rng(3);
    let hub = JarvisRemoteHub::new(String::new(), "Phone".into()).unwrap();
    let offer = hub.open_pairing(1_000, rng.bytes()).unwrap();
    let client = JarvisRemoteClient::pair(offer.code, "Mac".into(), rng.bytes()).unwrap();
    assert!(!client.is_connected().unwrap());
    assert_eq!(hub.connection_count().unwrap(), 0);

    let fx = hub.connection_opened(1, 1_500, rng.bytes()).unwrap();
    assert_eq!(hub.connection_count().unwrap(), 1);
    assert!(!hub.is_authenticated(1).unwrap());
    talk(&hub, 1, &client, fx);
    assert!(client.is_connected().unwrap());
    assert!(hub.is_authenticated(1).unwrap() && !hub.is_authenticated(2).unwrap());

    let waiting = hub.pending_devices().unwrap();
    let id = waiting[0].device.id.clone();
    let stranger = "00".repeat(id.len() / 2);
    assert!(hub.revoke_device(2_500, stranger.clone()).is_err());
    assert_eq!(hub.device_locked_until_ms(id.clone()).unwrap(), 0);
    let fx = hub.revoke_device(2_500, id.clone()).unwrap();
    let closed = |fx: &[HubEffect]| {
        fx.iter()
            .any(|e| matches!(e, HubEffect::Close { conn_id: 1, .. }))
    };
    assert!(closed(&fx), "{fx:?}");
    assert!(hub.pending_devices().unwrap().is_empty());
    assert!(hub.revoke_device(2_600, id).is_err(), "already gone");
    assert_eq!(hub.connection_count().unwrap(), 0);
}

/// A connection that ended is forgotten, and so is one whose device could not be stored.
#[test]
fn an_ended_connection_is_forgotten() {
    let mut rng = Rng(4);
    let hub = JarvisRemoteHub::new(String::new(), "Phone".into()).unwrap();
    hub.connection_opened(7, 1_000, rng.bytes()).unwrap();
    hub.connection_closed(7, 1_100).unwrap();
    assert_eq!(hub.connection_count().unwrap(), 0);

    hub.connection_opened(8, 1_200, rng.bytes()).unwrap();
    let fx = hub.store_write_failed().unwrap();
    let closes = |e: &HubEffect| matches!(e, HubEffect::Close { conn_id: 8, .. });
    assert!(fx.iter().any(closes), "{fx:?}");
    assert_eq!(hub.connection_count().unwrap(), 0);
}

/// The owner closed the pairing screen: its code is worth nothing any more.
#[test]
fn a_cancelled_code_pairs_nobody() {
    let paired = |cancel: bool| {
        let mut rng = Rng(5);
        let hub = JarvisRemoteHub::new(String::new(), "Phone".into()).unwrap();
        let offer = hub.open_pairing(1_000, rng.bytes()).unwrap();
        if cancel {
            hub.cancel_pairing().unwrap();
            assert!(!hub.is_pairing_open().unwrap());
        }
        let client = JarvisRemoteClient::pair(offer.code, "Mac".into(), rng.bytes()).unwrap();
        let fx = hub.connection_opened(1, 1_500, rng.bytes()).unwrap();
        talk(&hub, 1, &client, fx);
        (
            client.is_connected().unwrap(),
            hub.pending_devices().unwrap().len(),
        )
    };
    assert_eq!(paired(false), (true, 1));
    assert_eq!(paired(true), (false, 0));
}

/// Where a workflow stands: not finished while it waits for an answer, with that effect to
/// show again; finished with nothing to do.
#[test]
fn a_workflow_tells_whether_it_is_over() {
    let ask = Workflow {
        id: "night".into(),
        name: "Night".into(),
        enabled: true,
        trigger: Trigger::Manual,
        steps: vec![Step::AskOwner {
            question: "Lights off?".into(),
        }],
        on_failure: OnFailure::Stop,
        created_ms: 0,
        updated_ms: 0,
        runs: 0,
        last_run_ms: None,
        last_outcome: None,
    };
    let run = JarvisWorkflowRun::new(ask, default_run_limits().unwrap()).unwrap();
    let skills = JarvisSkills::new(String::new()).unwrap();
    assert!(!run.is_finished().unwrap());
    let effect = run.step(1, WorkflowEvent::Start, skills).unwrap();
    assert!(!run.is_finished().unwrap());
    assert_eq!(run.pending().unwrap(), Some(effect));
    run.finish(2).unwrap();
    assert!(run.is_finished().unwrap());
}
