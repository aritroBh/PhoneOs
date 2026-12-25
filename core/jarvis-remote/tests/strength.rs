//! Lines of the hub and the client that no test noticed when they were broken
//! (docs/TEST-STRENGTH.md): who is told what, which old message is refused, and what a
//! limit does exactly at its edge.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::BTreeMap;

use common::*;
use jarvis_proto::{Action, ConfirmRequest, OutcomeStatus, RiskCategory};
use jarvis_remote::codec::{encode_record, Kind};
use jarvis_remote::crypto::{
    check_entropy, derive_device_key, pair_client_mac, pair_key, pick_index, Channel, Ephemeral,
    Side, Transcript, MAC_LEN, MIN_DISTINCT_ENTROPY_BYTES, NONCE_LEN, PUBLIC_LEN,
};
use jarvis_remote::viewer::base64_decode;
use jarvis_remote::{
    clean_name, parse_code, AuditEvent, CatalogEntry, ClientCredentials, ClientError, ClientEvent,
    ClientMessage, CloseReason, DenyReason, DeviceId, DeviceStore, ErrorCode, HubEffect, HubError,
    LocalEvent, MessageError, PairingSecret, RemoteClient, RemotePermissions, Secret32,
    ServerMessage, ViewerEndReason, ViewerMessage, ViewerRequest, MAX_CONNECTIONS,
    MAX_CONNECTIONS_PER_DEVICE, MAX_DELTA_BASE64, MAX_DELTA_BYTES, MAX_DEVICES,
    MAX_DEVICE_NAME_BYTES, MAX_HANDSHAKES, MAX_ID_CHARS, MAX_PLAINTEXT_LEN, MAX_SKILL_ARGS,
    MAX_TASK_TEXT_CHARS, PENDING_CONFIRM_TTL_MS, PREAUTH_AUDIT_WINDOW_MS, RATE_MAX_MESSAGES,
    RATE_WINDOW_MS,
};

/// Everything a device can be allowed, approving included.
const EVERYTHING: RemotePermissions = RemotePermissions {
    start_tasks: true,
    see_progress: true,
    see_screen_text: true,
    approve: true,
};

fn entry(id: &str, name: &str, summary: &str) -> CatalogEntry {
    CatalogEntry {
        id: id.into(),
        name: name.into(),
        summary: summary.into(),
        params: vec![],
    }
}

/// The bytes of a hand-made pairing request for `name`, as a device that knows the code
/// but not our client would send it.
fn hand_made_pair_request(code: &str, name: &str, hello: &[u8], seed: u64) -> Vec<u8> {
    // hello = length (4), version, kind, Np, Ep, commitment.
    let np: [u8; NONCE_LEN] = hello[6..6 + NONCE_LEN].try_into().unwrap();
    let ep: [u8; PUBLIC_LEN] = hello[6 + NONCE_LEN..6 + NONCE_LEN + PUBLIC_LEN]
        .try_into()
        .unwrap();
    let eph = Ephemeral::remote(&entropy(seed)).unwrap();
    let t = Transcript {
        np,
        nc: eph.nonce,
        ep,
        er: eph.public,
    };
    let key = pair_key(&parse_code(code).unwrap()).unwrap();
    let mac = pair_client_mac(&key, &t, name).unwrap();
    let mut body = Vec::new();
    body.extend_from_slice(&t.nc);
    body.extend_from_slice(&t.er);
    body.push(u8::try_from(name.len()).unwrap());
    body.extend_from_slice(name.as_bytes());
    body.extend_from_slice(&mac);
    encode_record(Kind::PairRequest, &body)
}

/// Whether the phone takes a pairing request for a device that calls itself `name`.
fn phone_pairs_with(name: &str) -> bool {
    let mut rig = Rig::new();
    let seed = rig.seed();
    let offer = rig.hub.open_pairing(rig.now, &seed).unwrap();
    let conn = rig.conn_id();
    let seed = rig.seed();
    let hello = sends(&rig.hub.connection_opened(conn, rig.now, &seed), conn);
    let request = hand_made_pair_request(&offer.code, name, &hello, 77);
    let fx = rig.hub.receive(conn, &request, rig.now);
    closed(&fx, conn).is_none() && !sends(&fx, conn).is_empty()
}

// ---- pairing: proofs, names, codes ---------------------------------------------------------

