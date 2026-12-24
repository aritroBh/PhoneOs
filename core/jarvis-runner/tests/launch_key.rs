//! Two keys: the one of a launch, which may be read later in a record of that launch and is good
//! for one handshake, and the lasting one that comes out of that handshake.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_runner::channel::{CLIENT_FINISH_LEN, CLIENT_HELLO_LEN};
use jarvis_runner::crypto::Psk;
use jarvis_runner::{
    ClientEvent, LockState, Reply, Request, RunnerClientChannel, RunnerError, RunnerServerChannel,
    ServerEvent,
};

const LAUNCH: [u8; 32] = [0x1a; 32];
const LAUNCH_2: [u8; 32] = [0x2a; 32];
const LASTING: [u8; 32] = [0x1b; 32];
const LASTING_2: [u8; 32] = [0x2b; 32];
const NOW: u64 = 1_000_000;

/// 32 bytes of test entropy, different per seed.
fn entropy(seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..32)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// The keys a side has: the lasting one, the one of a launch.
type Keys<'a> = (Option<&'a [u8; 32]>, Option<&'a [u8; 32]>);

fn slices<'a>(keys: Keys<'a>) -> (Option<&'a [u8]>, Option<&'a [u8]>) {
    (keys.0.map(|k| &k[..]), keys.1.map(|k| &k[..]))
}

fn client(keys: Keys, seed: u64) -> RunnerClientChannel {
    let (lasting, launch) = slices(keys);
    RunnerClientChannel::with_keys(lasting, launch, &entropy(seed)).unwrap()
}

fn server(keys: Keys, seed: u64) -> RunnerServerChannel {
    let (lasting, launch) = slices(keys);
    RunnerServerChannel::with_keys(lasting, launch, &entropy(seed)).unwrap()
}

fn sent_by_client(events: &[ClientEvent]) -> Vec<u8> {
    let sent = events.iter().filter_map(|e| match e {
        ClientEvent::Send(bytes) => Some(bytes.clone()),
        _ => None,
    });
    sent.flatten().collect()
}

fn sent_by_server(events: &[ServerEvent]) -> Vec<u8> {
    let sent = events.iter().filter_map(|e| match e {
        ServerEvent::Send(bytes) => Some(bytes.clone()),
        _ => None,
    });
    sent.flatten().collect()
}

/// A handshake that has to work. Returns the channels and the key each side is told to keep.
fn meet(
    client_keys: Keys,
    server_keys: Keys,
    seed: u64,
) -> (
    RunnerClientChannel,
    RunnerServerChannel,
    Option<Psk>,
    Option<Psk>,
) {
    let mut c = client(client_keys, seed);
    let mut s = server(server_keys, seed + 5_000);
    let hello = s.receive(&c.start().unwrap(), NOW).unwrap();
    let told = c.receive(&sent_by_server(&hello)).unwrap();
    let c_key = match told.as_slice() {
        // The key first: nothing leaves before it is kept.
        [ClientEvent::KeepKey(key), ClientEvent::Send(_), ClientEvent::Authenticated] => {
            Some(key.clone())
        }
        [ClientEvent::Send(_), ClientEvent::Authenticated] => None,
        other => panic!("{other:?}"),
    };
    let told = s.receive(&sent_by_client(&told), NOW).unwrap();
    let s_key = match told.as_slice() {
        [ServerEvent::KeepKey(key), ServerEvent::Authenticated] => Some(key.clone()),
        [ServerEvent::Authenticated] => None,
        other => panic!("{other:?}"),
    };
    (c, s, c_key, s_key)
}

/// One request and its answer.
fn ask(c: &mut RunnerClientChannel, s: &mut RunnerServerChannel) {
    let (id, bytes) = c.request(&Request::LockState, NOW).unwrap();
    s.receive(&bytes, NOW).unwrap();
    let reply = Reply::LockState(LockState::Unlocked);
    let answer = s.reply(id, &reply).unwrap();
    assert_eq!(
        c.receive(&answer).unwrap(),
        vec![ClientEvent::Reply { id, reply }]
    );
}

#[test]
fn both_sides_get_the_same_lasting_key_out_of_one_launch_key() {
    let launched: Keys = (None, Some(&LAUNCH));
    let (mut c, mut s, c_key, s_key) = meet(launched, launched, 1);
    ask(&mut c, &mut s);
    let lasting = *c_key.clone().unwrap().as_bytes();
    assert_eq!(c_key, s_key);
    assert_ne!(lasting, LAUNCH);

    // From here on it is a key like any other: nothing more to keep.
    let kept: Keys = (Some(&lasting), None);
    let (mut c, mut s, c_key, s_key) = meet(kept, kept, 2);
    ask(&mut c, &mut s);
    assert_eq!((c_key, s_key), (None, None));
}

