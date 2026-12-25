//! Remote control: a hub with paired devices, whatever they send, and an oracle of its own
//! about what a device may ever make the phone do or see.
//!
//! The rule that matters most: a question only the phone may answer is never answered by a
//! device, whatever it sends and whenever.

use std::sync::OnceLock;

use jarvis_proto::{Action, ConfirmRequest, Outcome, OutcomeStatus, Phase, Progress, RiskCategory};
use jarvis_remote::codec::{encode_record, Kind};
use jarvis_remote::message::{ClientMessage, ServerMessage};
use jarvis_remote::{
    parse_code, task_text, ClientCredentials, ClientEvent, DeviceId, HubEffect, LocalEvent,
    RemoteClient, RemoteHub, RemotePermissions, ViewerRequest, MAX_CONNECTIONS, MAX_RECORD_LEN,
};

use crate::bytes::Src;
use crate::text::text;

/// Screen text a device may see only with the permission for it.
const ON_SCREEN: &str = "ScreenCanaryQ7";
/// What was on the lock screen: never leaves the phone.
const ON_LOCK_SCREEN: &str = "LockCanaryQ8";
/// A question's words.
const IN_QUESTION: &str = "QuestionCanaryQ9";

/// The categories only the phone may approve, written out here and not taken from the core.
const PHONE_ONLY: [RiskCategory; 6] = [
    RiskCategory::Payment,
    RiskCategory::Purchase,
    RiskCategory::Credential,
    RiskCategory::AccountChange,
    RiskCategory::Delete,
    RiskCategory::Unverified,
];

pub(super) fn entropy(n: u8) -> [u8; 32] {
    std::array::from_fn(|i| n.wrapping_mul(37).wrapping_add(i as u8).wrapping_mul(101) | 1)
}

fn sends(fx: &[HubEffect], conn: u64) -> Vec<u8> {
    fx.iter()
        .filter_map(|e| match e {
            HubEffect::Send { conn_id, bytes } if *conn_id == conn => Some(bytes.as_slice()),
            _ => None,
        })
        .flatten()
        .copied()
        .collect()
}

/// A stored hub with two confirmed devices, and their credentials (made once: pairing is
/// elliptic-curve work).
pub(super) fn paired() -> &'static (String, Vec<ClientCredentials>) {
    static HUB: OnceLock<(String, Vec<ClientCredentials>)> = OnceLock::new();
    HUB.get_or_init(|| {
        let mut hub = RemoteHub::new("Phone");
        let mut creds = Vec::new();
        for n in 1..=2u8 {
            let now = 1_000 * u64::from(n);
            let conn = u64::from(n);
            let offer = hub.open_pairing(now, &entropy(n)).expect("an offer");
            let mut client =
                RemoteClient::pair(&offer.code, "Remote", &entropy(n + 10)).expect("a code");
            let mut inbound = sends(&hub.connection_opened(conn, now, &entropy(n + 20)), conn);
            for _ in 0..4 {
                let events = client.receive(&inbound).expect("an honest phone");
                inbound.clear();
                for e in events {
                    match e {
                        ClientEvent::Send { bytes } => {
                            inbound.extend(sends(&hub.receive(conn, &bytes, now), conn));
                        }
                        ClientEvent::Paired { credentials } => creds.push(credentials),
                        _ => {}
                    }
                }
            }
            let id = creds.last().expect("paired").device_id;
            hub.confirm_device(id, now).expect("the owner confirms");
            hub.connection_closed(conn);
        }
        (hub.to_json().to_string(), creds)
    })
}

struct Device {
    creds: ClientCredentials,
    client: Option<RemoteClient>,
    conn: u64,
    may: RemotePermissions,
    watch: bool,
    gone: bool,
}

struct Asked {
    id: Option<u64>,
    category: RiskCategory,
    phone_only: bool,
    decided: bool,
}

struct World {
    hub: RemoteHub,
    now: u64,
    devices: Vec<Device>,
    asked: Option<Asked>,
    next_conn: u64,
}

