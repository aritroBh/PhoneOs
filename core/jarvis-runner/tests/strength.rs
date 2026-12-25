//! Lines of the runner's channel that no test noticed when they were broken
//! (docs/TEST-STRENGTH.md): what a control is after the trip from the runner to the core,
//! and what the limits do exactly at their edge.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_proto::{
    Key, Orientation, Rect, Role, RunnerCommand, RunnerFailure, RunnerResult, Size, UiNode,
};
use jarvis_runner::channel::DATA_OVERHEAD;
use jarvis_runner::crypto::{check_entropy, ClientHello, KeyKind, Psk, SessionKeys, DIR_C2S};
use jarvis_runner::message::{decode_reply, decode_request, encode_reply, encode_request};
use jarvis_runner::{
    ClientEvent, LockState, Reply, Request, RunnerClientChannel, RunnerError, RunnerServerChannel,
    Screenshot, ServerEvent, Snapshot, MAX_CLIENT_FRAME, MAX_NOTES, MAX_SCREENSHOT_BYTES,
    MAX_SERVER_FRAME,
};

const KEY: [u8; 32] = [0x5a; 32];
const NOW: u64 = 1_000_000;
const LATER: u64 = NOW + 60_000;

/// 32 different bytes, others per `seed`.
fn entropy(seed: u8) -> Vec<u8> {
    (0..32u8)
        .map(|i| i.wrapping_mul(7).wrapping_add(seed))
        .collect()
}

fn connect() -> (RunnerClientChannel, RunnerServerChannel) {
    let mut core = RunnerClientChannel::new(&KEY, &entropy(1)).unwrap();
    let mut runner = RunnerServerChannel::new(&KEY, &entropy(2)).unwrap();
    let hello = core.start().unwrap();
    let events = runner.receive(&hello, NOW).unwrap();
    let [ServerEvent::Send(answer)] = &events[..] else {
        panic!("{events:?}")
    };
    for e in core.receive(answer).unwrap() {
        if let ClientEvent::Send(finish) = e {
            runner.receive(&finish, NOW).unwrap();
        }
    }
    assert!(core.is_open() && runner.is_open());
    (core, runner)
}

fn screen(role: Role, orientation: Orientation) -> Snapshot {
    let control = UiNode {
        role,
        label: Some("Password".into()),
        frame: Rect::new(20.0, 200.0, 400.0, 44.0),
        ..UiNode::default()
    };
    Snapshot {
        tree_cut: false,
        root: UiNode {
            role: Role::Application,
            children: vec![control],
            ..UiNode::default()
        },
        app_bundle_id: "com.example.bank".into(),
        app_name: Some("Bank".into()),
        screen_size: Size::new(440.0, 956.0),
        keyboard_visible: false,
        orientation,
        device_locked: false,
        lock_state: LockState::Unlocked,
        notes: vec![],
        screenshot: None,
    }
}

/// The gate decides by what a control is. Every kind of control the runner sees arrives as
/// that kind: a password field never as a plain one, a switch never as a text.
#[test]
fn every_kind_of_control_arrives_as_what_it_is() {
    let roles = [
        Role::Button,
        Role::Link,
        Role::TextField,
        Role::SecureTextField,
        Role::TextView,
        Role::SearchField,
        Role::StaticText,
        Role::Image,
        Role::Cell,
        Role::Switch,
        Role::Slider,
        Role::Picker,
        Role::Tab,
        Role::NavigationBar,
        Role::TabBar,
        Role::Toolbar,
        Role::Alert,
        Role::Sheet,
        Role::Keyboard,
        Role::Key,
        Role::ScrollView,
        Role::Table,
        Role::CollectionView,
        Role::WebView,
        Role::Window,
        Role::Application,
        Role::Other("Stepper".into()),
    ];
    for role in roles {
        let sent = Reply::Snapshot(Box::new(screen(role.clone(), Orientation::Portrait)));
        let (_, got) = decode_reply(&encode_reply(1, &sent).unwrap()).unwrap();
        assert_eq!(got, sent, "{role:?}");
    }
}

/// How the phone is held, and the key to press, arrive unchanged too.
#[test]
fn every_orientation_and_every_key_arrives_unchanged() {
    for orientation in [
        Orientation::Portrait,
        Orientation::PortraitUpsideDown,
        Orientation::LandscapeLeft,
        Orientation::LandscapeRight,
    ] {
        let sent = Reply::Snapshot(Box::new(screen(Role::Button, orientation)));
        let (_, got) = decode_reply(&encode_reply(1, &sent).unwrap()).unwrap();
        assert_eq!(got, sent);
    }
    for key in [
        Key::Return,
        Key::Delete,
        Key::Tab,
        Key::Space,
        Key::Escape,
        Key::Home,
    ] {
        let sent = Request::Perform {
            command: RunnerCommand::PressKey { key, expect: None },
        };
        let bytes = encode_request(1, LATER, &sent).unwrap();
        assert_eq!(decode_request(&bytes).unwrap(), (1, LATER, sent));
    }
}

fn type_text(chars: usize) -> Request {
    Request::Perform {
        command: RunnerCommand::TypeText {
            text: "x".repeat(chars),
            expect: None,
        },
    }
}

