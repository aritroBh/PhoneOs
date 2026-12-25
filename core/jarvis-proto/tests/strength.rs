//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md): what a screen says
//! about itself survives being written down, and a very deep tree does not end the program.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_proto::fixtures::{node, rect, settings_screen, text};
use jarvis_proto::{
    drop_iteratively, CompactScreen, CoverKind, CoveredControl, NamedBy, Rect, Role, Screen,
    ScreenCues, Size, ToolResult, UiNode,
};

/// Every hint about a screen, one at a time: a screen that carries it is written down with
/// it. Left out, the reader would take a screen Jarvis could not read whole for a whole one.
#[test]
fn every_hint_about_a_screen_is_written_down() {
    type Hint = fn(&mut ScreenCues);
    let hints: [(&str, Hint); 10] = [
        ("more above", |c| c.more_above = true),
        ("more below", |c| c.more_below = true),
        ("a page", |c| c.page = Some((1, 2))),
        ("Return's label", |c| c.return_key = Some("send".into())),
        ("Return's kind", |c| c.return_key_type = Some("send".into())),
        ("an unknown Return", |c| c.return_key_unknown = true),
        ("a covered control", |c| {
            c.covered = vec![CoveredControl {
                index: 1,
                by: CoverKind::Keyboard,
            }];
        }),
        ("an unplaced row", |c| c.unplaced = vec![3]),
        ("rows that read the same", |c| {
            c.named_by = vec![NamedBy { index: 3, by: 2 }];
        }),
        ("a tree cut short", |c| c.truncated = true),
    ];
    let screen = CompactScreen {
        app_bundle_id: "com.example.shop".into(),
        app_name: None,
        size: Size::new(393.0, 852.0),
        keyboard_visible: false,
        elements: Vec::new(),
        cues: ScreenCues::default(),
    };
    assert!(screen.cues.is_empty());
    let json = |s: &CompactScreen| serde_json::to_string(s).unwrap();
    assert!(!json(&screen).contains("cues"));
    for (what, hint) in hints {
        let mut s = screen.clone();
        hint(&mut s.cues);
        assert!(!s.cues.is_empty(), "{what}");
        let read: CompactScreen = serde_json::from_str(&json(&s)).unwrap();
        assert_eq!(read, s, "{what}");
    }
}

/// The shell cut a tree that was too large, and says so in what it hands over.
#[test]
fn a_cut_tree_is_written_down_as_cut() {
    let whole = settings_screen();
    let cut = Screen {
        tree_cut: true,
        ..whole.clone()
    };
    for screen in [whole, cut] {
        let json = serde_json::to_string(&screen).unwrap();
        assert_eq!(json.contains("tree_cut"), screen.tree_cut);
        assert_eq!(serde_json::from_str::<Screen>(&json).unwrap(), screen);
    }
}

/// A frame without a width shares nothing with the screen it stands on.
#[test]
fn an_empty_frame_overlaps_nothing() {
    let screen = Rect::new(0.0, 0.0, 393.0, 852.0);
    let button = Rect::new(16.0, 100.0, 200.0, 44.0);
    assert_eq!(screen.intersection(&button), Some(button));
    for empty in [
        Rect::new(16.0, 100.0, 0.0, 44.0),
        Rect::new(16.0, 100.0, -20.0, -44.0),
        Rect::new(16.0, 100.0, f64::NAN, 44.0),
    ] {
        assert_eq!(screen.intersection(&empty), None, "{empty:?}");
        assert_eq!(empty.intersection(&screen), None, "{empty:?}");
    }
}

/// Children are added behind the ones that are there.
#[test]
fn a_child_is_added_to_its_parent() {
    let frame = rect(0.0, 0.0, 100.0, 100.0);
    let list = UiNode::new(Role::Cell, frame)
        .push_child(text("Milk", frame))
        .push_child(node(Role::Button, "Add", frame));
    let labels: Vec<_> = list.children.iter().map(|c| c.label.as_deref()).collect();
    assert_eq!(
        (list.role, labels),
        (Role::Cell, vec![Some("Milk"), Some("Add")])
    );
}

/// A tree a hundred thousand levels deep is given back without a call for each level, which
/// would end the program (the stack of a thread has two megabytes).
#[test]
fn a_very_deep_tree_is_given_back() {
    let frame = rect(0.0, 0.0, 10.0, 10.0);
    let mut tree = UiNode::new(Role::Cell, frame);
    for _ in 0..100_000 {
        tree = UiNode::new(Role::Cell, frame).with_children(vec![tree]);
    }
    drop_iteratively(vec![tree]);
}

/// A tool that did not answer in time may have run: that is written down with its result, or
/// the call would be made a second time. An ordinary result does not mention it.
#[test]
fn a_tool_without_an_answer_is_written_down_as_such() {
    let result = |unanswered: bool| ToolResult {
        ok: false,
        error: Some("no answer".into()),
        unanswered,
        ..ToolResult::default()
    };
    for unanswered in [false, true] {
        let json = serde_json::to_string(&result(unanswered)).unwrap();
        assert_eq!(json.contains("unanswered"), unanswered, "{json}");
        let read: ToolResult = serde_json::from_str(&json).unwrap();
        assert_eq!(read, result(unanswered));
    }
}