/// The controller pairs only with a phone that proves it knows the code: whichever part of
/// the phone's answer is wrong (the device id, the proof, the confirmation value), the
/// controller stores no key.
#[test]
fn a_controller_refuses_a_phone_whose_pairing_answer_is_wrong_anywhere() {
    let mut rig = Rig::new();
    let seed = rig.seed();
    let offer = rig.hub.open_pairing(rig.now, &seed).unwrap();
    let conn = rig.conn_id();
    let seed = rig.seed();
    let hello = sends(&rig.hub.connection_opened(conn, rig.now, &seed), conn);
    let controller = || {
        let mut c = RemoteClient::pair(&offer.code, "Mac", &entropy(900)).unwrap();
        let sent = c.receive(&hello).unwrap();
        (c, sent)
    };
    let (_, sent) = controller();
    let [ClientEvent::Send { bytes: request }] = &sent[..] else {
        panic!("{sent:?}")
    };
    let answer = sends(&rig.hub.receive(conn, request, rig.now), conn);
    // Unchanged, it pairs.
    let (mut honest, _) = controller();
    honest.receive(&answer).unwrap();
    assert!(honest.credentials().is_some());

    let payload = 6..answer.len();
    assert_eq!(payload.len(), 16 + MAC_LEN + 32, "id, proof, confirmation");
    for at in payload {
        let mut forged = answer.clone();
        forged[at] ^= 0x01;
        let (mut c, _) = controller();
        assert_eq!(c.receive(&forged), Err(ClientError::Auth), "byte {at}");
        assert!(c.credentials().is_none(), "byte {at}");
        assert!(!c.is_connected(), "byte {at}");
    }
}

/// A device's name is shown to the owner on the phone. A device that knows the code but
/// sends a name our own client would have cleaned (turned-around text, control characters,
/// doubled blanks) or none at all is refused, not shown.
#[test]
fn the_phone_refuses_a_device_name_that_is_not_clean() {
    assert!(phone_pairs_with("Kitchen iPad"));
    for bad in [
        "",
        "Mac\u{202E}koobcaM",
        "Mac\nConfirm: yes",
        "Mac  Book",
        " Mac",
    ] {
        assert!(!phone_pairs_with(bad), "{bad:?}");
    }
}

/// The longest allowed name still pairs, and one byte more does not.
#[test]
fn a_device_name_may_be_exactly_the_limit_and_no_longer() {
    assert!(phone_pairs_with(&"m".repeat(MAX_DEVICE_NAME_BYTES)));
    assert!(!phone_pairs_with(&"m".repeat(MAX_DEVICE_NAME_BYTES + 1)));
    // Cleaning keeps the bound also when the cut falls on a blank between two words.
    for before in MAX_DEVICE_NAME_BYTES - 3..=MAX_DEVICE_NAME_BYTES {
        let long = format!("{} bc", "a".repeat(before));
        assert!(
            clean_name(&long).len() <= MAX_DEVICE_NAME_BYTES,
            "{before}: {}",
            clean_name(&long)
        );
    }
}

/// Stored names are checked with the same limit when the phone starts.
#[test]
fn a_store_with_the_longest_name_loads_and_a_longer_one_is_refused() {
    let mut rig = Rig::new();
    let longest = "m".repeat(MAX_DEVICE_NAME_BYTES);
    rig.pair(&longest);
    let json = rig.hub.to_json().to_string();
    assert_eq!(
        DeviceStore::from_json(&json).unwrap().devices[0].name,
        longest
    );
    let longer = json.replace(&longest, &format!("{longest}m"));
    assert!(DeviceStore::from_json(&longer).is_err());
}

/// Two pairing codes are equal only when they are the same code.
#[test]
fn different_pairing_codes_are_not_equal() {
    let code = PairingSecret::from_bytes([1; 20]);
    let mut other = [1; 20];
    other[19] = 2;
    assert!(code == PairingSecret::from_bytes([1; 20]));
    assert!(code != PairingSecret::from_bytes(other));
}

/// Entropy needs 16 different byte values: 16 are enough, 15 are refused.
#[test]
fn entropy_is_refused_below_sixteen_different_bytes() {
    let with = |distinct: usize| -> Vec<u8> {
        (0..32u8)
            .map(|i| i % u8::try_from(distinct).unwrap())
            .collect()
    };
    assert!(check_entropy(&with(MIN_DISTINCT_ENTROPY_BYTES)).is_ok());
    assert!(check_entropy(&with(MIN_DISTINCT_ENTROPY_BYTES - 1)).is_err());
}

/// Which unfinished handshake makes room for a newcomer is random. If it were always the
/// same one, a flood from the network could aim at the owner's.
#[test]
fn the_handshake_that_makes_room_can_be_any_of_them() {
    let mut hit = vec![0u32; MAX_HANDSHAKES];
    for seed in 0..2_000 {
        hit[pick_index(&entropy(seed), seed, 1_000 + seed, MAX_HANDSHAKES)] += 1;
    }
    // About 62 each; none is left out and none is a favourite.
    assert!(hit.iter().all(|n| (20..=130).contains(n)), "{hit:?}");
}

/// After one frame that does not authenticate, a channel sends nothing more either.
#[test]
fn a_channel_that_saw_a_forged_frame_is_silent_from_then_on() {
    let (phone, remote) = (
        Ephemeral::phone(&entropy(1), 1, 1).unwrap(),
        Ephemeral::remote(&entropy(2)).unwrap(),
    );
    let t = Transcript {
        np: phone.nonce,
        nc: remote.nonce,
        ep: phone.public,
        er: remote.public,
    };
    let id = DeviceId([4; 16]);
    let dh = phone.agree(&remote.public).unwrap();
    let key = derive_device_key(&PairingSecret::from_bytes([3; 20]), &dh, &t, &id, "Mac").unwrap();
    let mut channel = Channel::new(Side::Phone, &key, &dh, id, &t).unwrap();
    assert!(channel.seal(b"before").is_ok());
    assert!(channel.open(&[0x41; 60]).is_err());
    assert!(channel.seal(b"after").is_err());
}

