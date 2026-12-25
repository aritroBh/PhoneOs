//! The runner protocol: messages as raw bytes, trees through the encoder, and a whole
//! channel whose bytes are cut, joined, damaged, replayed and dropped on the way.

use jarvis_proto::{Expect, Key, Orientation, Point, RunnerCommand, RunnerFailure, RunnerResult};
use jarvis_runner::message::{decode_reply, decode_request, encode_reply, encode_request};
use jarvis_runner::{
    ClientEvent, LockState, Reply, Request, RunnerClientChannel, RunnerServerChannel, Screenshot,
    ServerEvent, Snapshot,
};

use crate::bytes::Src;
use crate::text::{opt_text, text};
use crate::tree;

/// Any bytes: a message or an error, and a message that decodes encodes to the same one.
fn messages(data: &[u8]) {
    if let Ok((id, until, request)) = decode_request(data) {
        let again = encode_request(id, until, &request).expect("a decoded request encodes");
        assert_eq!(again, data, "a request has one encoding");
    }
    if let Ok((id, reply)) = decode_reply(data) {
        let again = encode_reply(id, &reply).expect("a decoded reply encodes");
        let back = decode_reply(&again).expect("an encoded reply decodes");
        assert_eq!(
            format!("{back:?}"),
            format!("{:?}", (id, reply)),
            "a reply round trip"
        );
    }
}

pub(super) fn command(s: &mut Src<'_>) -> RunnerCommand {
    let expect = s.chance(60).then(|| Expect { bundle_id: text(s) });
    let n = |s: &mut Src<'_>| f64::from(s.u16()) / 8.0;
    match s.below(9) {
        0 => RunnerCommand::Tap {
            x: n(s),
            y: n(s),
            expect,
        },
        1 => RunnerCommand::LongPress {
            x: n(s),
            y: n(s),
            duration_ms: s.u64(),
            expect,
        },
        2 => RunnerCommand::Swipe {
            from: Point::new(n(s), n(s)),
            to: Point::new(n(s), n(s)),
            duration_ms: s.u64(),
            expect,
        },
        3 => RunnerCommand::TypeText {
            text: text(s),
            expect,
        },
        4 => RunnerCommand::PressKey {
            key: *s.pick(&[
                Key::Return,
                Key::Delete,
                Key::Tab,
                Key::Space,
                Key::Escape,
                Key::Home,
            ]),
            expect,
        },
        5 => RunnerCommand::LaunchApp { bundle_id: text(s) },
        6 => RunnerCommand::OpenUrl { url: text(s) },
        7 => RunnerCommand::TouchKey {
            key: text(s),
            x: n(s),
            y: n(s),
            expect,
        },
        _ => RunnerCommand::Wait { ms: s.u64() },
    }
}

pub(super) fn request(s: &mut Src<'_>) -> Request {
    match s.below(7) {
        0 => Request::Hello {
            protocol_version: s.u8(),
        },
        1 => Request::Snapshot {
            include_screenshot: s.chance(50),
        },
        2 | 3 => Request::Perform {
            command: command(s),
        },
        4 if s.chance(50) => Request::StayAwake,
        4 => Request::LockState,
        5 => Request::ViewerScreenshot,
        _ => Request::FrontBundleId,
    }
}

fn shot(s: &mut Src<'_>) -> Option<Screenshot> {
    s.chance(30).then(|| Screenshot {
        data: s.bytes(40).to_vec(),
        mime_type: text(s),
        pixel_width: s.u32(),
        pixel_height: s.u32(),
        scale: s.chance(50).then(|| f64::from(s.u8())),
    })
}

fn lock(s: &mut Src<'_>) -> LockState {
    *s.pick(&[LockState::Locked, LockState::Unlocked, LockState::Unknown])
}

/// Frames as the shell hands them over: finite (`Rect.sanitized`).
fn finite(root: &mut jarvis_proto::UiNode) {
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let f = &mut n.frame;
        for v in [&mut f.x, &mut f.y, &mut f.width, &mut f.height] {
            *v = if v.is_finite() {
                v.clamp(-1e5, 1e5)
            } else {
                0.0
            };
        }
        stack.extend(n.children.iter_mut());
    }
}

