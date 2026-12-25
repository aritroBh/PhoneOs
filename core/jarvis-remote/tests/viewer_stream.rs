//! The Live view over remote control, end to end in memory: the `watch_screen`
//! permission, start/stop/resync, revocation mid-stream, two devices, backpressure
//! coalescing, the screen rate limit, audit entries, stored records from before the
//! permission, a locked phone, and a controller that rebuilds the phone's timeline.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss
)]

mod common;

use common::*;
use jarvis_proto as p;
use jarvis_remote::{
    AuditEvent, ClientMessage, ConnId, DenyReason, DeviceStore, HubEffect, LocalEvent, Received,
    RemoteHub, RemotePermissions, ViewerEndReason, ViewerEvent, ViewerRequest,
    MIN_SCREEN_INTERVAL_MS, VIEWER_QUEUE_BYTES, VIEWER_WINDOW_BYTES,
};
use jarvis_viewer::delta::{wire_timeline, DeltaBody};
use jarvis_viewer::{
    Applied, LiveView, ReducerConfig, Update, ViewerDelta, ViewerTimeline, MAX_SNAPSHOT_BYTES,
    SNAPSHOT_STEPS,
};

// ---- the phone's Live view -----------------------------------------------------------

fn button(label: &str, x: f64, y: f64) -> p::UiNode {
    let mut n = p::UiNode::new(p::Role::Button, p::Rect::new(x, y, 38.0, 18.0));
    n.label = Some(label.to_owned());
    n
}

fn screen_tree(labels: &[String]) -> p::UiNode {
    let mut root = p::UiNode::new(p::Role::Application, p::Rect::new(0.0, 0.0, 393.0, 852.0));
    root.label = Some("App".into());
    root.children = labels
        .iter()
        .enumerate()
        .map(|(i, l)| button(l, (i % 10) as f64 * 39.0, 60.0 + (i / 10) as f64 * 19.0))
        .collect();
    root
}

fn observed(root: p::UiNode, locked: bool) -> p::Event {
    p::Event::Observed(p::Observation {
        screen: p::Screen {
            tree_cut: false,
            app_bundle_id: "com.example.app".into(),
            app_name: Some("Example".into()),
            size: p::Size {
                width: 393.0,
                height: 852.0,
            },
            root,
            keyboard_visible: false,
            orientation: p::Orientation::Portrait,
        },
        screenshot: None,
        device_locked: locked,
    })
}

/// The phone's view and the driver's effect counter.
struct Phone {
    live: LiveView,
    number: u64,
}

impl Phone {
    fn new(task: &str) -> Self {
        let mut live = LiveView::new(ReducerConfig::default());
        live.apply(Update::Started {
            task_id: task.into(),
        });
        Phone { live, number: 0 }
    }

    fn observe(&mut self, root: p::UiNode, locked: bool) {
        self.number += 1;
        let effect = p::Effect::Observe { screenshot: false };
        self.live.apply(Update::Effect {
            effect: effect.clone(),
            number: self.number,
        });
        self.live.apply(Update::EffectCompleted {
            effect,
            event: observed(root, locked),
        });
    }

    fn tap(&mut self, x: f64, y: f64) {
        self.act(p::RunnerCommand::Tap { x, y, expect: None });
    }

    fn act(&mut self, command: p::RunnerCommand) {
        self.number += 1;
        let effect = p::Effect::Act(command);
        self.live.apply(Update::Effect {
            effect: effect.clone(),
            number: self.number,
        });
        self.live.apply(Update::EffectCompleted {
            effect,
            event: p::Event::ActResult(p::RunnerResult::ok()),
        });
    }

    /// Hands the current view to the hub (the shell's one call per update).
    fn publish(&self, rig: &mut Rig) -> Vec<HubEffect> {
        rig.hub
            .viewer_update(rig.now, self.live.runs(), self.live.timeline())
    }
}

// ---- the controller -------------------------------------------------------------------

/// A remote that watches: its link and its own Live view.
struct Watcher {
    link: Link,
    view: LiveView,
    events: Vec<ViewerEvent>,
}

impl Watcher {
    fn new(link: Link) -> Self {
        Watcher {
            link,
            view: LiveView::default(),
            events: Vec::new(),
        }
    }

    /// Delivers the effects for this connection; applies viewer events to the view and
    /// sends any request the client made (resync) back to the hub. Reports writes when
    /// `ack` is set. Returns the hub effects that followed.
    fn take(&mut self, rig: &mut Rig, fx: &[HubEffect], ack: bool) -> Vec<HubEffect> {
        let bytes = sends(fx, self.link.conn);
        if bytes.is_empty() {
            return Vec::new();
        }
        let Received { events, viewer } = self.link.client.receive_all(&bytes).unwrap();
        let mut more = Vec::new();
        for e in &viewer {
            if let ViewerEvent::Delta { bytes } | ViewerEvent::Snapshot { bytes, .. } = e {
                if let Applied::NeedsResync(_) = self.view.apply_delta(bytes) {
                    if let Some(req) = self.link.client.request_resync().unwrap() {
                        more.extend(rig.hub.receive(self.link.conn, &req, rig.now));
                    }
                }
            }
        }
        self.events.extend(viewer);
        for e in events {
            if let jarvis_remote::ClientEvent::Send { bytes } = e {
                more.extend(rig.hub.receive(self.link.conn, &bytes, rig.now));
            }
        }
        if ack {
            more.extend(rig.hub.written(self.link.conn, bytes.len(), rig.now));
        }
        more
    }