/// Wrong codes lock pairing for longer and longer, but at most a minute per code, so that
/// nobody on the network can keep the owner from pairing. The log names each lock, and none
/// once the minute is used up; the wrong codes are still counted.
#[test]
fn wrong_codes_are_logged_as_locks_only_while_they_lock() {
    let mut rig = Rig::new();
    let seed = rig.seed();
    rig.hub.open_pairing(rig.now, &seed).unwrap();
    let wrong = jarvis_remote::format_code(&PairingSecret::from_bytes([0x5a; 20]));
    let mut locks = Vec::new();
    for attempt in 1..=16 {
        let conn = rig.conn_id();
        let seed = rig.seed();
        let hello = sends(&rig.hub.connection_opened(conn, rig.now, &seed), conn);
        let request = hand_made_pair_request(&wrong, "Mac", &hello, 100 + attempt);
        let fx = rig.hub.receive(conn, &request, rig.now);
        assert_eq!(closed(&fx, conn), Some(CloseReason::AuthFailed));
        for a in audits(&fx) {
            if let AuditEvent::LockedOut { until_ms } = a {
                locks.push((attempt, until_ms - rig.now));
                rig.now = until_ms;
            }
        }
    }
    // The fifth wrong code locks for 5 s, then 10, 20, and the 25 s left of the minute.
    assert_eq!(locks, [(5, 5_000), (6, 10_000), (7, 20_000), (8, 25_000)]);
    assert_eq!(rig.hub.pairing_failed_attempts(), 16);
}

/// One refused stranger is one line in the log. The summary line appears only when there
/// was more to count.
#[test]
fn a_single_refused_connection_leaves_no_summary_of_others() {
    let mut rig = Rig::new();
    let refuse = |rig: &mut Rig| {
        let conn = rig.conn_id();
        let seed = rig.seed();
        rig.hub.connection_opened(conn, rig.now, &seed);
        rig.hub
            .receive(conn, &encode_record(Kind::Data, &[0; 40]), rig.now);
    };
    let summaries = |rig: &mut Rig| {
        rig.now += PREAUTH_AUDIT_WINDOW_MS;
        let fx = rig.hub.tick(rig.now);
        audits(&fx)
            .into_iter()
            .filter(|a| matches!(a, AuditEvent::PreAuthSuppressed { .. }))
            .collect::<Vec<_>>()
    };
    refuse(&mut rig);
    assert_eq!(summaries(&mut rig), vec![]);
    let since_ms = rig.now;
    for _ in 0..3 {
        refuse(&mut rig);
    }
    assert_eq!(
        summaries(&mut rig),
        vec![AuditEvent::PreAuthSuppressed { count: 2, since_ms }]
    );
}

// ---- replayed connect requests --------------------------------------------------------------

/// Sends a recorded connect request again on a new connection; gives back how the phone
/// closes it.
fn replay(rig: &mut Rig, request: &[u8]) -> Option<CloseReason> {
    let conn = rig.conn_id();
    let seed = rig.seed();
    rig.hub.connection_opened(conn, rig.now, &seed);
    closed(&rig.hub.receive(conn, request, rig.now), conn)
}

/// The phone remembers every recent connect request, not only the last one.
#[test]
fn an_older_connect_request_is_recognised_as_a_replay_too() {
    let mut rig = Rig::new();
    let (_, creds) = rig.pair("Mac");
    let first = rig.connect(&creds).sent[0].clone();
    rig.connect(&creds);
    let third = rig.connect(&creds).sent[0].clone();
    assert_eq!(replay(&mut rig, &first), Some(CloseReason::Replayed));
    assert_eq!(replay(&mut rig, &third), Some(CloseReason::Replayed));
}

/// Removing one device forgets that device's requests, not the others': a request recorded
/// from the iPad is still known after the Mac was removed.
#[test]
fn removing_one_device_keeps_the_replay_memory_of_the_others() {
    let mut rig = Rig::new();
    let (_, mac) = rig.pair("Mac");
    let (_, ipad) = rig.pair("iPad");
    let recorded = rig.connect(&ipad).sent[0].clone();
    rig.local(LocalEvent::DeviceRevoked {
        device_id: mac.device_id,
    });
    assert_eq!(replay(&mut rig, &recorded), Some(CloseReason::Replayed));
}

/// The same when a device goes because the owner never confirmed it.
#[test]
fn an_unconfirmed_device_that_expires_keeps_the_replay_memory_of_the_others() {
    let mut rig = Rig::new();
    let (_, ipad) = rig.pair("iPad");
    let recorded = rig.connect(&ipad).sent[0].clone();
    rig.pair_pending("Mac");
    rig.now += PENDING_CONFIRM_TTL_MS;
    let fx = rig.hub.tick(rig.now);
    assert!(audits(&fx).contains(&AuditEvent::PendingExpired));
    assert_eq!(replay(&mut rig, &recorded), Some(CloseReason::Replayed));
}