/// The launch key alone does not give the lasting one: another handshake with it gives another.
#[test]
fn every_handshake_gives_another_lasting_key() {
    let launched: Keys = (None, Some(&LAUNCH));
    let (_, _, first, _) = meet(launched, launched, 1);
    let (_, _, second, _) = meet(launched, launched, 2);
    assert_ne!(first, second);
}

#[test]
fn a_lasting_key_that_still_fits_goes_first() {
    let both: Keys = (Some(&LASTING), Some(&LAUNCH));
    let (_, _, c_key, s_key) = meet(both, both, 1);
    assert_eq!((c_key, s_key), (None, None));
}

/// Every combination of what the two may hold. They meet when they have a key of one kind in
/// common, and only then; there is something to keep when that is the launch key alone.
#[test]
fn they_meet_when_they_share_a_key_of_one_kind() {
    let lasting = [None, Some(&LASTING), Some(&LASTING_2)];
    let launch = [None, Some(&LAUNCH), Some(&LAUNCH_2)];
    let all: Vec<Keys> = lasting
        .iter()
        .flat_map(|a| launch.iter().map(|b| (*a, *b)))
        .filter(|keys| *keys != (None, None))
        .collect();
    let mut met = 0;
    for (i, &c) in all.iter().enumerate() {
        for (j, &s) in all.iter().enumerate() {
            let seed = (i * 100 + j) as u64;
            let same_lasting = c.0.is_some() && c.0 == s.0;
            let same_launch = c.1.is_some() && c.1 == s.1;
            if same_lasting || same_launch {
                let (_, _, c_key, s_key) = meet(c, s, seed);
                assert_eq!(c_key, s_key, "{c:?} {s:?}");
                assert_eq!(c_key.is_some(), !same_lasting, "{c:?} {s:?}");
                met += 1;
            } else {
                refused(c, s, seed);
            }
        }
    }
    // Each of the four keys is in three of the eight, so in nine pairs; four pairs share two.
    assert_eq!((all.len(), met), (8, 4 * 9 - 4));
}

/// The two do not come together: the client does not believe the server, and a client that goes
/// on all the same gets nowhere.
fn refused(client_keys: Keys, server_keys: Keys, seed: u64) {
    let mut c = client(client_keys, seed);
    let mut s = server(server_keys, seed + 5_000);
    let hello = s.receive(&c.start().unwrap(), NOW).unwrap();
    assert_eq!(
        c.receive(&sent_by_server(&hello)),
        Err(RunnerError::Auth),
        "{client_keys:?} {server_keys:?}"
    );
    let mut finish = vec![0, 0, 0, u8::try_from(CLIENT_FINISH_LEN).unwrap(), 0x03];
    finish.extend_from_slice(&[0x5a; 32]);
    assert_eq!(s.receive(&finish, NOW), Err(RunnerError::Auth));
}

/// Whoever reads the launch key in a record has the bytes, and can try them as either kind.
#[test]
fn a_key_does_not_count_as_the_other_kind() {
    refused((Some(&LAUNCH), None), (None, Some(&LAUNCH)), 1);
    refused((None, Some(&LAUNCH)), (Some(&LAUNCH), None), 2);
}

/// After the one handshake: the record opens nothing at the runner and fools nobody in Jarvis.
#[test]
fn a_launch_key_that_was_used_is_worth_nothing() {
    let launched: Keys = (None, Some(&LAUNCH));
    let (_, _, key, _) = meet(launched, launched, 1);
    let lasting = *key.unwrap().as_bytes();
    let kept: Keys = (Some(&lasting), None);
    for thief in [
        launched,
        (Some(&LAUNCH), None),
        (Some(&LAUNCH), Some(&LAUNCH)),
    ] {
        refused(thief, kept, 2);
        refused(kept, thief, 3);
    }
    // Jarvis is started again with another launch key: the old one is still worth nothing.
    let waiting: Keys = (Some(&lasting), Some(&LAUNCH_2));
    refused(launched, waiting, 4);
    refused(waiting, launched, 5);
}

