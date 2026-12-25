//! What a device shows is what the phone last told it, so the phone has to tell it again
//! whenever that can have become wrong: after a reconnect, after a change of its
//! permissions, when a question goes away without an answer, and when a new hub takes over
//! a task that already runs (review of 2026-12-24, remote control: REM-3, REM-4, REM-5,
//! REM-7, REM-9, REM-13, REM-14, REM-15).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_proto::{Action, OutcomeStatus, Phase, Progress, RiskCategory};
use jarvis_remote::{
    AuditEvent, ClientMessage, CloseReason, HubEffect, HubError, LocalEvent, RemoteHub,
    RemotePermissions, ServerMessage, IDLE_TIMEOUT_MS, PENDING_CONFIRM_TTL_MS, PING_INTERVAL_MS,
};

/// "The task runs" or "it waits for an unlock", as every device with `see_progress` may
/// know it: no step, no app, no action, no text.
fn coarse(waiting: bool) -> ServerMessage {
    ServerMessage::Progress {
        step: 0,
        phase: if waiting {
            Phase::WaitingForUnlock
        } else {
            Phase::Acting
        },
        app: None,
        last_action: None,
        screen_text: None,
        waiting_for_unlock: waiting,
    }
}

fn waits_for_unlock(waiting: bool) -> LocalEvent {
    LocalEvent::Progress {
        progress: Progress {
            step: 3,
            phase: if waiting {
                Phase::WaitingForUnlock
            } else {
                Phase::Acting
            },
            last_action: Some(Action::Look),
            app: Some("com.apple.MobileSMS".into()),
            waiting_for_unlock: waiting,
            ..Progress::default()
        },
        screen_text: None,
    }
}

fn busy(msgs: &[ServerMessage]) -> Option<bool> {
    msgs.iter()
        .find_map(|m| match m {
            ServerMessage::Welcome { busy, .. } => Some(*busy),
            _ => None,
        })
        .expect("no welcome")
}

const APPROVE_ONLY: RemotePermissions = RemotePermissions {
    start_tasks: false,
    see_progress: false,
    see_screen_text: false,
    approve: true,
};

// ---- REM-5: a (re)connected device is told how the running task stands ----------------

#[test]
fn a_device_that_connects_while_the_phone_waits_for_an_unlock_is_told() {
    let mut rig = Rig::new();
    let (link, creds) = rig.pair("Mac");
    rig.local(started(None));
    rig.local(waits_for_unlock(true));
    // Its connection was not there when the wait began (or it dropped since).
    rig.hub.connection_closed(link.conn);
    let mut again = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert_eq!(busy(&msgs), Some(true));
    let (_, msgs) = rig.request(&mut again, ClientMessage::Subscribe);
    assert_eq!(
        msgs,
        vec![coarse(true)],
        "nobody is told an unlock is needed"
    );
    // Told once: the same state is not sent again with the next progress.
    assert!(rig.local_to(&mut again, waits_for_unlock(true)).is_empty());
}

#[test]
fn after_a_reconnect_a_device_is_told_that_the_wait_is_over() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("Mac");
    rig.request(&mut link, ClientMessage::Subscribe);
    rig.local_to(&mut link, started(None));
    let told = rig.local_to(&mut link, waits_for_unlock(true));
    assert_eq!(told, vec![coarse(true)]);
    rig.hub.connection_closed(link.conn);
    rig.local(waits_for_unlock(false));
    let mut again = rig.connect(&creds);
    rig.request(&mut again, ClientMessage::Hello);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Subscribe);
    assert_eq!(msgs, vec![coarse(false)], "it keeps saying it waits");
}

#[test]
fn a_device_that_subscribes_while_nothing_runs_is_told_nothing() {
    let mut rig = Rig::new();
    let (mut link, _) = rig.pair("Mac");
    let (_, msgs) = rig.request(&mut link, ClientMessage::Subscribe);
    assert!(msgs.is_empty(), "{msgs:?}");
    // Nor of a task that ended.
    rig.local_to(&mut link, started(None));
    rig.local_to(&mut link, waits_for_unlock(true));
    rig.local_to(&mut link, finished(None, OutcomeStatus::Interrupted, "x"));
    let (_, msgs) = rig.request(&mut link, ClientMessage::Subscribe);
    assert!(msgs.is_empty(), "{msgs:?}");
}