// ---- who is told what -----------------------------------------------------------------------

/// A device that may see progress but has not asked to follow gets none; it gets it while
/// it follows, and none after it stopped.
#[test]
fn progress_goes_only_to_a_device_that_follows() {
    let mut rig = Rig::new();
    let (mut mac, creds) = rig.pair("Mac");
    rig.set_permissions(&mut mac, &creds, EVERYTHING);
    rig.local(started(None));
    let step = |n| progress_event(n, Action::Look, Some("Inbox, 3 unread"));
    assert_eq!(rig.local_to(&mut mac, step(1)), vec![]);
    rig.request(&mut mac, ClientMessage::Subscribe);
    assert_eq!(rig.local_to(&mut mac, step(2)).len(), 1);
    rig.request(&mut mac, ClientMessage::Unsubscribe);
    assert_eq!(rig.local_to(&mut mac, step(3)), vec![]);
}

/// A follower hears that the owner started a task on the phone. A device that does not
/// follow hears only of the task it asked for itself.
#[test]
fn a_task_start_is_told_to_followers_and_to_the_device_that_asked() {
    let mut rig = Rig::new();
    let (mut follower, _) = rig.pair("Mac");
    let (mut other, _) = rig.pair("iPad");
    rig.request(&mut follower, ClientMessage::Subscribe);
    // The owner's own task.
    let fx = rig.local(started(None));
    assert_eq!(
        deliver(&mut follower, &fx),
        vec![ServerMessage::TaskStarted]
    );
    assert_eq!(deliver(&mut other, &fx), vec![]);
    let fx = rig.local(finished(None, OutcomeStatus::Success, "done"));
    assert_eq!(deliver(&mut follower, &fx).len(), 1);
    assert_eq!(deliver(&mut other, &fx), vec![]);
    // A task the iPad asked for, without following.
    let (fx, _) = rig.request(
        &mut other,
        ClientMessage::StartTask {
            text: "Turn on the lights".into(),
        },
    );
    let fx = rig.local(started(task_id(&fx)));
    assert_eq!(
        deliver(&mut follower, &fx),
        vec![ServerMessage::TaskStarted]
    );
    assert_eq!(deliver(&mut other, &fx), vec![ServerMessage::TaskStarted]);
}

/// The phone reports the start of a task with another id than the one a device just asked
/// for (an earlier request that started late): the device is not told that its task began,
/// and it is told when its own does.
#[test]
fn a_start_with_another_task_id_is_not_taken_for_the_requested_one() {
    let mut rig = Rig::new();
    let (mut mac, _) = rig.pair("Mac");
    let (fx, _) = rig.request(
        &mut mac,
        ClientMessage::StartTask {
            text: "Turn on the lights".into(),
        },
    );
    let mine = task_id(&fx).unwrap();
    assert_eq!(rig.local_to(&mut mac, started(Some(mine + 40))), vec![]);
    rig.local(finished(Some(mine + 40), OutcomeStatus::Success, "done"));
    assert_eq!(
        rig.local_to(&mut mac, started(Some(mine))),
        vec![ServerMessage::TaskStarted]
    );
}

/// A device that may approve is shown a question it can answer even when it does not
/// follow, and it is told when the owner answered on the phone. A question only the phone
/// may answer is not shown to it.
#[test]
fn a_device_that_may_approve_is_shown_its_questions_and_their_end() {
    let mut rig = Rig::new();
    let (mut mac, creds) = rig.pair("Mac");
    rig.set_permissions(&mut mac, &creds, EVERYTHING);
    rig.local(started(None));

    let shown = rig.local_to(
        &mut mac,
        confirm_event(RiskCategory::SendMessage, "Send \"On my way\" to Mom"),
    );
    assert!(
        matches!(
            shown[..],
            [ServerMessage::ConfirmPending {
                can_approve: true,
                ..
            }]
        ),
        "{shown:?}"
    );
    let id = rig.hub.pending_request_id().unwrap();
    assert_eq!(
        rig.resolve_to(&mut mac, true),
        vec![ServerMessage::ConfirmResolved { request_id: id }]
    );

    let phone_only = LocalEvent::ConfirmRequested {
        request: ConfirmRequest {
            category: RiskCategory::SendMessage,
            summary: "Tap \"Continue\". Sends: Note: \"482913\"".into(),
            app: "com.example.shop".into(),
            phone_only: true,
            ..Default::default()
        },
    };
    assert_eq!(rig.local_to(&mut mac, phone_only), vec![]);
    assert_eq!(rig.resolve_to(&mut mac, true), vec![]);
}