pub(super) fn reply(s: &mut Src<'_>, to: &Request) -> Reply {
    if s.chance(8) {
        return Reply::Error { message: text(s) };
    }
    if s.chance(5) {
        return Reply::Busy {
            operation: text(s),
            app: opt_text(s, 60),
            for_ms: u64::from(s.u16()),
        };
    }
    match to {
        Request::Hello { .. } => Reply::Hello {
            protocol_version: s.u8(),
            runner: text(s),
        },
        Request::Snapshot { .. } => {
            let mut screen = tree::screen(s);
            finite(&mut screen.root);
            Reply::Snapshot(Box::new(Snapshot {
                root: screen.root,
                app_bundle_id: screen.app_bundle_id,
                app_name: screen.app_name,
                screen_size: screen.size,
                keyboard_visible: screen.keyboard_visible,
                orientation: *s.pick(&[Orientation::Portrait, Orientation::LandscapeLeft]),
                device_locked: s.chance(20),
                lock_state: lock(s),
                notes: (0..s.below(4)).map(|_| text(s)).collect(),
                screenshot: shot(s),
                tree_cut: screen.tree_cut,
            }))
        }
        Request::Perform { .. } => Reply::Performed(RunnerResult {
            ok: s.chance(70),
            error: opt_text(s, 30),
            failure: *s.pick(&[
                None,
                Some(RunnerFailure::DeviceLocked),
                Some(RunnerFailure::Stale),
                Some(RunnerFailure::BannerStays),
                Some(RunnerFailure::Other),
            ]),
        }),
        Request::LockState | Request::StayAwake => Reply::LockState(lock(s)),
        Request::ViewerScreenshot => Reply::ViewerScreenshot(shot(s)),
        Request::FrontBundleId => Reply::FrontBundleId(opt_text(s, 80)),
    }
}