/// The longest text that fits a frame is typed; one character more is refused before
/// anything is sent, and the channel goes on.
#[test]
fn the_longest_text_that_fits_is_sent_and_one_character_more_is_not() {
    let (mut core, mut runner) = connect();
    let empty = encode_request(1, LATER, &type_text(0)).unwrap().len();
    let fits = MAX_CLIENT_FRAME - DATA_OVERHEAD - empty;
    assert!(matches!(
        core.request(&type_text(fits + 1), LATER),
        Err(RunnerError::TooLarge(_))
    ));
    assert!(core.is_open() && !core.has_pending_request());

    let (id, bytes) = core.request(&type_text(fits), LATER).unwrap();
    assert!(core.has_pending_request());
    let events = runner.receive(&bytes, NOW).unwrap();
    assert!(
        matches!(&events[..], [ServerEvent::Request { request, .. }] if *request == type_text(fits))
    );
    assert!(runner.has_pending_request());
    let done = Reply::Performed(RunnerResult::ok());
    let events = core.receive(&runner.reply(id, &done).unwrap()).unwrap();
    assert_eq!(events, vec![ClientEvent::Reply { id, reply: done }]);
    assert!(!core.has_pending_request() && !runner.has_pending_request());
}

/// A reply that would not fit a frame (here an endless error text) becomes a short error:
/// the core hears an answer, and the channel stays open for the next look.
#[test]
fn a_reply_too_long_for_a_frame_is_answered_with_a_short_error() {
    let (mut core, mut runner) = connect();
    let (id, bytes) = core.request(&type_text(3), LATER).unwrap();
    runner.receive(&bytes, NOW).unwrap();
    let endless = Reply::Performed(RunnerResult {
        ok: false,
        error: Some("e".repeat(MAX_SERVER_FRAME)),
        failure: Some(RunnerFailure::Other),
    });
    let events = core.receive(&runner.reply(id, &endless).unwrap()).unwrap();
    let [ClientEvent::Reply {
        reply: Reply::Error { message },
        ..
    }] = &events[..]
    else {
        panic!("not an error reply")
    };
    assert!(message.len() < 200, "{message}");
    assert!(core.is_open() && core.request(&type_text(3), LATER).is_ok());
}

/// A screen too large for one frame: what arrives is marked as incomplete, and it is as much
/// as fits. The tree gives way to a picture, to notes and to a long name, never the other
/// way round, and nothing is left out for room that is there.
#[test]
fn as_much_of_a_large_screen_arrives_as_fits() {
    let long = || "x".repeat(1_000);
    let texts = (Role::StaticText, Some(long()));
    let own_kinds = (Role::Other(long()), None);
    for (what, (role, label), notes, name) in [
        ("texts", texts.clone(), 0, 10),
        ("controls of the app's own kinds", own_kinds, 0, 10),
        ("many long notes", texts.clone(), MAX_NOTES, 10),
        ("an endless name", texts, 0, 10_000),
    ] {
        let mut sent = screen(Role::Button, Orientation::Portrait);
        let row = UiNode {
            role,
            label,
            ..UiNode::default()
        };
        sent.root.children = vec![row; 2_000];
        sent.notes = vec![long(); notes];
        sent.app_name = Some("n".repeat(name));
        sent.screenshot = Some(Screenshot {
            mime_type: "image/jpeg".into(),
            data: vec![7; MAX_SCREENSHOT_BYTES],
            pixel_width: 1_320,
            pixel_height: 2_868,
            scale: Some(3.0),
        });
        let bytes = encode_reply(1, &Reply::Snapshot(Box::new(sent.clone()))).unwrap();
        let (1, Reply::Snapshot(got)) = decode_reply(&bytes).unwrap() else {
            panic!("{what}: another reply")
        };
        assert!(got.tree_cut, "{what}");
        assert_eq!((&got.notes, &got.app_name), (&sent.notes, &sent.app_name));
        assert!(got.screenshot == sent.screenshot, "{what}");
        // The 4 KiB kept free, and less than one more row.
        let free = MAX_SERVER_FRAME - bytes.len();
        assert!((DATA_OVERHEAD..6 * 1_024).contains(&free), "{what}: {free}");
    }
}

/// Once the channel has failed the runner answers nothing any more, and says why.
#[test]
fn a_closed_runner_channel_answers_nothing() {
    let (mut core, mut runner) = connect();
    let (id, bytes) = core.request(&type_text(3), LATER).unwrap();
    runner.receive(&bytes, NOW).unwrap();
    assert!(runner.receive(&[0, 0, 0, 1, 0xff], NOW).is_err());
    assert_eq!(
        runner.reply(id, &Reply::Performed(RunnerResult::ok())),
        Err(RunnerError::Closed)
    );
}

/// Entropy needs 16 different byte values: 16 are enough, 15 are refused.
#[test]
fn entropy_is_refused_below_sixteen_different_bytes() {
    let with = |distinct: u8| -> Vec<u8> { (0..32u8).map(|i| i % distinct).collect() };
    assert!(check_entropy(&with(16)).is_ok());
    assert_eq!(check_entropy(&with(15)), Err(RunnerError::Entropy));
}

/// An authentic frame that carries nothing opens to nothing; one byte less than a tag is
/// refused.
#[test]
fn a_frame_shorter_than_its_tag_is_refused() {
    let psk = Psk::new(&KEY).unwrap();
    let hello = ClientHello {
        nonce: [1; 32],
        lasting: [3; 16],
        launch: [4; 16],
    };
    let keys = SessionKeys::derive(KeyKind::Lasting, &psk, &hello, &[2; 32]).unwrap();
    let sealed = keys.seal(DIR_C2S, 0, b"").unwrap();
    assert_eq!(keys.open(DIR_C2S, 0, &sealed), Ok(vec![]));
    assert_eq!(
        keys.open(DIR_C2S, 0, &sealed[..sealed.len() - 1]),
        Err(RunnerError::Auth)
    );
}