/// A device loses what it may no longer see, and nothing else: another device's view stays
/// as it is, and a device that may not follow tasks any more hears nothing of the one that
/// runs, not even that it does.
#[test]
fn a_lost_permission_takes_only_what_it_showed() {
    let mut rig = Rig::new();
    let (mut mac, creds) = rig.pair("Mac");
    let (mut ipad, ipad_creds) = rig.pair("iPad");
    for (link, creds) in [(&mut mac, &creds), (&mut ipad, &ipad_creds)] {
        rig.set_permissions(link, creds, EVERYTHING);
        rig.request(link, ClientMessage::Subscribe);
    }
    let fx = rig.local(started(None));
    deliver(&mut ipad, &fx);
    deliver(&mut mac, &fx);
    let fx = rig.local(progress_event(1, Action::Look, Some("Inbox, 3 unread")));
    deliver(&mut ipad, &fx);
    assert_eq!(deliver(&mut mac, &fx).len(), 1);

    let mut change = |permissions: RemotePermissions| {
        let fx = rig.local(LocalEvent::PermissionsChanged {
            device_id: creds.device_id,
            permissions,
        });
        assert_eq!(deliver(&mut ipad, &fx), vec![], "nothing changed for it");
        let mut told = deliver(&mut mac, &fx);
        assert_eq!(
            told.remove(0),
            ServerMessage::PermissionsChanged { permissions }
        );
        told
    };
    let no_approval = RemotePermissions {
        approve: false,
        ..EVERYTHING
    };
    assert_eq!(change(no_approval), vec![], "its picture stays");
    let no_text = RemotePermissions {
        see_screen_text: false,
        ..no_approval
    };
    let told = change(no_text);
    assert!(
        matches!(
            told[..],
            [ServerMessage::Progress {
                screen_text: None,
                app: None,
                ..
            }]
        ),
        "in place of the text it saw: {told:?}"
    );
    change(no_approval);
    let neither = RemotePermissions {
        see_progress: false,
        ..no_text
    };
    assert_eq!(change(neither), vec![]);
}

/// The iPad's own task ends and the connection breaks. A message that was on its way when
/// the end was sent does not prove that the iPad heard it: it is told again.
#[test]
fn a_message_sent_before_the_end_does_not_prove_it_was_heard() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    let text = "Open Notes".into();
    let (fx, _) = rig.request(&mut link, ClientMessage::StartTask { text });
    let id = task_id(&fx);
    rig.local_to(&mut link, started(id));
    let on_its_way = link.client.send(&ClientMessage::Ping).unwrap();
    rig.local(finished(id, OutcomeStatus::Success, "done"));
    rig.now += 1;
    rig.hub.receive(link.conn, &on_its_way, rig.now);
    rig.hub.connection_closed(link.conn);
    let mut again = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert!(
        matches!(msgs.first(), Some(ServerMessage::Finished { .. })),
        "{msgs:?}"
    );
}

/// A device that may not follow tasks learns that one is wanted only when it asked for it
/// itself, also before the task has started.
#[test]
fn only_the_device_that_asked_knows_of_a_task_that_has_not_started() {
    let mut rig = Rig::new();
    let start_only = RemotePermissions {
        start_tasks: true,
        see_progress: false,
        see_screen_text: false,
        approve: false,
    };
    let (mut mac, creds) = rig.pair("Mac");
    let (mut ipad, ipad_creds) = rig.pair("iPad");
    rig.set_permissions(&mut mac, &creds, start_only);
    rig.set_permissions(&mut ipad, &ipad_creds, start_only);
    let text = "Open Notes".into();
    rig.request(&mut mac, ClientMessage::StartTask { text });
    let mut busy = |link: &mut Link| {
        let (_, msgs) = rig.request(link, ClientMessage::Hello);
        match msgs[..] {
            [ServerMessage::Welcome { busy, .. }] => busy,
            _ => panic!("{msgs:?}"),
        }
    };
    assert_eq!(busy(&mut mac), Some(true));
    assert_eq!(busy(&mut ipad), None);
}

/// Turning the Live view off for one device leaves another device's running.
#[test]
fn turning_the_live_view_off_for_one_device_leaves_the_other_watching() {
    let mut rig = Rig::new();
    let (mut mac, mac_creds) = rig.pair("Mac");
    let (mut ipad, ipad_creds) = rig.pair("iPad");
    for (link, creds) in [(&mut mac, &mac_creds), (&mut ipad, &ipad_creds)] {
        rig.hub.set_watch_screen(creds.device_id, true, rig.now);
        let start = link
            .client
            .send_viewer(&ViewerRequest::StartWatching)
            .unwrap();
        let fx = rig.hub.receive(link.conn, &start, rig.now);
        link.client.receive_all(&sends(&fx, link.conn)).unwrap();
        assert!(rig.hub.is_watching(link.conn));
    }
    let fx = rig
        .hub
        .set_watch_screen(mac_creds.device_id, false, rig.now);
    assert!(!rig.hub.is_watching(mac.conn));
    assert!(rig.hub.is_watching(ipad.conn));
    assert!(sends(&fx, ipad.conn).is_empty());
    let ended = mac.client.receive_all(&sends(&fx, mac.conn)).unwrap();
    assert_eq!(
        ended.viewer,
        vec![jarvis_remote::ViewerEvent::Ended {
            reason: ViewerEndReason::PermissionRevoked
        }]
    );
}

/// The owner removes a device the phone does not know (already gone): nothing happens, no
/// write, no log line, whatever else is paired.
#[test]
fn removing_an_unknown_device_does_nothing() {
    let mut rig = Rig::new();
    rig.pair("Mac");
    rig.pair_pending("iPad");
    let fx = rig.local(LocalEvent::DeviceRevoked {
        device_id: DeviceId([0xEE; 16]),
    });
    assert_eq!(fx, vec![]);
}