impl World {
    /// Checks everything the hub wants done and hands every device its bytes.
    fn after(&mut self, fx: &[HubEffect]) {
        assert!(self.hub.connection_count() <= MAX_CONNECTIONS);
        for e in fx {
            match e {
                HubEffect::Send { bytes, .. } => assert!(bytes.len() <= MAX_RECORD_LEN + 4),
                HubEffect::Decide {
                    request_id,
                    approved,
                    category,
                    device_id,
                } => {
                    let d = self.device(*device_id);
                    let may = d.may.approve && !d.gone;
                    let q = self.asked.as_mut().expect("a decision with no question");
                    assert_eq!(q.id, Some(*request_id), "a decision for another question");
                    assert!(!q.decided, "a question is decided twice");
                    assert_eq!(*category, q.category);
                    if *approved {
                        assert!(!q.phone_only, "a device approved a phone-only question");
                        assert!(
                            !PHONE_ONLY.contains(&q.category),
                            "a device approved {category:?}"
                        );
                        assert!(may, "a device without the permission approved");
                    }
                    q.decided = true;
                }
                HubEffect::StartTask { device_id, .. }
                | HubEffect::RunSkill { device_id, .. }
                | HubEffect::RunWorkflow { device_id, .. } => {
                    let d = self.device(*device_id);
                    assert!(
                        d.may.start_tasks && !d.gone,
                        "a device without the permission started a task"
                    );
                }
                HubEffect::Close { conn_id, .. } => {
                    assert!(
                        !self.hub.is_authenticated(*conn_id),
                        "a closed link still counts"
                    );
                    if let Some(d) = self.devices.iter_mut().find(|d| d.conn == *conn_id) {
                        d.client = None;
                    }
                }
                _ => {}
            }
        }
        for d in &mut self.devices {
            let bytes = sends(fx, d.conn);
            let Some(client) = d.client.as_mut().filter(|_| !bytes.is_empty()) else {
                continue;
            };
            let got = client
                .receive_all(&bytes)
                .expect("the phone's own bytes are read");
            for e in &got.events {
                if let ClientEvent::Message(m) = e {
                    seen(d.may, m);
                }
            }
            for v in &got.viewer {
                assert!(
                    d.watch || !format!("{v:?}").contains("Delta"),
                    "a stream without permission"
                );
            }
        }
    }

    fn device(&self, id: DeviceId) -> &Device {
        self.devices
            .iter()
            .find(|d| d.creds.device_id == id)
            .expect("a paired device")
    }

    /// Connects device `k` with its stored credentials.
    fn connect(&mut self, k: usize, seed: u8) {
        let conn = self.next_conn;
        self.next_conn += 1;
        let d = &mut self.devices[k];
        let mut client =
            RemoteClient::connect(d.creds.clone(), &entropy(seed | 1)).expect("entropy");
        d.conn = conn;
        d.client = None;
        let fx = self
            .hub
            .connection_opened(conn, self.now, &entropy(seed.wrapping_add(90)));
        let mut inbound = sends(&fx, conn);
        for _ in 0..4 {
            if inbound.is_empty() {
                break;
            }
            let Ok(events) = client.receive(&inbound) else {
                return;
            };
            inbound.clear();
            for e in events {
                if let ClientEvent::Send { bytes } = e {
                    inbound.extend(sends(&self.hub.receive(conn, &bytes, self.now), conn));
                }
            }
        }
        if client.is_connected() && self.hub.is_authenticated(conn) {
            assert!(!self.devices[k].gone, "a removed device connected");
            self.devices[k].client = Some(client);
        }
    }
}

/// What a device with `may` is shown.
fn seen(may: RemotePermissions, m: &ServerMessage) {
    let said = format!("{m:?}");
    assert!(
        !said.contains(ON_LOCK_SCREEN),
        "the lock screen was sent: {said}"
    );
    if !may.see_screen_text {
        assert!(
            !said.contains(ON_SCREEN),
            "screen text without permission: {said}"
        );
    }
    match m {
        ServerMessage::ConfirmPending {
            category,
            summary,
            can_approve,
            ..
        } => {
            if *can_approve {
                assert!(may.approve && !PHONE_ONLY.contains(category), "{said}");
            }
            if !may.see_screen_text && !*can_approve {
                assert!(!summary.contains(IN_QUESTION), "a question's words: {said}");
            }
            assert!(may.see_progress || may.approve, "{said}");
        }
        ServerMessage::Progress {
            screen_text,
            step,
            app,
            last_action,
            ..
        } => {
            assert!(may.see_progress, "{said}");
            if !may.see_screen_text {
                assert!(
                    screen_text.is_none() && *step == 0 && app.is_none() && last_action.is_none(),
                    "{said}"
                );
            }
        }
        _ => {}
    }
}

fn permissions(s: &mut Src<'_>) -> RemotePermissions {
    let b = s.u8();
    RemotePermissions {
        start_tasks: b & 1 != 0,
        see_progress: b & 2 != 0,
        see_screen_text: b & 4 != 0,
        approve: b & 8 != 0,
    }
}

/// A command of a device, about the pending question more often than not.
fn command(s: &mut Src<'_>, pending: Option<u64>) -> ClientMessage {
    match s.below(12) {
        0..=3 => ClientMessage::Decision {
            request_id: if s.chance(80) {
                pending.unwrap_or(1)
            } else {
                s.u64()
            },
            approved: !s.chance(25),
        },
        4 => ClientMessage::StartTask { text: text(s) },
        5 => ClientMessage::RunSkill {
            id: text(s),
            args: [(text(s), text(s))].into(),
        },
        6 => ClientMessage::RunWorkflow { id: text(s) },
        7 => ClientMessage::Cancel,
        8 => ClientMessage::Unsubscribe,
        9 => ClientMessage::ListSkills,
        10 => ClientMessage::Ping,
        _ => ClientMessage::Subscribe,
    }
}