    /// Delivers until nothing more comes.
    fn drain(&mut self, rig: &mut Rig, fx: &[HubEffect]) {
        let mut fx = fx.to_vec();
        for _ in 0..1_000 {
            fx = self.take(rig, &fx, true);
            if sends(&fx, self.link.conn).is_empty() {
                return;
            }
        }
        panic!("the stream never settled");
    }

    fn request(&mut self, rig: &mut Rig, req: ViewerRequest) -> Vec<HubEffect> {
        let bytes = self.link.client.send_viewer(&req).unwrap();
        rig.hub.receive(self.link.conn, &bytes, rig.now)
    }
}

fn allow(rig: &mut Rig, creds: &jarvis_remote::ClientCredentials, allowed: bool) -> Vec<HubEffect> {
    rig.hub.set_watch_screen(creds.device_id, allowed, rig.now)
}

/// Pairs a device that has "See what Jarvis sees": without it the stream has no words in it
/// ([`the_layout_alone_has_no_word_in_it`]), and most tests here compare all of it.
fn pair_reader(rig: &mut Rig, name: &str) -> (Link, jarvis_remote::ClientCredentials) {
    let (mut link, creds) = rig.pair(name);
    rig.set_permissions(&mut link, &creds, reads(true));
    (link, creds)
}

/// What a new device may do, with or without "See what Jarvis sees".
fn reads(see_screen_text: bool) -> RemotePermissions {
    RemotePermissions {
        see_screen_text,
        ..RemotePermissions::NEW_DEVICE
    }
}

fn same_as_phone(phone: &Phone, view: &LiveView) {
    let want = ViewerTimeline::decode(&wire_timeline(phone.live.timeline()).encode()).unwrap();
    assert_eq!(
        String::from_utf8(view.timeline().encode()).unwrap(),
        String::from_utf8(want.encode()).unwrap()
    );
}

fn labels(n: usize, salt: &str) -> Vec<String> {
    (0..n).map(|i| format!("{salt} control {i}")).collect()
}

fn decoded(events: &[ViewerEvent]) -> Vec<ViewerDelta> {
    events
        .iter()
        .filter_map(|e| match e {
            ViewerEvent::Delta { bytes } | ViewerEvent::Snapshot { bytes, .. } => {
                Some(ViewerDelta::decode(bytes).unwrap())
            }
            _ => None,
        })
        .collect()
}

fn viewer_bytes(conn: ConnId, fx: &[HubEffect]) -> usize {
    sends(fx, conn).len()
}

// ---- tests ------------------------------------------------------------------------------

#[test]
fn without_the_permission_start_is_denied_and_nothing_is_sent() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("Mac");
    // Everything else on: watch_screen is independent and off by default.
    rig.set_permissions(
        &mut link,
        &creds,
        RemotePermissions {
            start_tasks: true,
            see_progress: true,
            see_screen_text: true,
            approve: true,
        },
    );
    assert!(!rig.hub.watch_screen(creds.device_id));
    let mut w = Watcher::new(link);
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    assert!(audits(&fx).iter().any(|a| matches!(
        a,
        AuditEvent::Denied { request, reason: DenyReason::NotPermitted } if request == "start_watching"
    )));
    w.take(&mut rig, &fx, true);
    assert_eq!(
        w.events,
        vec![ViewerEvent::Denied {
            reason: DenyReason::NotPermitted
        }]
    );
    assert!(!rig.hub.is_watching(w.link.conn));
    let mut phone = Phone::new("t");
    phone.observe(screen_tree(&labels(5, "a")), false);
    let fx = phone.publish(&mut rig);
    assert_eq!(viewer_bytes(w.link.conn, &fx), 0);
    // A resync without the permission is refused the same way.
    let fx = w.request(&mut rig, ViewerRequest::ViewerResync);
    assert!(audits(&fx)
        .iter()
        .any(|a| matches!(a, AuditEvent::Denied { request, .. } if request == "viewer_resync")));
}