// ---- REM-4: only a device that hears of the end is told that a task runs --------------

#[test]
fn a_device_that_would_not_hear_the_end_is_not_told_that_a_task_runs() {
    for perms in [
        APPROVE_ONLY,
        RemotePermissions {
            see_screen_text: true,
            ..RemotePermissions::NONE
        },
        RemotePermissions {
            start_tasks: true,
            ..RemotePermissions::NONE
        },
    ] {
        let mut rig = Rig::new();
        let (mut link, creds) = rig.pair("iPad");
        rig.set_permissions(&mut link, &creds, perms);
        rig.local(started(None));
        let (_, msgs) = rig.request(&mut link, ClientMessage::Hello);
        let told = busy(&msgs);
        let at_the_end = rig.local_to(&mut link, finished(None, OutcomeStatus::Success, "x"));
        assert!(at_the_end.is_empty(), "{at_the_end:?}");
        assert_eq!(told, None, "{perms:?} shows \"Task running\" for ever");
    }
}

#[test]
fn a_device_is_told_that_its_own_task_runs_also_after_a_reconnect() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    let start_only = RemotePermissions {
        start_tasks: true,
        ..RemotePermissions::NONE
    };
    rig.set_permissions(&mut link, &creds, start_only);
    let (fx, _) = rig.request(
        &mut link,
        ClientMessage::StartTask {
            text: "Open Notes".into(),
        },
    );
    let id = task_id(&fx);
    assert_eq!(
        rig.local_to(&mut link, started(id)),
        vec![ServerMessage::TaskStarted]
    );
    rig.hub.connection_closed(link.conn);
    let mut again = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert_eq!(busy(&msgs), Some(true));
    let end = rig.local_to(&mut again, finished(id, OutcomeStatus::Success, "x"));
    assert!(matches!(end[..], [ServerMessage::Finished { .. }]));
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert_eq!(busy(&msgs), None);
}

// ---- REM-7: an approver gets an open question whenever it connects --------------------

#[test]
fn an_approver_that_connects_while_a_question_is_open_gets_it() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    rig.set_permissions(&mut link, &creds, APPROVE_ONLY);
    rig.hub.connection_closed(link.conn);
    rig.local(started(None));
    rig.local(confirm_event(RiskCategory::SendMessage, "Send \"hi\"?"));
    let request_id = rig.hub.pending_request_id().unwrap();
    let mut again = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert!(
        msgs.iter().any(|m| matches!(
            m,
            ServerMessage::ConfirmPending { request_id: id, can_approve: true, .. } if *id == request_id
        )),
        "{msgs:?}"
    );
    let (fx, _) = rig.request(
        &mut again,
        ClientMessage::Decision {
            request_id,
            approved: true,
        },
    );
    assert!(matches!(
        actions(&fx)[..],
        [HubEffect::Decide { approved: true, .. }]
    ));
}

#[test]
fn hello_shows_no_question_to_a_device_that_may_not_answer_it() {
    for (category, phone_only) in [
        (RiskCategory::Payment, false),
        (RiskCategory::Delete, false),
        (RiskCategory::SendMessage, true),
    ] {
        let mut rig = Rig::new();
        let (mut link, creds) = rig.pair("iPad");
        rig.set_permissions(&mut link, &creds, APPROVE_ONLY);
        rig.local(started(None));
        let mut ev = confirm_event(category, "Pay $5?");
        if let LocalEvent::ConfirmRequested { request } = &mut ev {
            request.phone_only = phone_only;
        }
        rig.local(ev);
        let (_, msgs) = rig.request(&mut link, ClientMessage::Hello);
        assert!(
            matches!(msgs[..], [ServerMessage::Welcome { .. }]),
            "{category:?}: {msgs:?}"
        );
    }
}

// ---- REM-9: what a permission showed goes with it, what a new one allows arrives ------