/// Something that happens on the phone.
fn local(s: &mut Src<'_>, w: &mut World) -> LocalEvent {
    match s.below(9) {
        0 => LocalEvent::SessionStarted {
            task_id: s.chance(50).then(|| s.u64() & 7),
            // As after a restart of the hub: a task of a device, or of one long removed.
            device_id: s
                .chance(50)
                .then(|| w.devices[s.below(w.devices.len())].creds.device_id),
        },
        1 | 2 => {
            let locked = s.chance(40);
            // The session says it in one flag or the other, or in both.
            let (screen, waiting) = *s.pick(&[(true, false), (false, true), (true, true)]);
            LocalEvent::Progress {
                progress: Progress {
                    step: u32::from(s.u8()),
                    phase: Phase::Acting,
                    last_action: Some(Action::Look),
                    app: Some(text(s)),
                    screen_locked: locked && screen,
                    waiting_for_unlock: locked && waiting,
                    ..Progress::default()
                },
                screen_text: Some(if locked { ON_LOCK_SCREEN } else { ON_SCREEN }.to_owned()),
            }
        }
        3..=5 => {
            let category = *s.pick(&RiskCategory::ALL);
            let phone_only = s.chance(40);
            w.asked = Some(Asked {
                id: None,
                category,
                phone_only,
                decided: false,
            });
            LocalEvent::ConfirmRequested {
                request: ConfirmRequest {
                    category,
                    phone_only,
                    summary: format!("Tap \"Send\" {IN_QUESTION}"),
                    app: "com.example".to_owned(),
                    ..ConfirmRequest::default()
                },
            }
        }
        6 => LocalEvent::ConfirmResolved {
            request_id: w.hub.pending_request_id().unwrap_or_else(|| s.u64()),
            approved: s.chance(50),
        },
        7 => LocalEvent::SessionFinished {
            task_id: s.chance(50).then(|| s.u64() & 7),
            outcome: Outcome {
                status: OutcomeStatus::Success,
                summary: text(s),
                steps: 1,
                duration_ms: 1,
            },
        },
        _ => {
            let k = s.below(w.devices.len());
            let device_id = w.devices[k].creds.device_id;
            if s.chance(20) {
                w.devices[k].gone = true;
                LocalEvent::DeviceRevoked { device_id }
            } else {
                let permissions = permissions(s);
                if !w.devices[k].gone {
                    w.devices[k].may = permissions;
                }
                LocalEvent::PermissionsChanged {
                    device_id,
                    permissions,
                }
            }
        }
    }
}