/// Every message says its own name: it is what the phone's log shows for a refused
/// request, and it is the tag on the wire.
#[test]
fn a_refused_request_is_logged_by_the_name_it_has_on_the_wire() {
    let all = [
        ClientMessage::Hello,
        ClientMessage::StartTask { text: "x".into() },
        ClientMessage::RunSkill {
            id: "a".into(),
            args: BTreeMap::new(),
        },
        ClientMessage::RunWorkflow { id: "a".into() },
        ClientMessage::Cancel,
        ClientMessage::Decision {
            request_id: 1,
            approved: true,
        },
        ClientMessage::Subscribe,
        ClientMessage::Unsubscribe,
        ClientMessage::ListSkills,
        ClientMessage::Ping,
    ];
    for m in &all {
        let wire: serde_json::Value = serde_json::from_slice(&m.to_bytes().unwrap()).unwrap();
        assert_eq!(wire["type"], m.name());
    }
    let mut rig = Rig::new();
    let (mut mac, creds) = rig.pair("Mac");
    rig.set_permissions(&mut mac, &creds, RemotePermissions::NONE);
    let (fx, msgs) = rig.request(&mut mac, ClientMessage::ListSkills);
    assert_eq!(
        msgs,
        vec![ServerMessage::Denied {
            reason: DenyReason::NotPermitted
        }]
    );
    assert!(
        audits(&fx)
            .iter()
            .any(|a| matches!(a, AuditEvent::Denied { request, .. } if request == "list_skills")),
        "{fx:?}"
    );
}

/// A device that still waits for the owner's confirmation and sends a message this phone
/// does not know is told so; the phone does not mistake it for a Live view request.
#[test]
fn a_waiting_device_with_an_unknown_message_is_told_it_is_unknown() {
    let mut rig = Rig::new();
    let (mut mac, _) = rig.pair_pending("Mac");
    let bytes = mac.client.send_raw(br#"{"type":"open_sesame"}"#).unwrap();
    let (_, msgs) = rig.feed(&mut mac, &bytes);
    assert_eq!(
        msgs,
        vec![ServerMessage::Error {
            code: ErrorCode::UnknownMessage
        }]
    );
}

// ---- limits, on both sides of the edge --------------------------------------------------------

/// While a task runs, a flood is limited as ever; only the stop gets through.
#[test]
fn during_a_task_only_cancel_passes_the_rate_limit() {
    let mut rig = Rig::new();
    let (mut mac, _) = rig.pair("Mac");
    rig.local(started(None));
    rig.now += RATE_WINDOW_MS;
    let mut pongs = 0;
    for _ in 0..RATE_MAX_MESSAGES + 10 {
        let (_, msgs) = rig.request(&mut mac, ClientMessage::Ping);
        pongs += u32::from(msgs.contains(&ServerMessage::Pong));
    }
    assert_eq!(pongs, RATE_MAX_MESSAGES);
    let (fx, _) = rig.request(&mut mac, ClientMessage::Cancel);
    assert!(
        matches!(actions(&fx)[..], [HubEffect::CancelTask { .. }]),
        "{fx:?}"
    );
}

/// A task text of exactly the limit is taken, one more character is refused.
#[test]
fn a_task_text_may_be_exactly_the_limit() {
    for (chars, taken) in [
        (MAX_TASK_TEXT_CHARS, true),
        (MAX_TASK_TEXT_CHARS + 1, false),
    ] {
        let mut rig = Rig::new();
        let (mut mac, _) = rig.pair("Mac");
        let (fx, _) = rig.request(
            &mut mac,
            ClientMessage::StartTask {
                text: "a".repeat(chars),
            },
        );
        assert_eq!(task_id(&fx).is_some(), taken, "{chars}");
    }
}

/// A skill takes sixteen arguments and refuses a seventeenth.
#[test]
fn a_skill_may_have_exactly_the_most_arguments() {
    for (count, taken) in [(MAX_SKILL_ARGS, true), (MAX_SKILL_ARGS + 1, false)] {
        let mut rig = Rig::new();
        rig.local(LocalEvent::CatalogChanged {
            skills: vec![entry("morning", "Morning", "Reads the news")],
            workflows: vec![],
        });
        let (mut mac, _) = rig.pair("Mac");
        let args = (0..count).map(|i| (format!("k{i:02}"), "v".into()));
        let (fx, _) = rig.request(
            &mut mac,
            ClientMessage::RunSkill {
                id: "morning".into(),
                args: args.collect(),
            },
        );
        assert_eq!(task_id(&fx).is_some(), taken, "{count}");
    }
}

/// A message of exactly the frame limit is read and written, one byte more is not.
#[test]
fn a_message_may_be_exactly_the_frame_limit() {
    let mut ping = br#"{"type":"ping"}"#.to_vec();
    ping.resize(MAX_PLAINTEXT_LEN, b' ');
    assert_eq!(ClientMessage::from_bytes(&ping), Ok(ClientMessage::Ping));
    ping.push(b' ');
    assert_eq!(
        ClientMessage::from_bytes(&ping),
        Err(MessageError::TooLarge)
    );
    let start = |chars: usize| ClientMessage::StartTask {
        text: "a".repeat(chars),
    };
    let frame = start(0).to_bytes().unwrap().len();
    let longest = start(MAX_PLAINTEXT_LEN - frame);
    assert_eq!(longest.to_bytes().unwrap().len(), MAX_PLAINTEXT_LEN);
    let over = start(MAX_PLAINTEXT_LEN - frame + 1);
    assert_eq!(over.to_bytes(), Err(MessageError::TooLarge));
}

/// A Live view delta of exactly the limit goes through and comes back whole.
#[test]
fn a_live_view_delta_may_be_exactly_the_limit() {
    let longest = vec![7u8; MAX_DELTA_BYTES];
    let msg = ViewerMessage::delta(&longest).unwrap();
    let ViewerMessage::ViewerDelta { data } = &msg else {
        panic!()
    };
    assert_eq!(data.len(), MAX_DELTA_BASE64);
    assert_eq!(msg.payload(), Some(Ok(longest)));
    let over = vec![7u8; MAX_DELTA_BYTES + 1];
    assert_eq!(ViewerMessage::delta(&over), Err(MessageError::TooLarge));
}

/// One value has one spelling: stray bits after the padding are refused.
#[test]
fn a_live_view_payload_with_stray_padding_bits_is_refused() {
    assert_eq!(base64_decode("QQ==").as_deref(), Some(&b"A"[..]));
    assert_eq!(base64_decode("QR=="), None);
    assert_eq!(base64_decode("QUI=").as_deref(), Some(&b"AB"[..]));
    assert_eq!(base64_decode("QUJ="), None);
}

/// A skill without an id, or with one longer than the limit, cannot be named in a request:
/// it is not offered.
#[test]
fn a_skill_without_a_usable_id_is_not_offered() {
    let mut rig = Rig::new();
    let longest = "i".repeat(MAX_ID_CHARS);
    let too_long = "i".repeat(MAX_ID_CHARS + 1);
    rig.local(LocalEvent::CatalogChanged {
        skills: vec![
            entry("", "No id", ""),
            entry(&longest, "Longest id", ""),
            entry(&too_long, "Too long", ""),
        ],
        workflows: vec![],
    });
    let (mut mac, _) = rig.pair("Mac");
    let (_, msgs) = rig.request(&mut mac, ClientMessage::ListSkills);
    let [ServerMessage::Skills { skills, .. }] = &msgs[..] else {
        panic!("{msgs:?}")
    };
    let ids: Vec<&str> = skills.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, [longest.as_str()]);
    // Nor can a device run what was not offered.
    for (id, runs) in [(String::new(), false), (too_long, false), (longest, true)] {
        let run = ClientMessage::RunSkill {
            id,
            args: BTreeMap::new(),
        };
        let (fx, _) = rig.request(&mut mac, run);
        assert_eq!(task_id(&fx).is_some(), runs);
    }
}