#[test]
fn a_watcher_gets_a_snapshot_then_deltas_and_rebuilds_the_phone_timeline() {
    let mut rig = Rig::new();
    let (link, creds) = pair_reader(&mut rig, "Mac");
    let fx = allow(&mut rig, &creds, true);
    assert!(fx.contains(&HubEffect::StoreChanged));
    assert!(audits(&fx).iter().any(|a| matches!(
        a,
        AuditEvent::Accepted { request, detail: Some(d) } if request == "watch_screen_permission" && d == "on"
    )));
    // watch_screen leaves the other permissions (and so approvals) as they were.
    assert_eq!(rig.hub.devices()[0].permissions, reads(true));
    let mut phone = Phone::new("t");
    phone.observe(screen_tree(&labels(5, "first")), false);
    phone.tap(10.0, 70.0);
    phone.publish(&mut rig);

    let mut w = Watcher::new(link);
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    assert!(audits(&fx)
        .iter()
        .any(|a| matches!(a, AuditEvent::Accepted { request, .. } if request == "start_watching")));
    w.drain(&mut rig, &fx);
    assert!(matches!(w.events[0], ViewerEvent::Snapshot { part: 0, .. }));
    same_as_phone(&phone, &w.view);
    for i in 0..30 {
        rig.now += 1_000;
        if i % 3 == 0 {
            phone.observe(screen_tree(&labels(8, &format!("s{i}"))), false);
            let fx = phone.publish(&mut rig);
            w.drain(&mut rig, &fx);
        }
        phone.tap(20.0, 80.0 + f64::from(i));
        let fx = phone.publish(&mut rig);
        w.drain(&mut rig, &fx);
    }
    phone
        .live
        .apply(Update::Finished(p::OutcomeStatus::Success));
    let fx = phone.publish(&mut rig);
    w.drain(&mut rig, &fx);
    same_as_phone(&phone, &w.view);
    assert!(!w.events.contains(&ViewerEvent::ResyncRequested));
    // Stop: acknowledged and audited; nothing more is sent.
    let fx = w.request(&mut rig, ViewerRequest::StopWatching);
    assert!(audits(&fx)
        .iter()
        .any(|a| matches!(a, AuditEvent::Accepted { request, .. } if request == "stop_watching")));
    w.take(&mut rig, &fx, true);
    assert_eq!(
        w.events.last(),
        Some(&ViewerEvent::Ended {
            reason: ViewerEndReason::Stopped
        })
    );
    phone.tap(1.0, 1.0);
    assert_eq!(viewer_bytes(w.link.conn, &phone.publish(&mut rig)), 0);
}

#[test]
fn revoking_the_permission_stops_the_stream_in_the_same_call() {
    let mut rig = Rig::new();
    let (link, creds) = rig.pair("Mac");
    allow(&mut rig, &creds, true);
    let mut phone = Phone::new("t");
    phone.observe(screen_tree(&labels(5, "x")), false);
    let mut w = Watcher::new(link);
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    w.drain(&mut rig, &fx);
    let fx = allow(&mut rig, &creds, false);
    assert!(!rig.hub.is_watching(w.link.conn));
    assert!(fx.contains(&HubEffect::StoreChanged));
    let a = audits(&fx);
    assert!(a.iter().any(|a| matches!(
        a,
        AuditEvent::Accepted { request, detail: Some(d) } if request == "watch_screen_permission" && d == "off"
    )));
    assert!(a.iter().any(|a| matches!(
        a,
        AuditEvent::Accepted { request, detail: Some(d) } if request == "stop_watching" && d == "permission revoked"
    )));
    w.take(&mut rig, &fx, true);
    assert_eq!(
        w.events.last(),
        Some(&ViewerEvent::Ended {
            reason: ViewerEndReason::PermissionRevoked
        })
    );
    phone.tap(10.0, 70.0);
    assert_eq!(viewer_bytes(w.link.conn, &phone.publish(&mut rig)), 0);
    rig.now += 5_000;
    assert_eq!(viewer_bytes(w.link.conn, &rig.hub.tick(rig.now)), 0);
    // Starting again is refused.
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    w.take(&mut rig, &fx, true);
    assert_eq!(
        w.events.last(),
        Some(&ViewerEvent::Denied {
            reason: DenyReason::NotPermitted
        })
    );
}

#[test]
fn two_devices_with_different_permissions() {
    let mut rig = Rig::new();
    let (a, creds_a) = pair_reader(&mut rig, "Mac");
    let (mut b, _creds_b) = rig.pair("iPad");
    allow(&mut rig, &creds_a, true);
    // B sees progress (default) but may not watch.
    rig.request(&mut b, ClientMessage::Subscribe);
    let mut wa = Watcher::new(a);
    let mut wb = Watcher::new(b);
    let fx = wa.request(&mut rig, ViewerRequest::StartWatching);
    wa.drain(&mut rig, &fx);
    let fx = wb.request(&mut rig, ViewerRequest::StartWatching);
    wb.take(&mut rig, &fx, true);
    let mut phone = Phone::new("t");
    for i in 0..5 {
        rig.now += 1_000;
        phone.observe(screen_tree(&labels(4, &format!("p{i}"))), false);
        phone.tap(10.0, 70.0);
        let fx = phone.publish(&mut rig);
        assert!(viewer_bytes(wa.link.conn, &fx) > 0);
        assert_eq!(viewer_bytes(wb.link.conn, &fx), 0);
        wa.drain(&mut rig, &fx);
    }
    same_as_phone(&phone, &wa.view);
    assert_eq!(
        wb.events,
        vec![ViewerEvent::Denied {
            reason: DenyReason::NotPermitted
        }]
    );
}