/// Codes, stores and credentials from outside, then a hub under two devices and strangers.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    if s.u8() & 15 == 0 {
        let t = String::from_utf8_lossy(s.rest()).into_owned();
        if let Ok(secret) = parse_code(&t) {
            let code = jarvis_remote::format_code(&secret);
            assert!(
                parse_code(&code).is_ok(),
                "a code's canonical form reads back"
            );
        }
        if let jarvis_remote::ScannedCode::Code(code) = jarvis_remote::scanned_code(&t) {
            let secret = parse_code(&code).expect("a scanned code can be typed");
            assert_eq!(
                jarvis_remote::qr_payload(&secret).as_str(),
                t,
                "taken to the letter"
            );
        }
        if let Ok(kept) = task_text(&t) {
            assert_eq!(task_text(&kept).as_ref(), Ok(&kept), "cleaned twice");
        }
        assert!(
            paired().1.iter().all(|c| !c.recognises(&t)),
            "a stranger's announcement is taken for the paired phone"
        );
        let _ = ClientMessage::from_bytes(t.as_bytes());
        let _ = ServerMessage::from_bytes(t.as_bytes());
        let _ = jarvis_remote::ViewerMessage::from_bytes(t.as_bytes()).map(|m| m.payload());
        return;
    }
    let (store, creds) = paired();
    let mut w = World {
        hub: RemoteHub::from_json("Phone", store).expect("the stored hub loads"),
        now: 100_000,
        devices: creds
            .iter()
            .map(|c| Device {
                creds: c.clone(),
                client: None,
                conn: 0,
                may: RemotePermissions::NEW_DEVICE,
                watch: false,
                gone: false,
            })
            .collect(),
        asked: None,
        next_conn: 10,
    };
    for d in w.hub.devices() {
        assert_eq!(d.permissions, RemotePermissions::NEW_DEVICE);
    }
    let seed = s.u8();
    w.connect(0, seed);
    // Most runs give the first device everything but what no device ever gets.
    if s.chance(70) {
        let all = RemotePermissions {
            start_tasks: true,
            see_progress: true,
            see_screen_text: s.chance(50),
            approve: true,
        };
        w.devices[0].may = all;
        let id = w.devices[0].creds.device_id;
        let fx = w.hub.local_event(
            w.now,
            LocalEvent::PermissionsChanged {
                device_id: id,
                permissions: all,
            },
        );
        w.after(&fx);
    }
    for _ in 0..40 {
        if s.done() {
            break;
        }
        let fx = match s.below(12) {
            0..=4 => {
                let k = usize::from(s.chance(25));
                if w.devices[k].client.is_none() {
                    let seed = s.u8();
                    w.connect(k, seed);
                }
                let msg = command(&mut s, w.hub.pending_request_id());
                let raw = s.chance(15).then(|| {
                    // A message no honest client writes.
                    let mut b = msg.to_bytes().unwrap_or_default();
                    if s.chance(50) && !b.is_empty() {
                        let i = usize::from(s.u16()) % b.len();
                        b[i] = s.u8();
                        b
                    } else {
                        s.bytes(60).to_vec()
                    }
                });
                let conn = w.devices[k].conn;
                let Some(client) = w.devices[k].client.as_mut() else {
                    continue;
                };
                let honest = raw.is_none();
                let sent = match raw {
                    Some(b) => client.send_raw(&b),
                    None => client.send(&msg),
                };
                let Ok(mut bytes) = sent else { continue };
                if s.chance(4) {
                    let i = usize::from(s.u16()) % bytes.len();
                    bytes[i] ^= 1 << (s.u8() & 7);
                }
                let fx = w.hub.receive(conn, &bytes, w.now);
                if let ClientMessage::StartTask { text } = msg {
                    for e in fx.iter().filter(|_| honest) {
                        if let HubEffect::StartTask { text: started, .. } = e {
                            assert_eq!(
                                task_text(&text).as_ref(),
                                Ok(started),
                                "the device was told another text than the one that is started"
                            );
                        }
                    }
                }
                fx
            }
            5 | 6 => {
                let e = local(&mut s, &mut w);
                let asks = matches!(e, LocalEvent::ConfirmRequested { .. });
                let fx = w.hub.local_event(w.now, e);
                if asks {
                    let id = w.hub.pending_request_id();
                    if let Some(q) = w.asked.as_mut() {
                        q.id = id;
                    }
                }
                fx
            }
            7 => {
                w.now = w
                    .now
                    .wrapping_add(u64::from(s.u16()) * u64::from(s.u8() & 15));
                w.hub.tick(w.now)
            }
            8 => {
                let k = s.below(2);
                let on = s.chance(60);
                if !w.devices[k].gone {
                    w.devices[k].watch = on;
                }
                let id = w.devices[k].creds.device_id;
                w.hub.set_watch_screen(id, on, w.now)
            }
            9 => {
                let req = *s.pick(&[
                    &ViewerRequest::StartWatching,
                    &ViewerRequest::ViewerResync,
                    &ViewerRequest::StopWatching,
                ]);
                let conn = w.devices[0].conn;
                match w.devices[0].client.as_mut().map(|c| c.send_viewer(req)) {
                    Some(Ok(b)) => w.hub.receive(conn, &b, w.now),
                    _ => Vec::new(),
                }
            }
            10 => {
                // The phone announces itself: its devices know it again, a removed one no more.
                let mark = w.hub.announcement(&entropy(s.u8() | 1)).expect("entropy");
                for d in &w.devices {
                    assert_eq!(d.creds.recognises(&mark), !d.gone, "the phone's mark");
                }
                Vec::new()
            }
            _ => {
                // A stranger: records and noise on a link of its own.
                let conn = 900 + u64::from(s.u8() & 3);
                let mut fx = w.hub.connection_opened(conn, w.now, &entropy(s.u8() | 1));
                let kind = *s.pick(&[
                    Kind::Data,
                    Kind::ServerHello,
                    Kind::PairRequest,
                    Kind::ConnectRequest,
                ]);
                let bytes = if s.chance(60) {
                    encode_record(kind, s.bytes(150))
                } else {
                    s.bytes(80).to_vec()
                };
                fx.extend(w.hub.receive(conn, &bytes, w.now));
                assert!(!w.hub.is_authenticated(conn), "a stranger was let in");
                fx
            }
        };
        w.after(&fx);
    }
    // What the hub stores it can load, with the same devices.
    let json = w.hub.to_json();
    let back = RemoteHub::from_json("Phone", &json).expect("the hub's own store loads");
    assert_eq!(
        back.devices(),
        w.hub.devices(),
        "a restart changes the devices"
    );
}
