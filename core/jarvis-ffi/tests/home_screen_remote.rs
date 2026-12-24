//! What a paired device gets of the phone's Home Screen, from the driver's event to its own
//! copy, on real iOS 26 trees (review of 2026-12-24, VIEW-2 and VIEW-3): neither the Live
//! view nor the screen text holds words the model is not shown.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "../../jarvis-observe/tests/common/ios.rs"]
mod ios;

use jarvis_core_ffi as f;
use jarvis_proto as p;
use jarvis_remote as r;

/// What `ios` prints a compact screen with (unused here).
fn compact_text(c: &p::CompactScreen) -> String {
    format!("{c:?}")
}

macro_rules! capture {
    ($name:literal) => {
        include_str!(concat!(
            "../../jarvis-agent/tests/fixtures/ios26_probes3/",
            $name,
            ".txt"
        ))
    };
}

/// The capture with the calendar widget's words replaced by an appointment.
fn screen(text: &str, appointment: &str) -> p::Screen {
    let typed = text.split("\n== raw XCUITest snapshot").next().unwrap();
    assert!(appointment.is_empty() || typed.contains("No Events Today"));
    ios::parse_screen(&typed.replace("No Events Today", appointment)).unwrap()
}

const APPOINTMENT: &str = "Oncology, Dr. Meyer 15:00";

/// The text a device with "See what Jarvis sees" is sent with a progress on `screen`.
fn text_for_a_device(screen: p::Screen) -> String {
    let event = f::LocalEvent::Progress {
        progress: p::Progress::default().into(),
        screen: Some(screen.into()),
    };
    match r::LocalEvent::try_from(event).unwrap() {
        r::LocalEvent::Progress { screen_text, .. } => screen_text.unwrap(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_screen_text_for_a_device_leaves_out_what_widgets_show_and_their_names() {
    let home = screen(capture!("p15-springboard-02-home-runner-tree"), APPOINTMENT);
    let text = text_for_a_device(home);
    assert!(text.contains("Settings"), "{text}");
    for hidden in ["Meyer", "Oncology", "Widget", "NOVEMBER"] {
        assert!(!text.contains(hidden), "{hidden}: {text}");
    }
    // The model cannot read these at all.
    for unread in [
        capture!("p15-springboard-06-app-library-runner-tree"),
        capture!("p15-springboard-08-folder-runner-tree"),
        capture!("p15-springboard-10-jiggle-runner-tree"),
    ] {
        assert_eq!(text_for_a_device(screen(unread, "")), "");
    }
}