/// A device with every permission, subscribed, during a task with a question open.
fn everything_on_with_a_question(category: RiskCategory) -> (Rig, Link, ClientCreds) {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    let all = RemotePermissions {
        start_tasks: true,
        see_progress: true,
        see_screen_text: true,
        approve: true,
    };
    rig.set_permissions(&mut link, &creds, all);
    rig.request(&mut link, ClientMessage::Subscribe);
    rig.local_to(&mut link, started(None));
    let shown = rig.local_to(
        &mut link,
        progress_event(4, Action::Look, Some("Chat with Ana")),
    );
    assert!(matches!(
        &shown[..],
        [ServerMessage::Progress {
            screen_text: Some(_),
            ..
        }]
    ));
    rig.local_to(&mut link, confirm_event(category, "Send \"hi\" to Ana?"));
    (rig, link, creds)
}

type ClientCreds = jarvis_remote::ClientCredentials;

#[test]
fn screen_text_switched_off_replaces_the_detail_the_device_shows() {
    let (mut rig, mut link, creds) = everything_on_with_a_question(RiskCategory::Payment);
    let new = RemotePermissions {
        see_screen_text: false,
        approve: false,
        ..RemotePermissions::NEW_DEVICE
    };
    let msgs = rig.set_permissions(&mut link, &creds, new);
    assert_eq!(
        msgs[0],
        ServerMessage::PermissionsChanged { permissions: new }
    );
    assert!(msgs.contains(&coarse(false)), "{msgs:?}");
    // The question's own words go too; that it waits, and for what kind of thing, stays.
    let question = msgs
        .iter()
        .find_map(|m| match m {
            ServerMessage::ConfirmPending {
                summary,
                can_approve,
                ..
            } => Some((summary.clone(), *can_approve)),
            _ => None,
        })
        .expect("the question keeps the words of the screen");
    assert_eq!(
        question,
        ("Waiting for confirmation (payment)".to_owned(), false)
    );
}

#[test]
fn approve_switched_off_takes_the_answer_buttons_and_on_brings_them() {
    let (mut rig, mut link, creds) = everything_on_with_a_question(RiskCategory::SendMessage);
    let request = rig.hub.pending_request_id().unwrap();
    let can = |rig: &mut Rig, link: &mut Link, approve: bool| {
        let msgs = rig.set_permissions(
            link,
            &creds,
            RemotePermissions {
                approve,
                ..RemotePermissions::NEW_DEVICE
            },
        );
        msgs.iter().find_map(|m| match m {
            ServerMessage::ConfirmPending {
                request_id,
                can_approve,
                ..
            } if *request_id == request => Some(*can_approve),
            _ => None,
        })
    };
    assert_eq!(can(&mut rig, &mut link, false), Some(false));
    assert_eq!(can(&mut rig, &mut link, true), Some(true));
    // Nothing changed about the question: it is not sent again.
    assert_eq!(can(&mut rig, &mut link, true), None);
}

#[test]
fn a_device_that_may_no_longer_see_a_question_loses_it() {
    let (mut rig, mut link, creds) = everything_on_with_a_question(RiskCategory::SendMessage);
    let request_id = rig.hub.pending_request_id().unwrap();
    let msgs = rig.set_permissions(&mut link, &creds, RemotePermissions::NONE);
    assert!(
        msgs.contains(&ServerMessage::ConfirmResolved { request_id }),
        "{msgs:?}"
    );
    // It was shown the question once; it may not answer it now, not even with a no.
    let (fx, _) = rig.request(
        &mut link,
        ClientMessage::Decision {
            request_id,
            approved: false,
        },
    );
    assert!(actions(&fx).is_empty(), "{fx:?}");
    assert_eq!(
        rig.hub.pending_request_id(),
        Some(request_id),
        "the phone still asks its owner"
    );
}

#[test]
fn approve_given_while_a_question_is_open_offers_it() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    rig.set_permissions(&mut link, &creds, RemotePermissions::NONE);
    rig.local(started(None));
    rig.local(confirm_event(RiskCategory::SendMessage, "Send \"hi\"?"));
    let msgs = rig.set_permissions(&mut link, &creds, APPROVE_ONLY);
    assert!(
        msgs.iter().any(|m| matches!(
            m,
            ServerMessage::ConfirmPending {
                can_approve: true,
                ..
            }
        )),
        "{msgs:?}"
    );
}