/// Hands `bytes` over in random pieces.
fn pieces<'b>(s: &mut Src<'_>, bytes: &'b [u8]) -> Vec<&'b [u8]> {
    if s.chance(70) {
        return vec![bytes];
    }
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() && out.len() < 20 {
        let n = 1 + s.below(200).min(rest.len() - 1);
        let (a, b) = rest.split_at(n);
        out.push(a);
        rest = b;
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

/// The keys one side holds: the lasting one, the one of this launch, or both.
#[derive(Clone, Copy)]
struct Held {
    lasting: Option<[u8; 32]>,
    launch: Option<[u8; 32]>,
}

/// The keys of the client and of the server. Mostly the same lasting one; else any of three
/// for each place, so that a key also turns up as the other kind, where it must not count.
fn keys(s: &mut Src<'_>, pool: &[[u8; 32]; 3]) -> (Held, Held) {
    if s.chance(50) {
        let one = Held {
            lasting: Some(pool[0]),
            launch: None,
        };
        return (one, one);
    }
    let mut side = || {
        let mut any = || s.chance(60).then(|| pool[s.below(3)]);
        let (lasting, launch) = (any(), any());
        match (lasting, launch) {
            (None, None) => Held {
                lasting,
                launch: Some(pool[0]),
            },
            _ => Held { lasting, launch },
        }
    };
    (side(), side())
}

/// One channel. What the other side reads is exactly what was sent, in order, or the
/// channel closes: damaged, replayed and reordered bytes never become a message.
fn channel(s: &mut Src<'_>) {
    let bytes =
        |n: u8| -> [u8; 32] { std::array::from_fn(|i| n.wrapping_add((i as u8).wrapping_mul(7))) };
    let pool = [bytes(7), bytes(8), bytes(9)];
    let (c, v) = keys(s, &pool);
    // They meet with the lasting key when both have the same, else with the launch key.
    let by_lasting = c.lasting.is_some() && c.lasting == v.lasting;
    let by_launch = !by_lasting && c.launch.is_some() && c.launch == v.launch;
    let same_key = by_lasting || by_launch;
    fn of(k: &Option<[u8; 32]>) -> Option<&[u8]> {
        k.as_ref().map(|k| k.as_slice())
    }
    let mut client = RunnerClientChannel::with_keys(of(&c.lasting), of(&c.launch), &bytes(1))
        .expect("a key and entropy");
    let mut server = RunnerServerChannel::with_keys(of(&v.lasting), of(&v.launch), &bytes(2))
        .expect("a key and entropy");
    // The lasting key each side was told to keep, and whether it then said "authenticated".
    let mut kept: [Option<[u8; 32]>; 2] = [None, None];
    let mut let_in = [false, false];
    let mut now = 1_000u64;
    // Handshake, possibly damaged.
    let mut to_server = client.start().expect("the first hello");
    let mut broken = false;
    let harm = |s: &mut Src<'_>, bytes: &mut Vec<u8>| -> bool {
        if bytes.is_empty() || !s.chance(6) {
            return false;
        }
        let clean = bytes.clone();
        let i = usize::from(s.u16()) % bytes.len();
        match s.below(3) {
            0 => bytes[i] ^= 1 << (s.u8() & 7),
            1 => bytes.truncate(i),
            _ => bytes.insert(i, s.u8()),
        }
        // The whole message with something after it is not a damaged message.
        if bytes.starts_with(&clean) {
            bytes.truncate(clean.len());
            return false;
        }
        true
    };
    for _ in 0..3 {
        broken |= harm(s, &mut to_server);
        let mut to_client = Vec::new();
        for p in pieces(s, &to_server) {
            match server.receive(p, now) {
                Ok(events) => {
                    for e in events {
                        match e {
                            ServerEvent::Send(b) => to_client.extend(b),
                            ServerEvent::KeepKey(key) => {
                                assert!(!broken && by_launch, "a key for a stranger");
                                assert!(!let_in[0] && kept[0].is_none(), "the key comes first");
                                kept[0] = Some(*key.as_bytes());
                            }
                            ServerEvent::Authenticated => {
                                assert!(!broken && same_key, "a stranger was let in");
                                let_in[0] = true;
                            }
                            ServerEvent::Request { .. } => panic!("a request before any was made"),
                        }
                    }
                }
                Err(_) => {
                    assert!(broken || !same_key, "an honest handshake failed");
                    return;
                }
            }
        }
        broken |= harm(s, &mut to_client);
        to_server.clear();
        for p in pieces(s, &to_client) {
            match client.receive(p) {
                Ok(events) => {
                    for e in events {
                        match e {
                            ClientEvent::Send(b) => to_server.extend(b),
                            ClientEvent::KeepKey(key) => {
                                assert!(!broken && by_launch, "a key from a stranger");
                                assert!(
                                    !let_in[1] && kept[1].is_none() && to_server.is_empty(),
                                    "the key comes before the server is told"
                                );
                                kept[1] = Some(*key.as_bytes());
                            }
                            ClientEvent::Authenticated => {
                                assert!(!broken && same_key, "a stranger was believed");
                                let_in[1] = true;
                            }
                            ClientEvent::Reply { .. } => panic!("a reply nobody asked for"),
                        }
                    }
                }
                Err(_) => {
                    assert!(broken || !same_key, "an honest handshake failed");
                    return;
                }
            }
        }
        if to_server.is_empty() {
            break;
        }
    }
    if broken || !same_key {
        return;
    }
    assert!(
        client.is_open() && server.is_open(),
        "an honest handshake opens both sides"
    );
    // A launch key is good for one handshake: both sides leave it with the same new key, which
    // is none of those anybody held. A lasting key stays.
    assert_eq!(let_in, [true, true]);
    assert_eq!(kept[0], kept[1], "both sides keep the same key");
    assert_eq!(kept[0].is_some(), by_launch);
    assert!(kept[0].is_none_or(|k| !pool.contains(&k)));
    let mut old: Vec<Vec<u8>> = Vec::new();
    for _ in 0..4 {
        if s.done() {
            return;
        }
        now += u64::from(s.u8());
        let ask = request(s);
        let late = s.chance(10);
        let until = if late { now.saturating_sub(1) } else { now + 5 };
        let Ok((id, mut wire)) = client.request(&ask, until) else {
            // Only a request too large for the wire is refused, and nothing was sent.
            assert!(client.is_open() && !client.has_pending_request());
            continue;
        };
        let clean = wire.clone();
        let harmed = harm(s, &mut wire) && wire != clean;
        if s.chance(5) && !old.is_empty() {
            let k = s.below(old.len());
            wire = old[k].clone();
            assert!(
                server.receive(&wire, now).is_err(),
                "a replayed request was taken"
            );
            return;
        }
        let mut heard = None;
        for p in pieces(s, &wire) {
            match server.receive(p, now) {
                Ok(events) => {
                    for e in events {
                        match e {
                            ServerEvent::Request {
                                id: i,
                                not_after_ms,
                                request,
                            } => {
                                assert!(
                                    !harmed || wire.starts_with(&clean),
                                    "a damaged request was read"
                                );
                                assert!(!late, "an expired request was read");
                                assert_eq!((i, not_after_ms), (id, until));
                                assert_eq!(format!("{request:?}"), format!("{ask:?}"));
                                heard = Some(i);
                            }
                            other => panic!("{other:?} after the handshake"),
                        }
                    }
                }
                Err(_) => {
                    assert!(harmed || late, "an honest request was refused");
                    return;
                }
            }
        }
        old.push(clean);
        let Some(id) = heard else {
            assert!(harmed, "an honest request was not read");
            return;
        };
        let answer = reply(s, &ask);
        let mut wire = match server.reply(id, &answer) {
            Ok(w) => w,
            Err(e) => panic!("a finite answer was refused: {e:?}"),
        };
        let clean = wire.clone();
        let harmed = harm(s, &mut wire) && wire != clean;
        for p in pieces(s, &wire) {
            match client.receive(p) {
                Ok(events) => {
                    for e in events {
                        match e {
                            ClientEvent::Reply { id: i, reply } => {
                                assert!(
                                    !harmed || wire.starts_with(&clean),
                                    "a damaged reply was read"
                                );
                                assert_eq!(i, id);
                                same_reply(&answer, &reply);
                            }
                            other => panic!("{other:?} after the handshake"),
                        }
                    }
                }
                Err(_) => {
                    assert!(harmed, "an honest reply was refused");
                    return;
                }
            }
        }
        if harmed {
            return;
        }
    }
}

/// What was read is what was sent, or a tree that says it was cut.
fn same_reply(sent: &Reply, read: &Reply) {
    if let (Reply::Snapshot(a), Reply::Snapshot(b)) = (sent, read) {
        if b.tree_cut && !a.tree_cut {
            assert!(b.root.count() <= a.root.count());
            return;
        }
    }
    assert_eq!(
        format!("{read:?}"),
        format!("{sent:?}"),
        "another reply was read"
    );
}

/// Raw messages and channels.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    if s.u8() & 3 == 0 {
        messages(s.rest());
    } else {
        channel(&mut s);
    }
}