#[test]
fn a_slow_link_is_coalesced_into_one_snapshot() {
    let mut rig = Rig::new();
    let (link, creds) = pair_reader(&mut rig, "Mac");
    allow(&mut rig, &creds, true);
    let mut w = Watcher::new(link);
    let mut phone = Phone::new("t");
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    // The snapshot goes out; the shell never reports a write, so the window fills up.
    let mut out = viewer_bytes(w.link.conn, &fx);
    let mut held = vec![fx];
    for i in 0..200 {
        rig.now += MIN_SCREEN_INTERVAL_MS;
        phone.observe(screen_tree(&labels(300, &format!("big{i}"))), false);
        phone.tap(10.0, 70.0);
        let fx = phone.publish(&mut rig);
        out += viewer_bytes(w.link.conn, &fx);
        held.push(fx);
    }
    // Bounded: the window, plus at most one more message, plus the start snapshot; the
    // rest was queued (bounded too) and then dropped.
    assert!(
        out <= VIEWER_WINDOW_BYTES + 70_000 + 4 * MAX_SNAPSHOT_BYTES / 3 + 10_000,
        "{out}"
    );
    let _ = VIEWER_QUEUE_BYTES;
    // The link catches up: everything held is delivered and confirmed, then the hub
    // sends one snapshot instead of the dropped deltas.
    for fx in held {
        w.take(&mut rig, &fx, false);
    }
    let fx = rig.hub.written(w.link.conn, usize::MAX, rig.now);
    let snapshots_before = w
        .events
        .iter()
        .filter(|e| matches!(e, ViewerEvent::Snapshot { part: 0, .. }))
        .count();
    w.drain(&mut rig, &fx);
    let snapshots = w
        .events
        .iter()
        .filter(|e| matches!(e, ViewerEvent::Snapshot { part: 0, .. }))
        .count();
    assert_eq!(snapshots, snapshots_before + 1);
    // The controller converged on the newest steps and the current screen.
    let t = w.view.timeline();
    let phone_t = phone.live.timeline();
    assert_eq!(
        t.steps.last().map(|s| s.number),
        phone_t.steps.last().map(|s| s.number)
    );
    assert_eq!(t.current_screen_id, phone_t.current_screen_id);
    assert!(t.current_screen().is_some());
    assert!(!w.view.needs_resync());
}

#[test]
fn at_most_one_screen_per_interval_and_newer_screens_replace_waiting_ones() {
    let mut rig = Rig::new();
    let (link, creds) = rig.pair("Mac");
    allow(&mut rig, &creds, true);
    let mut w = Watcher::new(link);
    let mut phone = Phone::new("t");
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    w.drain(&mut rig, &fx);
    rig.now += 10_000;
    let mut screens = Vec::new();
    for salt in ["one", "two", "three"] {
        phone.observe(screen_tree(&labels(3, salt)), false);
        phone.tap(10.0, 70.0);
        let fx = phone.publish(&mut rig);
        let before = w.events.len();
        w.drain(&mut rig, &fx);
        screens.push(
            decoded(&w.events[before..])
                .into_iter()
                .filter_map(|d| match d.body {
                    DeltaBody::Screen(s) => Some(s.id),
                    _ => None,
                })
                .collect::<Vec<_>>(),
        );
        rig.now += 10;
    }
    // The first screen at once; the second waits and is replaced by the third.
    assert_eq!(screens, vec![vec![1], vec![], vec![]]);
    rig.now += MIN_SCREEN_INTERVAL_MS;
    let fx = rig.hub.tick(rig.now);
    let before = w.events.len();
    w.drain(&mut rig, &fx);
    let late: Vec<u32> = decoded(&w.events[before..])
        .into_iter()
        .filter_map(|d| match d.body {
            DeltaBody::Screen(s) => Some(s.id),
            _ => None,
        })
        .collect();
    assert_eq!(late, vec![3]);
    // The replaced screen is "not available"; no gap, no resync.
    let t = w.view.timeline();
    assert!(t.screen(Some(2)).is_none());
    assert!(t.steps.iter().any(|s| s.screen_id == Some(2)));
    assert!(t.current_screen().is_some());
    assert!(!w.events.contains(&ViewerEvent::ResyncRequested));
    assert!(!w.view.needs_resync());
}