/// A skill's name is often the task as the owner typed it, and its id repeats the words. With
/// a card number or a labelled code in either, no device is offered it, and none can run it.
/// That a device asked for the list is in the log, once a minute.
/// Failed before: name and id went out as they are, and the log said nothing.
#[test]
fn the_list_of_skills_is_masked_and_noted() {
    let mut rig = Rig::new();
    let number = "pay-with-4111-1111-1111-1111";
    rig.local(LocalEvent::CatalogChanged {
        skills: vec![
            entry(number, "Pay with 4111 1111 1111 1111", ""),
            // Renamed: the id still has the words.
            entry("login-with-code-482913", "Log in", ""),
            entry("timer", "Start timer", "Was: my code is 482913"),
        ],
        workflows: vec![
            entry("w-1", "Card 4111 1111 1111 1111", "2 steps"),
            entry("w-2", "Good morning", "3 steps"),
        ],
    });
    let (mut mac, _) = rig.pair("Mac");
    let (fx, msgs) = rig.request(&mut mac, ClientMessage::ListSkills);
    let [ServerMessage::Skills { skills, workflows }] = &msgs[..] else {
        panic!("{msgs:?}")
    };
    let names = |list: &[CatalogEntry]| -> Vec<String> {
        list.iter()
            .map(|e| format!("{}: {}", e.id, e.name))
            .collect()
    };
    assert_eq!(names(skills), ["timer: Start timer"]);
    assert_eq!(names(workflows), ["w-2: Good morning"]);
    let told = format!("{msgs:?}");
    assert!(!told.contains("4111") && !told.contains("482913"), "{told}");
    let run = ClientMessage::RunSkill {
        id: number.into(),
        args: BTreeMap::new(),
    };
    assert_eq!(task_id(&rig.request(&mut mac, run).0), None);

    let asked = |a: &AuditEvent| matches!(a, AuditEvent::Accepted { request, .. } if request == "list_skills");
    assert_eq!(audits(&fx).iter().filter(|a| asked(a)).count(), 1);
    let mut later = Vec::new();
    for _ in 0..5 {
        later.extend(rig.request(&mut mac, ClientMessage::ListSkills).0);
    }
    assert!(!audits(&later).iter().any(asked), "{later:?}");
    assert_eq!(times_logged(&rig.a_minute_later(&mut mac), asked), 5);
}