/// A changed byte anywhere in the three handshake frames, the names included, is noticed before
/// either side keeps a key.
#[test]
fn a_changed_handshake_gives_nobody_a_key() {
    let launched: Keys = (Some(&LASTING), Some(&LAUNCH));
    let other: Keys = (Some(&LASTING_2), Some(&LAUNCH));
    let hello = client(launched, 1).start().unwrap();
    for i in 4..4 + CLIENT_HELLO_LEN {
        let mut c = client(launched, 1);
        c.start().unwrap();
        let mut changed = hello.clone();
        changed[i] ^= 1;
        if let Ok(events) = server(other, 2).receive(&changed, NOW) {
            assert_eq!(
                c.receive(&sent_by_server(&events)),
                Err(RunnerError::Auth),
                "byte {i} of the client's hello"
            );
        }
    }
    let answer = sent_by_server(&server(other, 2).receive(&hello, NOW).unwrap());
    for i in 4..answer.len() {
        let mut c = client(launched, 1);
        c.start().unwrap();
        let mut changed = answer.clone();
        changed[i] ^= 1;
        assert!(c.receive(&changed).is_err(), "byte {i} of the answer");
    }
    let mut c = client(launched, 1);
    c.start().unwrap();
    let finish = sent_by_client(&c.receive(&answer).unwrap());
    for i in 4..finish.len() {
        let mut s = server(other, 2);
        s.receive(&hello, NOW).unwrap();
        let mut changed = finish.clone();
        changed[i] ^= 1;
        assert!(s.receive(&changed, NOW).is_err(), "byte {i} of the finish");
    }
}

/// A stranger that says "launch key" for both names, or swaps them, does not choose for Jarvis.
#[test]
fn names_that_were_moved_choose_nothing() {
    let both: Keys = (Some(&LASTING), Some(&LAUNCH));
    let mut c = client(both, 1);
    let hello = c.start().unwrap();
    let names = 4 + CLIENT_HELLO_LEN - 32;
    let mut swapped = hello.clone();
    swapped[names..].rotate_left(16);
    assert_ne!(swapped, hello);
    let answer = server(both, 2).receive(&swapped, NOW).unwrap();
    assert_eq!(c.receive(&sent_by_server(&answer)), Err(RunnerError::Auth));
}

/// The names in two hellos of one client have nothing in common, and the hello does not say
/// which keys are there.
#[test]
fn names_are_new_in_every_hello() {
    let mut seen = std::collections::HashSet::new();
    let some: [Keys; 3] = [
        (Some(&LASTING), None),
        (None, Some(&LAUNCH)),
        (Some(&LASTING), Some(&LAUNCH)),
    ];
    for (i, keys) in some.into_iter().enumerate() {
        for seed in 0..4 {
            let hello = client(keys, seed + 10 * i as u64).start().unwrap();
            for name in hello[4 + CLIENT_HELLO_LEN - 32..].chunks(16) {
                assert!(name.iter().any(|b| *b != 0));
                assert!(seen.insert(name.to_vec()), "a name came twice");
            }
        }
    }
    assert_eq!(seen.len(), 24);
}

#[test]
fn a_side_without_a_key_or_with_a_short_one_does_not_start() {
    let e = entropy(1);
    assert_eq!(
        RunnerClientChannel::with_keys(None, None, &e).unwrap_err(),
        RunnerError::Key
    );
    assert_eq!(
        RunnerServerChannel::with_keys(None, None, &e).unwrap_err(),
        RunnerError::Key
    );
    for (lasting, launch) in [
        (Some(&LASTING[..31]), None),
        (None, Some(&LAUNCH[..31])),
        (Some(&LASTING[..]), Some(&LAUNCH[..0])),
        (Some(&LASTING[..0]), Some(&LAUNCH[..])),
    ] {
        assert_eq!(
            RunnerClientChannel::with_keys(lasting, launch, &e).unwrap_err(),
            RunnerError::Key
        );
        assert_eq!(
            RunnerServerChannel::with_keys(lasting, launch, &e).unwrap_err(),
            RunnerError::Key
        );
    }
}

#[test]
fn the_new_key_is_not_printed() {
    let key = Psk::new(&[0xAB; 32]).unwrap();
    let printed = format!(
        "{:?} {:?} {key:?}",
        ClientEvent::KeepKey(key.clone()),
        ServerEvent::KeepKey(key.clone())
    );
    assert!(
        !printed.contains("171") && !printed.to_lowercase().contains("ab, "),
        "{printed}"
    );
    assert_eq!(key, Psk::new(&[0xAB; 32]).unwrap());
    let mut last = [0xAB; 32];
    last[31] ^= 1;
    assert_ne!(key, Psk::new(&last).unwrap());
}
