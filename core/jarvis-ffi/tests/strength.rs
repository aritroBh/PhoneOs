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
use jarvis_core_ffi::api::{screen_digest_hex, shortcut_tool_prefix};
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
            private_end: false,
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

/// The text of a QR code is anybody's. Only what the phone's pairing sheet shows is a code, and
/// once that sheet is closed the device knows that it came too late.
#[test]
fn a_scanned_code_is_the_phones_own_or_none() {
    let mut rng = Rng(6);
    let hub = JarvisRemoteHub::new(String::new(), "Phone".into()).unwrap();
    let offer = hub.open_pairing(1_000, rng.bytes()).unwrap();
    let scanned = remote_scanned_code(offer.qr_payload);
    assert!(!format!("{scanned:?}").contains(&offer.code));
    assert_eq!(
        scanned,
        RemoteScannedCode::Code {
            code: offer.code.clone()
        }
    );
    for (text, is) in [
        ("https://example.org/menu", RemoteScannedCode::NotJarvis),
        (offer.code.as_str(), RemoteScannedCode::NotJarvis),
        ("jarvis-remote:3:x", RemoteScannedCode::OtherVersion),
    ] {
        assert_eq!(remote_scanned_code(text.into()), is, "{text}");
    }

    hub.cancel_pairing().unwrap();
    let client = JarvisRemoteClient::pair(offer.code, "Mac".into(), rng.bytes()).unwrap();
    assert_eq!(client.phone_shows_code().unwrap(), None);
    let fx = hub.connection_opened(1, 1_500, rng.bytes()).unwrap();
    talk(&hub, 1, &client, fx);
    assert_eq!(client.phone_shows_code().unwrap(), Some(false));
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
        from_file: false,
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

/// A live view of its own, on the phone or on a controller.
fn live_view() -> std::sync::Arc<JarvisViewer> {
    JarvisViewer::new(CoreViewerConfig {
        max_steps: 200,
        frames_enabled: false,
        known_apps: vec![],
        own_apps: vec![],
        rules: None,
    })
    .unwrap()
}

/// A Mac watches while the phone runs one task after the other, each with a live view of its
/// own (the app makes one per run). It shows the second task, with nothing of the first left
/// in it.
#[test]
fn a_controller_never_mixes_two_runs() {
    let mut rng = Rng(6);
    let hub = JarvisRemoteHub::new(String::new(), "Phone".into()).unwrap();
    let offer = hub.open_pairing(1_000, rng.bytes()).unwrap();
    let mac = JarvisRemoteClient::pair(offer.code, "Mac".into(), rng.bytes()).unwrap();
    let shown = live_view();
    let fx = hub.connection_opened(1, 1_500, rng.bytes()).unwrap();
    talk(&hub, 1, &mac, fx);
    let id = mac.device_id().unwrap().unwrap();
    let fx = hub.confirm_device(2_100, id.clone()).unwrap();
    talk(&hub, 1, &mac, fx);
    let words = RemotePermissions {
        see_screen_text: true,
        ..new_device_remote_permissions().unwrap()
    };
    let fx = hub.set_permissions(2_150, id.clone(), words).unwrap();
    talk(&hub, 1, &mac, fx);
    let fx = hub.set_watch_screen(2_200, id, true).unwrap();
    talk(&hub, 1, &mac, fx);
    // What the phone sends goes to the Mac's own view.
    let watch = |fx: Vec<HubEffect>| {
        for e in fx {
            let HubEffect::Send { bytes, .. } = e else {
                continue;
            };
            let written = bytes.len() as u64;
            for v in mac.receive_all(bytes).unwrap().viewer {
                if let RemoteViewerEvent::Delta { bytes }
                | RemoteViewerEvent::Snapshot { bytes, .. } = v
                {
                    shown.apply_delta(bytes).unwrap();
                }
            }
            assert!(hub.written(1, written, 3_000).unwrap().is_empty());
        }
    };
    watch(
        hub.receive(1, mac.start_watching().unwrap(), 2_300)
            .unwrap(),
    );

    let mut updates = Vec::new();
    drive_updates(|u| updates.push(u), || {});
    let run = |updates: &[CoreViewerUpdate]| {
        let phone = live_view();
        for u in updates {
            let hub = std::sync::Arc::clone(&hub);
            let fed = phone.feed_and_stream(u.clone(), hub, 3_000).unwrap();
            watch(fed.effects);
        }
        let steps = |v: &JarvisViewer| v.timeline().unwrap().steps;
        assert_eq!(steps(&shown), steps(&phone));
        steps(&shown).len()
    };
    let all = run(&updates);
    assert!(all > 1, "{all}");
    // The second one has only just begun.
    let begun = run(&updates[..updates.len() / 2]);
    assert!(begun < all, "{begun} of {all}");

    // Something unreadable arrives: the Mac's view says that it needs a new start.
    assert!(!shown.needs_resync().unwrap());
    shown.apply_delta(b"{".to_vec()).unwrap();
    assert!(shown.needs_resync().unwrap());
}

/// Stepping back in the live view: what is drawn says which step it is, that it stands still
/// or plays, and how far along the run it is.
#[test]
fn what_is_drawn_says_where_a_replay_stands() {
    let v = live_view();
    drive_updates(
        |u| {
            v.feed(u).unwrap();
        },
        || {},
    );
    let at = |now_ms: f64| {
        let query = CoreSceneQuery {
            now_ms,
            reduce_motion: false,
            view_width: 196.5,
            view_height: 426.0,
            image_width: 0.0,
            image_height: 0.0,
        };
        let s = v.scene(query).unwrap();
        (s.replay_current, s.playing, s.fraction)
    };
    assert_eq!(at(60_000.0), (Some(2), false, 1.0), "the end");
    let act = |action, now_ms| v.replay(action, now_ms, false).unwrap();
    act(CoreReplayAction::StepBack, 70_000.0);
    assert_eq!(at(70_100.0), (Some(1), false, 0.0));
    act(CoreReplayAction::TogglePlay, 70_200.0);
    let (current, playing, _) = at(70_300.0);
    assert!(current.is_some() && playing);
    act(CoreReplayAction::GoLive, 70_400.0);
    assert_eq!(at(70_500.0), (Some(2), false, 1.0));
}

/// Three small answers the app builds on: what the name of a Shortcut's tool begins with,
/// the digest a question carries for its screen, and an error for an id that names nothing.
#[test]
fn the_small_answers_are_the_cores_own() {
    assert_eq!(shortcut_tool_prefix(), jarvis_proto::SHORTCUT_TOOL_PREFIX);
    let screen = jarvis_proto::Screen::from(settings_screen());
    assert_eq!(
        screen_digest_hex(settings_screen()).unwrap(),
        jarvis_observe::screen_digest(&screen).to_hex()
    );
    let hub = JarvisRemoteHub::new(String::new(), "Phone".into()).unwrap();
    assert!(hub.device_locked_until_ms("nobody".into()).is_err());
}