/// A device that is told only of questions it may answer keeps the card of one that a newer
/// question replaced, unless it is told that the first is gone.
#[test]
fn a_newer_question_takes_the_one_before_from_every_device() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    rig.set_permissions(&mut link, &creds, APPROVE_ONLY);
    rig.local(started(None));
    let msgs = rig.local_to(
        &mut link,
        confirm_event(RiskCategory::SendMessage, "Send \"hi\"?"),
    );
    assert!(matches!(msgs[..], [ServerMessage::ConfirmPending { .. }]));
    let first = rig.hub.pending_request_id().unwrap();
    let msgs = rig.local_to(&mut link, confirm_event(RiskCategory::Payment, "Pay $5?"));
    assert_eq!(
        msgs,
        vec![ServerMessage::ConfirmResolved { request_id: first }]
    );
}

// ---- REM-13: Confirm just after the time ran out --------------------------------------

#[test]
fn confirming_a_device_whose_time_ran_out_still_tells_it_and_closes_it() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair_pending("Late");
    // Kept alive by pings, but not confirmed for ten minutes; no tick has run since.
    for _ in 1..PENDING_CONFIRM_TTL_MS / PING_INTERVAL_MS {
        rig.now += PING_INTERVAL_MS;
        rig.request(&mut link, ClientMessage::Ping);
    }
    rig.now += PING_INTERVAL_MS;
    assert_eq!(
        rig.hub.confirm_device(creds.device_id, rig.now),
        Err(HubError::UnknownDevice)
    );
    let fx = rig.hub.tick(rig.now);
    assert_eq!(closed(&fx, link.conn), Some(CloseReason::Revoked));
    assert_eq!(deliver(&mut link, &fx), vec![ServerMessage::Removed]);
    assert!(audits(&fx).contains(&AuditEvent::PendingExpired));
    assert!(fx.contains(&HubEffect::StoreChanged));
    assert!(rig.hub.pending_devices().is_empty());
}

// ---- REM-3 and REM-14: a new hub takes over a running task ----------------------------

#[test]
fn a_running_task_announced_with_its_device_to_a_new_hub_stops_with_the_device() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    let (fx, _) = rig.request(
        &mut link,
        ClientMessage::StartTask {
            text: "Open Notes".into(),
        },
    );
    let id = task_id(&fx);
    rig.local(started(id));
    // Remote control off and on (or a rebuilt hub): the task goes on, the hub is new.
    let json = rig.hub.to_json();
    let mut rig = Rig::with_hub(RemoteHub::from_json("Test Phone", &json).unwrap());
    rig.local(LocalEvent::SessionStarted {
        task_id: id,
        device_id: Some(creds.device_id),
    });
    let fx = rig.local(LocalEvent::DeviceRevoked {
        device_id: creds.device_id,
    });
    assert_eq!(
        actions(&fx),
        vec![HubEffect::CancelTask {
            device_id: creds.device_id,
            task_id: id,
        }]
    );
}

#[test]
fn a_task_announced_for_a_device_that_is_not_paired_belongs_to_nobody() {
    let mut rig = Rig::new();
    let (_link, creds) = rig.pair("iPad");
    let other = jarvis_remote::DeviceId([0xEE; 16]);
    rig.local(LocalEvent::SessionStarted {
        task_id: Some(77),
        device_id: Some(other),
    });
    let fx = rig.local(LocalEvent::DeviceRevoked {
        device_id: creds.device_id,
    });
    assert!(actions(&fx).is_empty(), "{fx:?}");
}

// ---- REM-15: how its own task ended, also when the device was away --------------------

/// The device starts a task; the hub is told that it started. Returns the task's id.
fn start_own_task(rig: &mut Rig, link: &mut Link) -> Option<u64> {
    let (fx, _) = rig.request(
        link,
        ClientMessage::StartTask {
            text: "Open Notes".into(),
        },
    );
    let id = task_id(&fx);
    assert!(id.is_some());
    rig.local_to(link, started(id));
    id
}