#[test]
fn a_locked_phone_streams_nothing_of_its_screen() {
    let mut rig = Rig::new();
    let (link, creds) = pair_reader(&mut rig, "Mac");
    allow(&mut rig, &creds, true);
    let mut w = Watcher::new(link);
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    w.drain(&mut rig, &fx);
    let mut phone = Phone::new("t");
    phone.observe(
        screen_tree(&[
            "Balance 12,345.67".to_owned(),
            "Unlock code 4242".to_owned(),
        ]),
        true,
    );
    phone.tap(10.0, 70.0);
    phone.live.apply(Update::AwaitingUnlock);
    let fx = phone.publish(&mut rig);
    w.drain(&mut rig, &fx);
    // And a reconnect's snapshot of the same state.
    let fx = w.request(&mut rig, ViewerRequest::ViewerResync);
    w.drain(&mut rig, &fx);
    let mut text = String::new();
    for e in &w.events {
        if let ViewerEvent::Delta { bytes } | ViewerEvent::Snapshot { bytes, .. } = e {
            text.push_str(std::str::from_utf8(bytes).unwrap());
        }
    }
    assert!(!text.contains("Balance") && !text.contains("4242") && !text.contains("12,345"));
    assert!(text.contains(r#""source":"locked""#));
    let t = w.view.timeline();
    assert!(t.current_screen().unwrap().elements.is_empty());
}

#[test]
fn stored_devices_from_before_the_permission_load_with_it_off() {
    let mut rig = Rig::new();
    let (_link, creds) = rig.pair("Mac");
    // What older versions wrote: no watch_screen field anywhere.
    let old = rig.hub.to_json();
    assert!(!old.contains("watch_screen"));
    let hub = RemoteHub::from_json("Phone", &old).unwrap();
    assert!(!hub.watch_screen(creds.device_id));
    // On: persisted and restored; the plain store reader still accepts the record.
    allow(&mut rig, &creds, true);
    let json = rig.hub.to_json();
    assert!(json.contains(r#""watch_screen":true"#));
    let hub = RemoteHub::from_json("Phone", &json).unwrap();
    assert!(hub.watch_screen(creds.device_id));
    assert_eq!(DeviceStore::from_json(&json).unwrap(), rig.hub.store());
    // Off again: the record is byte for byte the old shape.
    allow(&mut rig, &creds, false);
    assert_eq!(*rig.hub.to_json(), *old);
    // Revoking the device forgets the permission.
    allow(&mut rig, &creds, true);
    rig.local(LocalEvent::DeviceRevoked {
        device_id: creds.device_id,
    });
    assert!(!rig.hub.watch_screen(creds.device_id));
}

#[test]
fn a_new_run_continues_the_stream_with_a_reset() {
    let mut rig = Rig::new();
    let (link, creds) = pair_reader(&mut rig, "Mac");
    allow(&mut rig, &creds, true);
    let mut w = Watcher::new(link);
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    w.drain(&mut rig, &fx);
    let mut phone = Phone::new("one");
    phone.observe(screen_tree(&labels(3, "a")), false);
    phone.tap(10.0, 70.0);
    let fx = phone.publish(&mut rig);
    w.drain(&mut rig, &fx);
    rig.now += 1_000;
    phone.live.apply(Update::Started {
        task_id: "two".into(),
    });
    phone.number = 0;
    phone.observe(screen_tree(&labels(3, "b")), false);
    phone.tap(10.0, 70.0);
    let fx = phone.publish(&mut rig);
    w.drain(&mut rig, &fx);
    same_as_phone(&phone, &w.view);
    assert!(!w.events.contains(&ViewerEvent::ResyncRequested));
}

/// REM-11 / VIEW-5: "Stop watching" and "Watch" tapped within one round trip. The phone
/// answers the stop after the new start is on its way; that answer belongs to the stream
/// before and must not end the new one.
#[test]
fn a_watch_started_right_after_a_stop_keeps_running() {
    let mut rig = Rig::new();
    let (link, creds) = rig.pair("Mac");
    rig.hub.set_watch_screen(creds.device_id, true, rig.now);
    let mut phone = Phone::new("t");
    phone.observe(screen_tree(&["Settings".to_owned()]), false);
    phone.publish(&mut rig);
    let mut w = Watcher::new(link);
    let start = |w: &mut Watcher, req: ViewerRequest| w.link.client.send_viewer(&req).unwrap();
    let bytes = start(&mut w, ViewerRequest::StartWatching);
    let fx = rig.hub.receive(w.link.conn, &bytes, rig.now);
    w.take(&mut rig, &fx, true);
    assert!(w.link.client.is_watching());
    // Both requests leave before anything comes back.
    let mut both = start(&mut w, ViewerRequest::StopWatching);
    both.extend(start(&mut w, ViewerRequest::StartWatching));
    let fx = rig.hub.receive(w.link.conn, &both, rig.now);
    assert!(rig.hub.is_watching(w.link.conn), "the phone streams again");
    w.events.clear();
    w.take(&mut rig, &fx, true);
    assert!(
        w.link.client.is_watching(),
        "the older stop ended the new stream"
    );
    assert!(
        w.events
            .iter()
            .any(|e| matches!(e, ViewerEvent::Snapshot { .. })),
        "{:?}",
        w.events
    );
    assert!(!w
        .events
        .iter()
        .any(|e| matches!(e, ViewerEvent::Ended { .. })));
    // The owner's switch still ends it at once.
    let fx = rig.hub.set_watch_screen(creds.device_id, false, rig.now);
    w.events.clear();
    w.take(&mut rig, &fx, true);
    assert!(!w.link.client.is_watching());
    assert_eq!(
        w.events,
        vec![ViewerEvent::Ended {
            reason: ViewerEndReason::PermissionRevoked
        }]
    );
    // And so does a stop that no start follows.
    rig.hub.set_watch_screen(creds.device_id, true, rig.now);
    for req in [ViewerRequest::StartWatching, ViewerRequest::StopWatching] {
        let bytes = start(&mut w, req);
        let fx = rig.hub.receive(w.link.conn, &bytes, rig.now);
        w.events.clear();
        w.take(&mut rig, &fx, true);
    }
    assert!(!w.link.client.is_watching());
    assert_eq!(
        w.events,
        vec![ViewerEvent::Ended {
            reason: ViewerEndReason::Stopped
        }]
    );
}

// ---- PRIV-3: the layout alone ------------------------------------------------------------

/// What a run in a chat puts on the screen, does and names: none of it is layout.
const WORDS: [&str; 9] = [
    "Meyer",
    "biopsy",
    "1,250",
    "Reply",
    "Chatter",
    "com.example.chat",
    "Anna",
    "example.org",
    "contacts_find",
];

fn chat(message: &str) -> p::UiNode {
    let node = |role: p::Role, label: &str, y: f64| {
        let mut n = p::UiNode::new(role, p::Rect::new(16.0, y, 360.0, 44.0));
        n.label = Some(label.to_owned());
        n
    };
    let mut reply = node(p::Role::TextField, "Reply", 700.0);
    reply.focused = true;
    let mut row = node(p::Role::Cell, "Dr. Meyer", 100.0);
    row.children = vec![node(p::Role::StaticText, "Dr. Meyer", 100.0)];
    let mut root = p::UiNode::new(p::Role::Application, p::Rect::new(0.0, 0.0, 393.0, 852.0));
    root.label = Some("Chatter".into());
    root.children = vec![row, node(p::Role::StaticText, message, 200.0), reply];
    root
}

fn chat_seen(message: &str) -> p::Event {
    let p::Event::Observed(mut o) = observed(chat(message), false) else {
        unreachable!()
    };
    o.screen.app_bundle_id = "com.example.chat".into();
    o.screen.app_name = Some("Chatter".into());
    p::Event::Observed(o)
}

impl Phone {
    fn look(&mut self, event: p::Event) {
        self.number += 1;
        let effect = p::Effect::Observe { screenshot: false };
        self.live.apply(Update::Effect {
            effect: effect.clone(),
            number: self.number,
        });
        self.live.apply(Update::EffectCompleted { effect, event });
    }

    /// One step of every kind that names something, and a tool.
    fn chats(&mut self, message: &str) {
        self.act(p::RunnerCommand::LaunchApp {
            bundle_id: "com.example.chat".into(),
        });
        self.look(chat_seen(message));
        self.tap(100.0, 120.0);
        self.act(p::RunnerCommand::OpenUrl {
            url: "https://example.org/a".into(),
        });
        self.look(chat_seen(message));
        self.number += 1;
        let text = "Hello Anna".to_owned();
        let effect = p::Effect::Act(p::RunnerCommand::TypeText {
            text: text.clone(),
            expect: None,
        });
        self.live.apply(Update::Effect {
            effect: effect.clone(),
            number: self.number,
        });
        self.live.apply(Update::Progress(p::Progress {
            last_action: Some(p::Action::Type {
                element: None,
                text,
                submit: false,
            }),
            ..p::Progress::default()
        }));
        self.live.apply(Update::EffectCompleted {
            effect,
            event: p::Event::ActResult(p::RunnerResult::ok()),
        });
        self.number += 1;
        self.live.apply(Update::Effect {
            effect: p::Effect::CallTool(p::ToolCall {
                name: "contacts_find".into(),
                args: Default::default(),
            }),
            number: self.number,
        });
    }
}

/// Everything the device was sent of the view, as text.
fn all_sent(events: &[ViewerEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            ViewerEvent::Delta { bytes } | ViewerEvent::Snapshot { bytes, .. } => {
                Some(String::from_utf8(bytes.clone()).unwrap())
            }
            _ => None,
        })
        .collect()
}

fn words_in(text: &str) -> Vec<&'static str> {
    WORDS.into_iter().filter(|w| text.contains(w)).collect()
}

/// The outlines and the kinds of the steps are the phone's; its captions say only the kind.
fn same_layout(phone: &Phone, view: &LiveView) {
    let (p, d) = (phone.live.timeline(), view.timeline());
    // A snapshot has the newest steps only.
    let newest = &p.steps[p.steps.len().saturating_sub(d.steps.len())..];
    assert!(d.steps.len() >= SNAPSHOT_STEPS.min(p.steps.len()));
    for (p, d) in newest.iter().zip(&d.steps) {
        assert_eq!(p.number, d.number);
        assert_eq!(p.gesture.kind(), d.gesture.kind());
        assert_eq!(p.gesture.press_point(), d.gesture.press_point());
        assert_eq!(p.state, d.state);
        assert_eq!(
            p.target.as_ref().map(|t| t.frame),
            d.target.as_ref().map(|t| t.frame)
        );
    }
    let outlines = |t: &ViewerTimeline| -> Vec<_> {
        t.current_screen().map_or_else(Vec::new, |s| {
            s.elements
                .iter()
                .map(|e| (e.frame, e.kind, e.depth, e.secure))
                .collect()
        })
    };
    assert_eq!(outlines(p), outlines(d));
    assert!(!outlines(d).is_empty(), "the scenario");
}

/// A device that may watch the screen layout but not see what Jarvis sees gets outlines,
/// where Jarvis taps and what kind of action it was: no text of the screen, no name of an app,
/// a site or a tool, nothing Jarvis typed. Before, it got all of them.
#[test]
fn the_layout_alone_has_no_word_in_it() {
    let mut rig = Rig::new();
    let (link, creds) = rig.pair("Mac");
    allow(&mut rig, &creds, true);
    let mut w = Watcher::new(link);
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    w.drain(&mut rig, &fx);
    let mut phone = Phone::new("t");
    for message in ["The biopsy result is here, call me", "Rent: 1,250 EUR"] {
        phone.chats(message);
        rig.now += 1_000;
        let fx = phone.publish(&mut rig);
        w.drain(&mut rig, &fx);
        // And the whole of it again, as after a gap or a reconnect.
        let fx = w.request(&mut rig, ViewerRequest::ViewerResync);
        w.drain(&mut rig, &fx);
    }
    let seen = String::from_utf8(phone.live.timeline().encode()).unwrap();
    assert_eq!(words_in(&seen), WORDS.to_vec(), "the scenario");
    assert_eq!(words_in(&all_sent(&w.events)), Vec::<&str>::new());
    same_layout(&phone, &w.view);
    let captions: Vec<&str> = w
        .view
        .timeline()
        .steps
        .iter()
        .map(|s| s.caption.as_str())
        .collect();
    let one = ["Open an app", "Tap", "Open a link", "Type text"];
    assert_eq!(captions, [one, one].concat());
    assert_eq!(w.view.timeline().activity.caption(), "Using a tool");
}

/// The words come with "See what Jarvis sees" and go with it, also those that were already
/// waiting for a slow line, while the device keeps watching.
#[test]
fn the_words_of_the_view_come_and_go_with_their_permission() {
    let mut rig = Rig::new();
    let (link, creds) = rig.pair("Mac");
    allow(&mut rig, &creds, true);
    let mut w = Watcher::new(link);
    let fx = w.request(&mut rig, ViewerRequest::StartWatching);
    w.drain(&mut rig, &fx);
    let mut phone = Phone::new("t");
    phone.chats("The biopsy result is here, call me");
    let fx = phone.publish(&mut rig);
    w.drain(&mut rig, &fx);
    assert_eq!(words_in(&all_sent(&w.events)), Vec::<&str>::new());

    let switch = |rig: &mut Rig, w: &mut Watcher, on: bool| {
        let fx = rig.local(LocalEvent::PermissionsChanged {
            device_id: creds.device_id,
            permissions: reads(on),
        });
        w.events.clear();
        w.drain(rig, &fx);
    };
    switch(&mut rig, &mut w, true);
    let text = |t: &ViewerTimeline| String::from_utf8(t.encode()).unwrap();
    let there = words_in(&text(phone.live.timeline()));
    assert!(there.contains(&"biopsy"), "the scenario");
    assert_eq!(words_in(&text(w.view.timeline())), there);
    same_layout(&phone, &w.view);

    // The line stands still; what waits for it has words in it.
    w.events.clear();
    let mut held = Vec::new();
    for i in 0..60 {
        rig.now += MIN_SCREEN_INTERVAL_MS;
        phone.chats(&format!("Rent: 1,250 EUR {i} {}", "biopsy ".repeat(20)));
        held.push(phone.publish(&mut rig));
    }
    for fx in held {
        w.take(&mut rig, &fx, false);
    }
    switch(&mut rig, &mut w, false);
    let fx = rig.hub.written(w.link.conn, usize::MAX, rig.now);
    w.drain(&mut rig, &fx);
    assert_eq!(words_in(&all_sent(&w.events)), Vec::<&str>::new());
    same_layout(&phone, &w.view);
    assert_eq!(words_in(&text(w.view.timeline())), Vec::<&str>::new());

    // It goes on without them.
    phone.chats("The biopsy result is here, call me");
    rig.now += 1_000;
    let fx = phone.publish(&mut rig);
    w.drain(&mut rig, &fx);
    // The second of the two screens comes when one is due again.
    rig.now += MIN_SCREEN_INTERVAL_MS;
    let fx = rig.hub.tick(rig.now);
    w.drain(&mut rig, &fx);
    assert_eq!(words_in(&all_sent(&w.events)), Vec::<&str>::new());
    same_layout(&phone, &w.view);
    assert!(!w.view.needs_resync());
}

/// Two devices watch one run, each as it may.
#[test]
fn each_watching_device_gets_what_it_may_see() {
    let mut rig = Rig::new();
    let (a, creds_a) = pair_reader(&mut rig, "Mac");
    let (b, creds_b) = rig.pair("iPad");
    let mut phone = Phone::new("t");
    let watch = |rig: &mut Rig, link: Link, creds: &jarvis_remote::ClientCredentials| {
        allow(rig, creds, true);
        let mut w = Watcher::new(link);
        let fx = w.request(rig, ViewerRequest::StartWatching);
        w.drain(rig, &fx);
        w
    };
    let mut reader = watch(&mut rig, a, &creds_a);
    let mut layout = watch(&mut rig, b, &creds_b);
    for i in 0..4 {
        rig.now += 1_000;
        phone.chats(&format!("The biopsy result is here {i}"));
        let fx = phone.publish(&mut rig);
        reader.drain(&mut rig, &fx);
        layout.drain(&mut rig, &fx);
        // The second of the two screens comes when one is due again.
        rig.now += MIN_SCREEN_INTERVAL_MS;
        let fx = rig.hub.tick(rig.now);
        reader.drain(&mut rig, &fx);
        layout.drain(&mut rig, &fx);
    }
    same_as_phone(&phone, &reader.view);
    same_layout(&phone, &layout.view);
    assert_eq!(words_in(&all_sent(&layout.events)), Vec::<&str>::new());
}

/// While the task waits for its owner they open a private chat. Neither a device that may see
/// and watch everything nor one that may only watch the layout is sent anything of it, or of the
/// app that waits: no words, no name, no outline. A device that asks for the whole picture
/// again gets no more. Once Jarvis looks for itself again, both see on.
/// Failed before: the chat was drawn on both devices, with its words on one of them.
#[test]
fn what_the_owner_opens_during_a_wait_is_not_streamed() {
    let mut rig = Rig::new();
    let (a, creds_a) = pair_reader(&mut rig, "Mac");
    let (b, creds_b) = rig.pair("iPad");
    let mut watchers = [(a, &creds_a), (b, &creds_b)].map(|(link, creds)| {
        allow(&mut rig, creds, true);
        let mut w = Watcher::new(link);
        let fx = w.request(&mut rig, ViewerRequest::StartWatching);
        w.drain(&mut rig, &fx);
        w
    });
    let mut phone = Phone::new("t");
    // What the core asks for, and whether that is part of a wait for the owner.
    let step = |phone: &mut Phone, effect: p::Effect, owner: bool, event: p::Event| {
        phone.number += 1;
        phone.live.apply(Update::Effect {
            effect: effect.clone(),
            number: phone.number,
        });
        phone.live.apply(Update::Progress(p::Progress {
            owner_need: owner.then_some(p::OwnerNeed::Password),
            ..p::Progress::default()
        }));
        phone.live.apply(Update::EffectCompleted { effect, event });
    };
    let look = p::Effect::Observe { screenshot: false };
    let wait = p::Effect::AwaitOwner {
        need: p::OwnerNeed::Password,
        app: "com.example.app".into(),
        place: "Example".into(),
        reason: "Please enter the password in Example.".into(),
        waited_ms: 0,
    };
    let form = |words: &str| observed(screen_tree(&[words.to_owned()]), false);
    let show = |rig: &mut Rig, phone: &Phone, watchers: &mut [Watcher; 2]| {
        rig.now += 1_000;
        let fx = phone.publish(rig);
        for w in watchers.iter_mut() {
            w.drain(rig, &fx);
        }
    };

    step(&mut phone, look.clone(), false, form("Sign in"));
    show(&mut rig, &phone, &mut watchers);
    assert!(
        all_sent(&watchers[0].events).contains("Sign in"),
        "the scenario"
    );
    assert!(
        all_sent(&watchers[1].events).contains("\"frame\""),
        "the scenario"
    );
    watchers.iter_mut().for_each(|w| w.events.clear());

    for seen in [
        chat_seen("See you at the clinic at nine"),
        form("Forgot password?"),
    ] {
        step(&mut phone, wait.clone(), true, p::Event::Tick);
        show(&mut rig, &phone, &mut watchers);
        step(&mut phone, look.clone(), true, seen);
        show(&mut rig, &phone, &mut watchers);
        for w in &mut watchers {
            let fx = w.request(&mut rig, ViewerRequest::ViewerResync);
            w.drain(&mut rig, &fx);
        }
    }
    for w in &watchers {
        let sent = all_sent(&w.events);
        assert!(sent.contains("a step only you can do"), "{sent}");
        for told in [
            "clinic",
            "Meyer",
            "Chatter",
            "Forgot",
            "Example",
            "com.example",
            "\"frame\"",
        ] {
            assert!(!sent.contains(told), "{told}: {sent}");
        }
    }
    let drawn = |t: &ViewerTimeline| t.current_screen().map_or(0, |s| s.elements.len());
    assert!(
        drawn(phone.live.timeline()) > 0,
        "the phone goes on showing the app that waits"
    );

    step(&mut phone, look, false, form("Orders"));
    show(&mut rig, &phone, &mut watchers);
    same_as_phone(&phone, &watchers[0].view);
    same_layout(&phone, &watchers[1].view);
    assert!(all_sent(&watchers[0].events).contains("Orders"));
}
