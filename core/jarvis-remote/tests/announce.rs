//! The mark in the phone's Bonjour announcement (review of 2026-12-24, REM-1): a paired
//! device recognises its phone by it whatever its address, port and name are now, and a
//! stranger on the network learns nothing from it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::BTreeSet;

use common::*;
use jarvis_remote::announce::{MARK_SALT_LEN, MARK_TAG_LEN};
use jarvis_remote::codec::from_hex;
use jarvis_remote::viewer::{base64_decode, base64_encode};
use jarvis_remote::{
    ClientCredentials, DeviceId, EntropyError, HubError, LocalEvent, RemoteHub, Secret32,
    MAX_DEVICES,
};

/// The salt and the tags of a mark, as anyone on the network can read them.
fn read(mark: &str) -> (Vec<u8>, Vec<Vec<u8>>) {
    let bytes = base64_decode(mark).unwrap();
    assert_eq!(bytes[0], 1);
    let (salt, tags) = bytes[1..].split_at(MARK_SALT_LEN);
    (
        salt.to_vec(),
        tags.chunks(MARK_TAG_LEN).map(<[u8]>::to_vec).collect(),
    )
}

#[test]
fn every_paired_device_recognises_its_phone_and_no_other() {
    let mut rig = Rig::new();
    let (_a, mac) = rig.pair("Mac");
    let (_b, ipad) = rig.pair("iPad");
    let (_c, waiting) = rig.pair_pending("New");
    let mark = rig.hub.announcement(&entropy(900)).unwrap();
    for creds in [&mac, &ipad, &waiting] {
        assert!(creds.recognises(&mark));
    }
    // Another phone, with devices of its own (the rig's entropy is a counter: moved on, so
    // that this phone does not draw the keys of the first).
    let mut other = Rig::new();
    for _ in 0..50 {
        other.seed();
    }
    other.pair("Mac");
    let theirs = other.hub.announcement(&entropy(900)).unwrap();
    for creds in [&mac, &ipad, &waiting] {
        assert!(!creds.recognises(&theirs));
    }
    // After Jarvis was closed and opened again the same devices still find it.
    let json = rig.hub.to_json();
    let relaunched = RemoteHub::from_json("Renamed Phone", &json).unwrap();
    let mark = relaunched.announcement(&entropy(901)).unwrap();
    assert!(mac.recognises(&mark) && ipad.recognises(&mark));
}

#[test]
fn a_removed_device_does_not_recognise_the_next_mark() {
    let mut rig = Rig::new();
    let (_a, mac) = rig.pair("Mac");
    let (_b, ipad) = rig.pair("iPad");
    rig.local(LocalEvent::DeviceRevoked {
        device_id: mac.device_id,
    });
    let mark = rig.hub.announcement(&entropy(902)).unwrap();
    assert!(!mac.recognises(&mark));
    assert!(ipad.recognises(&mark));
}

/// What anyone on the Wi-Fi can read is the same shape whatever is paired, shares nothing
/// with the mark before it, and repeats nothing.
#[test]
fn a_mark_shows_neither_how_many_devices_are_paired_nor_that_it_is_the_same_phone() {
    let mut rig = Rig::new();
    let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();
    for paired in 0..=MAX_DEVICES {
        for round in 0..3u64 {
            let mark = rig
                .hub
                .announcement(&entropy(1_000 + 10 * paired as u64 + round))
                .unwrap();
            let (salt, tags) = read(&mark);
            assert_eq!(tags.len(), MAX_DEVICES, "{paired} paired devices show");
            assert!(tags.is_sorted(), "the order says which places are taken");
            assert!(seen.insert(salt), "a salt was used twice");
            for tag in tags {
                assert!(seen.insert(tag), "a tag of an earlier mark is there again");
            }
        }
        if paired < MAX_DEVICES {
            rig.pair(&format!("Device {paired}"));
        }
    }
    assert_eq!(rig.hub.devices().len(), MAX_DEVICES);
}

#[test]
fn anything_that_is_not_a_mark_is_not_recognised() {
    let mut rig = Rig::new();
    let (_a, mac) = rig.pair("Mac");
    let mark = rig.hub.announcement(&entropy(903)).unwrap();
    let mut newer = base64_decode(&mark).unwrap();
    newer[0] = 2;
    let long = format!("{}{}", mark, "AAAA");
    for text in [
        "",
        "iPhone",
        "=",
        "\u{1F4F1}",
        &mark[4..],
        &mark[..mark.len() - 4],
        &long,
        &base64_encode(&newer),
    ] {
        assert!(!mac.recognises(text), "{text:?}");
    }
}

#[test]
fn weak_entropy_makes_no_mark() {
    let hub = RemoteHub::new("Phone");
    assert_eq!(
        hub.announcement(&[0; 32]),
        Err(HubError::Entropy(EntropyError::NotRandom))
    );
    assert_eq!(
        hub.announcement(&entropy(1)[..31]),
        Err(HubError::Entropy(EntropyError::TooShort))
    );
}

/// The device key of `kat.rs` and this mark, checked against an independent implementation
/// (Python, `hmac` and `hashlib`) written from the description in `announce.rs`. If this
/// fails, devices paired before the change no longer find their phone.
#[test]
fn a_mark_is_recognised_by_a_device_paired_long_ago() {
    let key: [u8; 32] =
        from_hex("be86b968a9e5a1edc745734dc880e6798aa119d887a04d85c607a8accd84bab4").unwrap()[..]
            .try_into()
            .unwrap();
    let old = ClientCredentials {
        device_id: DeviceId([1; 16]),
        device_key: Secret32::from_bytes(key),
    };
    let mark = include_str!("fixtures/announcement_v1.txt").trim();
    assert!(old.recognises(mark));
}