fn ends(msgs: &[ServerMessage]) -> Vec<(OutcomeStatus, String)> {
    msgs.iter()
        .filter_map(|m| match m {
            ServerMessage::Finished { status, summary } => Some((*status, summary.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_device_that_was_away_when_its_task_ended_is_told_once_how() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    let id = start_own_task(&mut rig, &mut link);
    rig.hub.connection_closed(link.conn);
    rig.local(finished(id, OutcomeStatus::Failed, "No note of Anna's"));
    // The phone does something else by the time the device is back.
    rig.local(started(None));

    let mut again = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert_eq!(
        ends(&msgs),
        vec![(OutcomeStatus::Failed, "Task failed".to_owned())]
    );
    // First how that task ended, then what is true now: the other way round the device would
    // take the old end for the end of the task that runs.
    assert!(
        matches!(
            msgs[..],
            [
                ServerMessage::Finished { .. },
                ServerMessage::Welcome {
                    busy: Some(true),
                    ..
                }
            ]
        ),
        "{msgs:?}"
    );
    // Not again on this connection, nor on the next once it was there to hear it.
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert!(ends(&msgs).is_empty());
    rig.now += PING_INTERVAL_MS;
    rig.request(&mut again, ClientMessage::Ping);
    rig.hub.connection_closed(again.conn);
    let mut third = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut third, ClientMessage::Hello);
    assert!(ends(&msgs).is_empty(), "{msgs:?}");
}

#[test]
fn an_end_sent_to_a_device_that_was_gone_already_is_told_when_it_is_back() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    let id = start_own_task(&mut rig, &mut link);
    // The device has just been suspended; the phone cannot know that yet and sends the end.
    let sent = rig.local(finished(id, OutcomeStatus::Success, "x"));
    assert!(!sends(&sent, link.conn).is_empty(), "the scenario");
    rig.now += IDLE_TIMEOUT_MS + 1;
    let fx = rig.hub.tick(rig.now);
    assert!(closed(&fx, link.conn).is_some());

    let mut again = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert_eq!(
        ends(&msgs),
        vec![(OutcomeStatus::Success, "Task completed".to_owned())]
    );
}

#[test]
fn a_missed_end_is_worded_by_the_permissions_of_the_moment_it_is_told() {
    for (before, after, words) in [
        (true, false, "Task completed"),
        (false, true, "Wrote to Anna"),
    ] {
        let mut rig = Rig::new();
        let (mut link, creds) = rig.pair("iPad");
        let with = |text| RemotePermissions {
            see_screen_text: text,
            ..RemotePermissions::NEW_DEVICE
        };
        rig.set_permissions(&mut link, &creds, with(before));
        let id = start_own_task(&mut rig, &mut link);
        rig.hub.connection_closed(link.conn);
        rig.local(finished(id, OutcomeStatus::Success, "Wrote to Anna"));
        rig.local(LocalEvent::PermissionsChanged {
            device_id: creds.device_id,
            permissions: with(after),
        });
        let mut again = rig.connect(&creds);
        let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
        assert_eq!(ends(&msgs)[0].1, words);
    }
}

#[test]
fn a_missed_end_is_nobody_elses_and_goes_with_the_next_task() {
    let mut rig = Rig::new();
    let (mut mine, my_creds) = rig.pair("iPad");
    let (other, other_creds) = rig.pair("Mac");
    let id = start_own_task(&mut rig, &mut mine);
    for link in [&mine, &other] {
        rig.hub.connection_closed(link.conn);
    }
    rig.local(finished(id, OutcomeStatus::Failed, "x"));
    // Another device is not told of it, nor anyone of a task of the owner.
    let mut other = rig.connect(&other_creds);
    let (_, msgs) = rig.request(&mut other, ClientMessage::Hello);
    assert!(ends(&msgs).is_empty(), "{msgs:?}");
    // The device started another task before it said hello: the old end is no news.
    let mut again = rig.connect(&my_creds);
    start_own_task(&mut rig, &mut again);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert!(ends(&msgs).is_empty(), "{msgs:?}");
}

// ---- The end of a task between the welcome and the subscription ------------------------

/// A device subscribes once it has read the welcome, and the task it was just told of can end
/// before that. Found by random runs of phone and device: the device showed a running task for
/// good.
#[test]
fn a_task_that_ends_before_the_device_has_subscribed_is_told_to_have_ended() {
    let mut rig = Rig::new();
    let (link, creds) = rig.pair("iPad");
    rig.hub.connection_closed(link.conn);
    rig.local(started(None));

    let mut again = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut again, ClientMessage::Hello);
    assert!(
        matches!(
            msgs[..],
            [ServerMessage::Welcome {
                busy: Some(true),
                ..
            }]
        ),
        "{msgs:?}"
    );
    let msgs = rig.local_to(&mut again, finished(None, OutcomeStatus::Success, "Done"));
    assert_eq!(
        ends(&msgs),
        vec![(OutcomeStatus::Success, "Task completed".to_owned())]
    );
    // It was told of this one only: whoever has not subscribed hears nothing of the next.
    rig.local(started(None));
    let msgs = rig.local_to(&mut again, finished(None, OutcomeStatus::Success, "Done"));
    assert!(msgs.is_empty(), "{msgs:?}");
}

/// A start that came to nothing (Jarvis was still looking at another one, something was
/// missing) is told to the device that asked. The others never heard of it. Found by random
/// runs: they showed "Failed" for a task that never ran.
#[test]
fn a_start_that_came_to_nothing_is_told_to_nobody_else() {
    let mut rig = Rig::new();
    let (mut mac, _) = rig.pair("Mac");
    let (mut pad, creds) = rig.pair("iPad");
    rig.request(&mut mac, ClientMessage::Subscribe);
    rig.request(&mut pad, ClientMessage::Subscribe);
    let start = ClientMessage::StartTask {
        text: "Turn off Wi-Fi".into(),
    };
    let (fx, _) = rig.request(&mut mac, start.clone());
    let failed = rig.local(finished(task_id(&fx), OutcomeStatus::Failed, "Busy"));
    assert_eq!(ends(&deliver(&mut mac, &failed)).len(), 1);
    assert_eq!(deliver(&mut pad, &failed), vec![]);

    // Who was told in between that the phone is busy is told that it is no longer.
    rig.hub.connection_closed(pad.conn);
    let (fx, _) = rig.request(&mut mac, start);
    let mut pad = rig.connect(&creds);
    let (_, msgs) = rig.request(&mut pad, ClientMessage::Hello);
    assert_eq!(busy(&msgs), Some(true), "the scenario");
    let failed = rig.local(finished(task_id(&fx), OutcomeStatus::Failed, "Busy"));
    assert_eq!(ends(&deliver(&mut mac, &failed)).len(), 1);
    assert_eq!(ends(&deliver(&mut pad, &failed)).len(), 1);
}

#[test]
fn an_end_is_not_told_to_a_device_that_may_no_longer_hear_it() {
    let mut rig = Rig::new();
    let (mut link, creds) = rig.pair("iPad");
    rig.local(started(None));
    let (_, msgs) = rig.request(&mut link, ClientMessage::Hello);
    assert!(matches!(
        msgs[..],
        [ServerMessage::Welcome {
            busy: Some(true),
            ..
        }]
    ));
    let blind = RemotePermissions {
        start_tasks: true,
        ..RemotePermissions::NONE
    };
    rig.set_permissions(&mut link, &creds, blind);
    let msgs = rig.local_to(&mut link, finished(None, OutcomeStatus::Success, "Done"));
    assert!(msgs.is_empty(), "{msgs:?}");
}

/// RUN-23: a long answer reaches a device that may read it as a whole, as on the phone, whether
/// the device is there when its task ends or comes back later. Before, both the phone and the
/// device cut it at 500 characters without a sign.
#[test]
fn a_long_answer_reaches_the_device_whole() {
    let answer = format!(
        "{}The last is at nine.",
        "A meeting, then lunch. ".repeat(80)
    );
    assert!(answer.chars().count() > 1_800);
    for away in [false, true] {
        let mut rig = Rig::new();
        let (mut link, creds) = rig.pair("iPad");
        rig.set_permissions(
            &mut link,
            &creds,
            RemotePermissions {
                see_screen_text: true,
                ..RemotePermissions::NEW_DEVICE
            },
        );
        let id = start_own_task(&mut rig, &mut link);
        let end = finished(id, OutcomeStatus::Success, &answer);
        let msgs = if away {
            rig.hub.connection_closed(link.conn);
            rig.local(end);
            let mut again = rig.connect(&creds);
            rig.request(&mut again, ClientMessage::Hello).1
        } else {
            let fx = rig.local(end);
            deliver(&mut link, &fx)
        };
        assert_eq!(ends(&msgs), [(OutcomeStatus::Success, answer.clone())]);
    }
}