/// A list too long for one frame loses entries from the end of the longer list, and still
/// arrives: many skills never push the two workflows out, and a phone without workflows
/// answers too.
#[test]
fn a_long_skill_list_is_shortened_from_the_longer_list() {
    // Three bytes a character: 64 such entries are about 75 kB, one frame holds 64.
    let long = |i: usize| {
        entry(
            &format!("{i:03}{}", "\u{4e00}".repeat(125)),
            &"\u{4e00}".repeat(64),
            &"\u{4e00}".repeat(200),
        )
    };
    for workflows in [
        vec![entry("w1", "Commute", ""), entry("w2", "Bedtime", "")],
        vec![],
    ] {
        let mut rig = Rig::new();
        rig.local(LocalEvent::CatalogChanged {
            skills: (0..64).map(long).collect(),
            workflows: workflows.clone(),
        });
        let (mut mac, _) = rig.pair("Mac");
        let (_, msgs) = rig.request(&mut mac, ClientMessage::ListSkills);
        let [ServerMessage::Skills {
            skills,
            workflows: got,
        }] = &msgs[..]
        else {
            panic!("{msgs:?}")
        };
        assert_eq!(*got, workflows);
        assert!((40..64).contains(&skills.len()), "{}", skills.len());
        assert!(skills[0].id.starts_with("000"));
    }
}

/// Eight connections are the most, four devices with two each. A fifth device is refused
/// and nobody is thrown out for it: when it opens a connection to a full table, and also
/// when it opened one in time and the table filled up before it had proved who it is.
#[test]
fn a_full_table_refuses_a_newcomer_and_throws_nobody_out() {
    let mut rig = Rig::new();
    let mut devices: Vec<ClientCredentials> = Vec::new();
    for i in 0..=MAX_CONNECTIONS / MAX_CONNECTIONS_PER_DEVICE {
        let (link, creds) = rig.pair(&format!("Device {i}"));
        rig.hub.connection_closed(link.conn);
        devices.push(creds);
    }
    let newcomer = devices.pop().unwrap();
    let early = rig.conn_id();
    let seed = rig.seed();
    let hello = sends(&rig.hub.connection_opened(early, rig.now, &seed), early);
    let mut client = RemoteClient::connect(newcomer.clone(), &rig.seed()).unwrap();
    let events = client.receive(&hello).unwrap();
    let [ClientEvent::Send { bytes: proof }] = &events[..] else {
        panic!("{events:?}")
    };
    let mut open = Vec::new();
    for creds in &devices {
        for _ in 0..MAX_CONNECTIONS_PER_DEVICE {
            open.push(rig.connect(creds).conn);
        }
    }
    assert_eq!(open.len(), MAX_CONNECTIONS);

    let fx = rig.hub.receive(early, proof, rig.now);
    assert_eq!(closed(&fx, early), Some(CloseReason::TooManyConnections));
    let (late, fx, _) = rig.try_connect(&newcomer);
    assert_eq!(
        closed(&fx, late.conn),
        Some(CloseReason::TooManyConnections)
    );
    assert!(open.iter().all(|c| rig.hub.is_authenticated(*c)));
}

/// A device that has paired but not sent its first message yet holds a place too: with
/// seven devices and one such, the phone offers no further pairing until it is gone.
#[test]
fn a_device_in_the_middle_of_pairing_counts_against_the_limit() {
    let mut rig = Rig::new();
    for i in 0..MAX_DEVICES - 1 {
        let (link, _) = rig.pair(&format!("Device {i}"));
        rig.hub.connection_closed(link.conn);
    }
    // The eighth: the phone has accepted it, its first message has not come.
    let seed = rig.seed();
    let offer = rig.hub.open_pairing(rig.now, &seed).unwrap();
    let conn = rig.conn_id();
    let seed = rig.seed();
    let hello = sends(&rig.hub.connection_opened(conn, rig.now, &seed), conn);
    let request = hand_made_pair_request(&offer.code, "Eighth", &hello, 50);
    let fx = rig.hub.receive(conn, &request, rig.now);
    assert_eq!(closed(&fx, conn), None);
    assert!(rig.hub.is_authenticated(conn));
    let seed = rig.seed();
    assert_eq!(
        rig.hub.open_pairing(rig.now, &seed).err(),
        Some(HubError::TooManyDevices)
    );
    rig.hub.connection_closed(conn);
    assert!(rig.hub.open_pairing(rig.now, &seed).is_ok());
}

/// The key of a stored device is what connects it: the same id with another key does not.
#[test]
fn a_device_key_is_compared_whole() {
    let mut other = [9u8; 32];
    assert!(Secret32::from_bytes([9; 32]) == Secret32::from_bytes(other));
    other[31] = 8;
    assert!(Secret32::from_bytes([9; 32]) != Secret32::from_bytes(other));
}
