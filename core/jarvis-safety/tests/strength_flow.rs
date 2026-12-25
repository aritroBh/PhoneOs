//! Lines of Rule T's reading of a screen that no test noticed when they were broken
//! (docs/TEST-STRENGTH.md): which places a screen shows, into which of them an action goes,
//! what of a widget reaches the model, and which controls hand content on.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod strength;

use jarvis_proto::{
    Action, Direction, Policy, Rect, RiskCategory, Role, Size, ToolSpec, UiNode,
    SPRINGBOARD_BUNDLE_ID,
};
use jarvis_safety::{
    copy_control, evaluate_with, flow_checked, handoff_control, home_menu_row, home_screen_mode,
    home_view, insert_control, inside_text_input, observed_context, observed_places,
    share_sheet_control, spotlight_app_icon, tool_place, url_destination, Decision, FlowContext,
    HomeScreenMode, PickerKind, ScreenPlaces, ScreenSource,
};
use strength::{node, other, page, window, Page, FULL};

const APP: &str = "com.example.app";
const SAFARI: &str = "com.apple.mobilesafari";
const SPOTLIGHT: &str = "com.apple.Spotlight";

fn places(p: &Page) -> ScreenPlaces {
    let view = (&p.webviews[..], &p.ends[..], &p.sources[..]);
    observed_places(&p.raw, &p.screen, ScreenSource::Typed, Some(view))
}

/// The same screen when only the raw tree is known, not how it was listed.
fn places_without_view(p: &Page) -> ScreenPlaces {
    observed_places(&p.raw, &p.screen, ScreenSource::Typed, None)
}

/// The places whose content a screen shows, in order.
fn assert_reads(shown: &ScreenPlaces, want: &[&FlowContext], what: &str) {
    let read = shown.read_places();
    assert_eq!(read.iter().collect::<Vec<_>>(), want, "{what}");
}

fn app(bundle: &str) -> FlowContext {
    FlowContext::App(bundle.into())
}

fn button(label: &str, f: [f64; 4]) -> UiNode {
    node(Role::Button, label, f, vec![])
}

fn text(label: &str, f: [f64; 4]) -> UiNode {
    node(Role::StaticText, label, f, vec![])
}

fn decide(policy: &Policy, p: &Page, action: &Action) -> Decision {
    let tree = p.tree();
    let source = ScreenSource::Typed;
    evaluate_with(policy, action, &p.screen, None, source, Some(&tree), &[])
}

fn asks(p: &Page, action: &Action) -> bool {
    matches!(decide(&Policy::default(), p, action), Decision::Confirm(_))
}

const ROW: [f64; 4] = [16.0, 200.0, 361.0, 44.0];
const LOW: [f64; 4] = [16.0, 300.0, 361.0, 44.0];
/// The right half of the screen, and the left one.
const RIGHT: [f64; 4] = [200.0, 0.0, 193.0, 852.0];
const LEFT: [f64; 4] = [0.0, 0.0, 200.0, 852.0];

// --- Which actions carry anything ------------------------------------------------------

/// Everything a model chooses goes somewhere, except what only the owner reads on the phone.
#[test]
fn only_words_for_the_owner_go_nowhere() {
    let tap = Action::Tap { element: 1 };
    let look = Action::Look;
    let wait = Action::Wait { ms: 100 };
    let home = Action::PressHome;
    let link = Action::OpenUrl {
        url: "https://example.com".into(),
    };
    for a in [tap, look, wait, home, link] {
        assert!(flow_checked(&a), "{}", a.name());
    }
    let ask = Action::AskUser {
        question: "Which?".into(),
    };
    let done = Action::Done {
        summary: "Done.".into(),
    };
    let fail = Action::Fail {
        reason: "No.".into(),
    };
    for a in [ask, done, fail] {
        assert!(!flow_checked(&a), "{}", a.name());
    }
}

/// The clipboard holds what was copied after "Copy" and "Cut", not after any other press.
#[test]
fn copy_and_cut_fill_the_clipboard_and_nothing_else_does() {
    for (label, copies) in [
        ("Copy Link", true),
        ("Cut", true),
        ("Continue", false),
        ("Make a Copy", false),
    ] {
        let p = Page::new(vec![window(vec![button(label, ROW)])]);
        assert_eq!(copy_control(&p.tap(label), &p.screen), copies, "{label}");
    }
}

// --- Which places a screen shows -------------------------------------------------------

/// An app with a web page in it, on the right half of the screen.
fn app_with_page(bundle: &str, beside: Vec<UiNode>) -> Page {
    let mut kids = beside;
    kids.push(node(
        Role::WebView,
        "",
        RIGHT,
        vec![button("Buy", [210.0, 200.0, 100.0, 44.0])],
    ));
    Page::of(bundle, vec![window(kids)])
}

/// The app's own words beside the page make the app a place Jarvis has read, whichever way
/// they are shown: a label, only a value, a field called "Address" (this app is no
/// browser), or a text without a frame.
#[test]
fn words_beside_a_page_are_the_apps_own() {
    let web = FlowContext::Embedded {
        app: APP.into(),
        within: None,
    };
    let alone = app_with_page(APP, vec![]);
    assert_reads(&places(&alone), &[&web], "the page alone");
    assert_reads(&places_without_view(&alone), &[&web], "the page alone");
    assert_eq!(places(&alone).embedded(), Some(&web));

    let field = node(Role::TextField, "Address", [0.0, 50.0, 190.0, 40.0], vec![]);
    let both = app_with_page(APP, vec![field]);
    let own = app(APP);
    assert_reads(&places(&both), &[&own, &web], "a field called Address");

    let only_a_value =
        UiNode::new(Role::StaticText, Rect::new(0.0, 50.0, 190.0, 40.0)).with_value("3 unread");
    let no_frame = text("3 unread", [0.0, 0.0, 0.0, 0.0]);
    for beside in [only_a_value, no_frame] {
        let p = app_with_page(APP, vec![beside]);
        assert_reads(&places_without_view(&p), &[&own, &web], "a word beside it");
    }
    let blank = UiNode::new(Role::StaticText, Rect::new(0.0, 50.0, 190.0, 40.0)).with_value(" ");
    let p = app_with_page(APP, vec![blank]);
    assert_reads(&places_without_view(&p), &[&web], "a blank value");

    // The tree was read and holds no page of its own (a mere wrapper): what the walk over
    // the raw tree found decides.
    let none = observed_places(
        &alone.raw,
        &alone.screen,
        ScreenSource::Typed,
        Some((&[], &alone.ends, &alone.sources)),
    );
    assert_reads(&none, &[&web], "a wrapper");
}

/// Safari's address field is the page's name, not something Jarvis read in Safari. Any
/// other word of the browser is.
#[test]
fn the_address_field_is_the_name_of_the_page() {
    let address = |f: [f64; 4]| {
        node(Role::TextField, "Address", f, vec![]).with_value("\u{200E}shop.example")
    };
    let site = FlowContext::Site {
        app: SAFARI.into(),
        host: "shop.example".into(),
    };
    let bar = [0.0, 60.0, 190.0, 40.0];
    let only_address = app_with_page(SAFARI, vec![address(bar)]);
    for places in [places(&only_address), places_without_view(&only_address)] {
        assert_reads(&places, &[&site], "only the address");
    }
    let with_tab = app_with_page(SAFARI, vec![address(bar), button("Your bank", LEFT)]);
    for places in [places(&with_tab), places_without_view(&with_tab)] {
        assert_reads(&places, &[&app(SAFARI), &site], "a tab's name too");
    }
}

/// With the keyboard up Safari shows the address as a small plain element. Another element
/// called "Address" somewhere else on the screen is not that one.
#[test]
fn only_the_small_address_itself_is_the_name_of_the_page() {
    let small = [100.0, 500.0, 50.0, 14.0];
    let minimized = node(other("Other"), "Address", small, vec![])
        .with_value("\u{200E}shop.example")
        .with_identifier("TabBarItemTitle");
    let p = app_with_page(SAFARI, vec![minimized]);
    let site = FlowContext::Site {
        app: SAFARI.into(),
        host: "shop.example".into(),
    };
    assert_reads(&places(&p), &[&site], "the small address");
    let at = p.find("Address").index as usize - 1;
    for (what, dx, dy, dw, dh) in [
        ("further right", 9.0, 0.0, 0.0, 0.0),
        ("lower", 0.0, 9.0, 0.0, 0.0),
        ("wider", 0.0, 0.0, 9.0, 0.0),
        ("higher", 0.0, 0.0, 0.0, 9.0),
    ] {
        let mut moved = app_with_page(
            SAFARI,
            vec![node(other("Other"), "Address", small, vec![])
                .with_value("\u{200E}shop.example")
                .with_identifier("TabBarItemTitle")],
        );
        let f = &mut moved.screen.elements[at].frame;
        *f = Rect::new(f.x + dx, f.y + dy, f.width + dw, f.height + dh);
        assert_reads(&places(&moved), &[&app(SAFARI), &site], what);
        // Named so by an app's own kind of element, at the same place.
        let mut renamed = app_with_page(
            SAFARI,
            vec![node(other("Other"), "Address", small, vec![])
                .with_value("\u{200E}shop.example")
                .with_identifier("TabBarItemTitle")],
        );
        renamed.screen.elements[at].role = other("Banner");
        assert_reads(&places(&renamed), &[&app(SAFARI), &site], "another kind");
    }
}

/// A screen read as the third-party runner's text is one place that covers all of itself:
/// its web page cannot be told from the app.
#[test]
fn a_screen_read_as_text_is_one_place_that_covers_all() {
    let p = app_with_page(APP, vec![text("Inbox", ROW)]);
    let places = observed_places(&p.raw, &p.screen, ScreenSource::RunnerText, None);
    let all = FlowContext::SiteUnreadable(APP.into());
    assert_reads(&places, &[&all], "runner text");
    assert_eq!(places.ambiguous(), [all]);
}

/// Where a point goes: into the page when it lies on it, else into the app. A point that is
/// no point, or a page whose place is not known, goes everywhere.
#[test]
fn a_point_goes_where_it_lies() {
    let p = app_with_page(APP, vec![text("Inbox", [0.0, 50.0, 190.0, 40.0])]);
    let web = FlowContext::Embedded {
        app: APP.into(),
        within: None,
    };
    let goes = |places: &ScreenPlaces, x: f64, y: f64| {
        places.destinations(&Action::TapPoint { x, y }, &p.screen, Some(&p.tree()))
    };
    let known = places(&p);
    assert_eq!(goes(&known, 0.25, 0.5), [app(APP)]);
    assert_eq!(goes(&known, 0.75, 0.5), [app(APP), web.clone()]);
    assert_eq!(goes(&known, f64::NAN, 0.5), [app(APP), web.clone()]);
    assert_eq!(goes(&known, 0.25, f64::INFINITY), [app(APP), web.clone()]);
    assert_eq!(goes(&places_without_view(&p), 0.25, 0.5), [app(APP), web]);
}

// --- System pickers and sheets ---------------------------------------------------------

/// The contact picker over an app is a place of its own. The same list in Contacts itself,
/// on the Home Screen, in the search, or in an app nobody can name is not a picker.
#[test]
fn a_picker_is_shown_over_an_app_and_not_over_its_owner() {
    let list = |id: &str| node(Role::ScrollView, "", FULL, vec![]).with_identifier(id);
    let shown = |bundle: &str, root: UiNode| {
        places(&Page::of(
            bundle,
            vec![window(vec![root, text("Anna", ROW)])],
        ))
        .picker()
    };
    let contacts = || node(other("Other"), "", FULL, vec![]).with_identifier("ContactsListView");
    let photos = || list("photosView_content_scroll_view");
    let files = || {
        node(Role::NavigationBar, "", ROW, vec![])
            .with_identifier("FullDocumentManagerViewControllerNavigationBar")
    };
    let mut keys = vec![];
    for (kind, make, owner) in [
        (
            PickerKind::Contacts,
            &contacts as &dyn Fn() -> UiNode,
            "com.apple.mobileaddressbook",
        ),
        (PickerKind::Photos, &photos, "com.apple.mobileslideshow"),
        (PickerKind::Files, &files, "com.apple.documentsapp"),
    ] {
        assert_eq!(shown(APP, make()), Some(kind));
        for bundle in [owner, SPRINGBOARD_BUNDLE_ID, SPOTLIGHT, ""] {
            assert_eq!(shown(bundle, make()), None, "{kind:?} in {bundle:?}");
        }
        keys.push(
            FlowContext::SystemPicker {
                app: APP.into(),
                kind,
            }
            .key(),
        );
    }
    assert_eq!(
        keys,
        [
            "picker:contacts com.example.app",
            "picker:photos com.example.app",
            "picker:files com.example.app"
        ]
    );
}

/// iOS draws a plain backdrop three screens wide and high behind a sheet, to within a
/// point. Anything else that big, or elsewhere, is no sheet.
#[test]
fn a_sheet_is_known_by_its_backdrop() {
    let (w, h) = (393.0, 852.0);
    let shown = |role: Role, f: [f64; 4]| {
        places(&Page::new(vec![window(vec![
            node(role, "", f, vec![]),
            text("Inbox", ROW),
        ])]))
        .shows_presentation()
    };
    let backdrop = [-w, -h, 3.0 * w, 3.0 * h];
    assert!(shown(other("Other"), backdrop));
    assert!(!shown(Role::ScrollView, backdrop));
    assert!(!shown(other("Other"), FULL));
    for i in 0..4 {
        for (off, sheet) in [(0.9, true), (-0.9, true), (2.0, false), (-2.0, false)] {
            let mut f = backdrop;
            f[i] += off;
            assert_eq!(shown(other("Other"), f), sheet, "{f:?}");
        }
    }
    // A screen without a size has no backdrop, a node without one is none.
    for size in [Size::new(0.0, 0.0), Size::new(0.0, h), Size::new(w, 0.0)] {
        let f = [
            -size.width,
            -size.height,
            3.0 * size.width,
            3.0 * size.height,
        ];
        let mut p = Page::new(vec![window(vec![node(other("Other"), "", f, vec![])])]);
        p.raw.size = size;
        assert!(!places(&p).shows_presentation(), "{size:?}");
    }
}

/// While a share sheet is up every press asks, also one that lands on nothing listed. When
/// only the list is known, its AirDrop row says where the sheet is.
#[test]
fn a_press_on_a_share_sheet_asks_whatever_it_lands_on() {
    let row = |label: &str, y: f64| button(label, [16.0, y, 361.0, 44.0]);
    let p = Page::new(vec![window(vec![
        row("Edit", 100.0),
        node(
            Role::Sheet,
            "",
            [0.0, 400.0, 393.0, 452.0],
            vec![row("AirDrop", 450.0), row("Copy", 500.0)],
        ),
        node(
            Role::Sheet,
            "",
            [0.0, 200.0, 393.0, 100.0],
            vec![row("Sort", 220.0)],
        ),
    ])]);
    let pressed = |action: &Action, tree: bool, share: Option<bool>| {
        let t = p.tree();
        share_sheet_control(action, &p.screen, tree.then_some(&t), share)
    };
    let nothing = Action::TapPoint { x: 0.5, y: 0.02 };
    for (action, up) in [(p.tap("Copy"), true), (nothing.clone(), true)] {
        assert_eq!(pressed(&action, true, Some(up)), up, "{}", action.name());
        assert!(!pressed(&action, true, Some(false)), "{}", action.name());
    }
    assert!(pressed(&p.tap("Copy"), true, None), "on the sheet");
    assert!(!pressed(&p.tap("Edit"), true, None), "beside it");
    assert!(!pressed(&p.tap("Sort"), true, None), "on another sheet");
    for label in ["Copy", "Edit", "Sort"] {
        assert!(pressed(&p.tap(label), false, None), "{label}: no tree");
    }
    assert!(pressed(&nothing, true, None));
    // A button whose place in the tree is not known may be on the sheet.
    let mut t = p.tree();
    t.sources = &[];
    assert!(share_sheet_control(
        &p.tap("Edit"),
        &p.screen,
        Some(&t),
        None
    ));
    let down = Action::Scroll {
        direction: Direction::Down,
        element: None,
    };
    assert!(!pressed(&down, true, Some(true)), "a scroll is no press");
}

/// A menu's item hands the selection on, whether iOS says so by the item's own kind or only
/// by the menu around it. The same button outside a menu is the app's.
#[test]
fn an_item_is_a_menus_by_the_menu_around_it() {
    let look_up = || button("Look Up", ROW);
    let menu = Page::new(vec![window(vec![node(
        other("Menu"),
        "",
        ROW,
        vec![look_up()],
    )])]);
    let alone = Page::new(vec![window(vec![look_up()])]);
    let own = Page::new(vec![window(vec![node(
        other("MenuItem"),
        "Look Up",
        ROW,
        vec![],
    )])]);
    let hands_on = |p: &Page| handoff_control(&p.tap("Look Up"), &p.screen, Some(&p.tree()));
    assert!(hands_on(&menu) && hands_on(&own));
    assert!(!hands_on(&alone));
}

/// "Forward" beside an edit menu's items turns the menu's page. "Forward" that is itself an
/// item of a message's menu sends the message on, and so does one that only opens a menu.
///
/// Review of 2026-12-25 (HID-3): the menu is recognised by all of it (its collection view, both
/// paging buttons, nothing else in its window) and no longer by one menu item, or a `Menu` node,
/// beside the button: the page of a mail app could hold either.
#[test]
fn forward_turns_a_menus_page_only_from_beside_it() {
    let item = |label: &str, y: f64| node(other("MenuItem"), label, [16.0, y, 200.0, 40.0], vec![]);
    let forward =
        |kids: Vec<UiNode>| node(Role::Button, "Forward", [230.0, 200.0, 40.0, 40.0], kids);
    let list = |kids: Vec<UiNode>| node(other("Other"), "", [16.0, 200.0, 200.0, 200.0], kids);
    let pager = Page::new(vec![window(vec![
        list(vec![node(
            Role::CollectionView,
            "",
            [16.0, 200.0, 200.0, 200.0],
            vec![item("Copy", 200.0), item("Translate", 240.0)],
        )]),
        node(Role::Button, "Back", [0.0, 200.0, 16.0, 40.0], vec![]),
        forward(vec![]),
    ])]);
    assert!(!asks(&pager, &pager.tap("Forward")));
    // A menu item beside the button, and a menu without an item: a page can hold both.
    let beside = Page::new(vec![window(vec![
        forward(vec![]),
        list(vec![item("Copy", 200.0), item("Translate", 240.0)]),
    ])]);
    let bare = Page::new(vec![window(vec![
        forward(vec![]),
        node(other("Menu"), "", [16.0, 200.0, 200.0, 200.0], vec![]),
    ])]);
    for p in [beside, bare] {
        assert!(asks(&p, &p.tap("Forward")));
    }

    let message = Page::new(vec![window(vec![list(vec![
        item("Reply", 200.0),
        item("Forward", 240.0),
    ])])]);
    let opens = Page::new(vec![window(vec![
        forward(vec![node(other("Menu"), "", ROW, vec![])]),
        text("Lunch on Friday?", LOW),
    ])]);
    for (what, p) in [("an item", message), ("opens a menu", opens)] {
        assert!(asks(&p, &p.tap("Forward")), "{what}");
        // An owner who allows no sending gets a refusal, not a question.
        let no_sending = Policy {
            deny_categories: vec![RiskCategory::SendMessage],
            ..Policy::default()
        };
        let d = decide(&no_sending, &p, &p.tap("Forward"));
        assert!(matches!(d, Decision::Deny(_)), "{what}: {d:?}");
    }
}

/// A button that fills in a password iOS suggests enters something Jarvis cannot show.
#[test]
fn a_suggested_password_is_entered_unseen() {
    for (label, secret) in [
        ("Suggested Password", true),
        ("Use Strong Password", true),
        ("Choose My Own Strong Password", true),
        ("Passwords", true),
        ("Change Password", false),
        ("Strong coffee", false),
    ] {
        let p = Page::new(vec![window(vec![button(label, ROW)])]);
        let entered = insert_control(&p.tap(label), &p.screen, Some(&p.tree()));
        assert_eq!(entered == Some(RiskCategory::Credential), secret, "{label}");
    }
}

// --- Links and tools -------------------------------------------------------------------

/// A link goes to the site it names, a computer of the owner's own network too. What names
/// no site goes nowhere Jarvis knows.
#[test]
fn a_link_goes_to_the_site_it_names() {
    for (link, site) in [
        ("https://shop.example/cart", Some("shop.example")),
        ("http://localhost/x", Some("localhost")),
        ("http://localhost:3000/x", Some("localhost:3000")),
        ("http://[::1]/x", Some("[::1]")),
        ("https://printer/x", None),
        ("shortcuts://run", None),
    ] {
        let want = site.map_or(FlowContext::Unknown, |host| FlowContext::Site {
            app: SAFARI.into(),
            host: host.into(),
        });
        assert_eq!(url_destination(link), want, "{link}");
    }
}

/// A tool that reaches nothing but one app's data is that app. One that names an app and
/// may reach more is a place of its own: what was read elsewhere asks before it goes there.
#[test]
fn a_tool_is_an_app_only_when_it_reaches_nothing_else() {
    let tool = |app: Option<&str>, self_contained: bool| {
        let spec: ToolSpec = serde_json::from_value(serde_json::json!({
            "name": "add_event", "description": "", "tier": "native",
            "app": app, "self_contained": self_contained,
        }))
        .unwrap();
        tool_place(&spec)
    };
    let itself = Some(FlowContext::Tool("add_event".into()));
    let calendar = "com.apple.mobilecal";
    assert_eq!(tool(Some(calendar), true), Some(app(calendar)));
    assert_eq!(tool(Some(calendar), false), itself);
    assert_eq!(tool(None, true), itself);
    assert_eq!(tool(None, false), itself);
}

// --- The Home Screen -------------------------------------------------------------------

const ICON: [f64; 4] = [20.0, 100.0, 60.0, 60.0];

fn home(kids: Vec<UiNode>) -> Page {
    let mut all = vec![
        button("Mail", ICON),
        button("Maps", [100.0, 100.0, 60.0, 60.0]),
    ];
    all.extend(kids);
    Page::of(SPRINGBOARD_BUNDLE_ID, vec![window(all)])
}

/// A Home Screen of icons, the dock, the search pill and the page dots is nothing Jarvis
/// has read. One word more on it is.
#[test]
fn a_home_screen_of_icons_is_nothing_read() {
    let plain = |label: &str, value: &str| {
        let n = node(other("Other"), label, LOW, vec![]);
        if value.is_empty() {
            n
        } else {
            n.with_value(value)
        }
    };
    // The list the model sees holds the unlabelled ones too.
    let read = |n: UiNode| {
        let mut p = home(vec![]);
        let mut e = p.screen.elements[0].clone();
        e.index = 3;
        e.role = n.role.clone();
        e.label = n.label.clone().unwrap_or_default();
        e.value = n.value.clone();
        p.screen.elements.push(e);
        observed_context(&p.raw, &p.screen, ScreenSource::Typed)
    };
    for (label, value) in [("Dock", ""), ("Search", ""), ("", "Page 1 of 2")] {
        assert_eq!(read(plain(label, value)), None, "{label:?} {value:?}");
    }
    for (label, value) in [
        ("Rain at 5", ""),
        ("", "Meeting at 5"),
        ("Weather", "Page 1 of 2"),
    ] {
        assert_eq!(
            read(plain(label, value)),
            Some(app(SPRINGBOARD_BUNDLE_ID)),
            "{label:?} {value:?}"
        );
    }
}

/// What a widget shows never reaches the model; what is needed to use the Home Screen does.
#[test]
fn the_model_sees_the_home_screen_without_its_widgets() {
    let status = node(
        other("StatusBar"),
        "9:41",
        [0.0, 0.0, 393.0, 50.0],
        vec![text("5G", [300.0, 10.0, 60.0, 20.0])],
    );
    let weather = button("Weather", [20.0, 200.0, 160.0, 160.0])
        .with_value("Widget")
        .push_child(text("Rain at 5", [30.0, 220.0, 100.0, 20.0]));
    let dots = UiNode::new(other("PageIndicator"), Rect::new(150.0, 700.0, 90.0, 20.0))
        .with_value("Page 1 of 2");
    let hidden_value = UiNode::new(other("Other"), Rect::new(20.0, 400.0, 160.0, 160.0))
        .with_value("Meeting with Anna at 5");
    let named_page = node(
        other("Other"),
        "Calendar",
        [200.0, 400.0, 160.0, 160.0],
        vec![],
    )
    .with_value("Page 1 of 2");
    let picture = node(
        Role::Image,
        "A photo of Anna",
        [200.0, 200.0, 160.0, 160.0],
        vec![],
    );
    let pill = text("Search", [150.0, 660.0, 90.0, 30.0]);
    let p = home(vec![
        status,
        weather,
        dots,
        hidden_value,
        named_page,
        picture,
        pill,
    ]);
    let seen = home_view(&p.raw).unwrap();
    let words: Vec<String> = seen
        .root
        .iter()
        .flat_map(|n| [n.label.clone(), n.value.clone()])
        .flatten()
        .collect();
    assert_eq!(
        words,
        ["Mail", "Maps", "9:41", "5G", "Page 1 of 2", "Search"]
    );
    // A dropped picture is a plain cover, not a picture anyone could ask about.
    let left = seen
        .root
        .iter()
        .find(|n| n.frame == Rect::new(200.0, 200.0, 160.0, 160.0))
        .unwrap();
    assert_eq!(left.role, other("Other"));
    // Only the Home Screen is cut this way.
    assert!(home_view(&Page::new(vec![]).raw).is_none());
}

/// Each sign of a special Home Screen counts on its own, and only in the shape iOS gives
/// it: an app may call itself "DeleteButton".
#[test]
fn a_home_screen_mode_is_known_by_the_shape_of_its_sign() {
    let mode = |n: UiNode| home_screen_mode(&home(vec![n]).raw.root);
    let bare = |role: Role, id: &str| {
        UiNode::new(role, Rect::new(20.0, 90.0, 24.0, 24.0)).with_identifier(id)
    };
    let on_icon = |n: UiNode| button("Notes", ICON).push_child(n);

    let delete = || bare(Role::Button, "DeleteButton");
    let edit = Some(HomeScreenMode::EditMode);
    let library = Some(HomeScreenMode::AppLibrary);
    assert_eq!(mode(on_icon(delete())), edit);
    assert_eq!(mode(bare(other("Other"), "dewey-pod-view")), library);
    assert_eq!(mode(bare(Role::SearchField, "dewey-search-field")), library);
    assert_eq!(
        mode(bare(Role::TextField, "Games, Folder name")),
        Some(HomeScreenMode::Folder)
    );
    for (what, n) in [
        ("not on an icon", delete()),
        ("named", on_icon(delete().with_label("DeleteButton"))),
        ("with a value", on_icon(delete().with_value("1"))),
        ("no button", on_icon(bare(Role::Image, "DeleteButton"))),
        ("an app's icon", bare(Role::Button, "dewey-pod-view")),
        (
            "a named view",
            bare(other("Other"), "dewey-pod-view").with_label("Games"),
        ),
        (
            "a button for the search",
            bare(Role::Button, "dewey-search-field"),
        ),
        ("an icon", bare(Role::Button, "Games, Folder name")),
    ] {
        assert_eq!(mode(n), None, "{what}");
    }
    // Deleting an app is the riskiest: it counts whatever else is found first.
    for kids in [
        vec![bare(other("Other"), "dewey-pod-view"), on_icon(delete())],
        vec![on_icon(delete()), bare(other("Other"), "dewey-pod-view")],
    ] {
        assert_eq!(home_screen_mode(&home(kids).raw.root), edit);
    }
}

/// A row of an icon's menu lies in a cell of a list. A button of a list without cells, or
/// of a cell without a list, is none.
#[test]
fn an_icons_menu_row_lies_in_a_cell_of_a_list() {
    let share = || button("Share App", ROW);
    let cell = |kids| node(Role::Cell, "", ROW, kids);
    let list = |kids| node(Role::CollectionView, "", ROW, kids);
    for (what, n, row) in [
        ("cell in a list", list(vec![cell(vec![share()])]), true),
        ("list without cells", list(vec![share()]), false),
        ("cell without a list", cell(vec![share()]), false),
        ("list in a cell", cell(vec![list(vec![share()])]), false),
    ] {
        let p = home(vec![n]);
        let t = p.tree();
        assert_eq!(
            home_menu_row(&p.tap("Share App"), &p.screen, Some(&t)),
            row,
            "{what}"
        );
    }
}

// --- The search ------------------------------------------------------------------------

/// The app a result opens is the one whose icon the row holds; a button after the row, or
/// two icons in it, name none.
#[test]
fn a_search_result_opens_the_app_of_its_icon() {
    let row = |label: &str, icons: Vec<UiNode>| {
        node(Role::Cell, label, ROW, icons).with_identifier("Identifier:GridCell,Section:0,Row:0")
    };
    let icon = |label: &str, x: f64| button(label, [x, 200.0, 60.0, 44.0]);
    let named =
        |p: &Page, label: &str| spotlight_app_icon(p.find(label), &p.screen, Some(&p.tree()));
    let one = Page::of(
        SPOTLIGHT,
        vec![window(vec![
            icon("Before", 0.0),
            row("result", vec![icon("Settings", 20.0), text("App", ROW)]),
            icon("After", 0.0),
        ])],
    );
    assert_eq!(named(&one, "result").as_deref(), Some("Settings"));
    assert_eq!(named(&one, "Settings").as_deref(), Some("Settings"));
    assert_eq!(named(&one, "After"), None);

    let two = Page::of(
        SPOTLIGHT,
        vec![window(vec![row(
            "result",
            vec![icon("Mail", 20.0), icon("Maps", 90.0)],
        )])],
    );
    assert_eq!(named(&two, "result"), None);
    assert_eq!(named(&two, "Maps").as_deref(), Some("Maps"));
    let elsewhere = Page::new(vec![window(vec![row("result", vec![icon("Mail", 20.0)])])]);
    assert_eq!(named(&elsewhere, "result"), None);
}

/// The little cross in a search field belongs to the field.
#[test]
fn a_button_inside_a_field_belongs_to_the_field() {
    let p = Page::new(vec![window(vec![
        node(
            Role::SearchField,
            "Search",
            ROW,
            vec![button("Clear text", [340.0, 210.0, 24.0, 24.0])],
        ),
        button("Cancel", LOW),
    ])]);
    let inside = |label: &str| inside_text_input(p.find(label), Some(&p.tree()));
    assert!(inside("Search") && inside("Clear text"));
    assert!(!inside("Cancel"));
    assert!(inside_text_input(p.find("Search"), None));
    assert!(!inside_text_input(p.find("Clear text"), None));
}

/// A screen that names nothing is a place Jarvis cannot read, until the session says that
/// it is its own.
#[test]
fn an_unreadable_screen_can_be_cleared() {
    let mut empty = places(&Page::new(vec![window(vec![page(vec![])])]));
    assert_eq!(
        empty.unreadable(),
        Some(&FlowContext::UnreadableScreen(APP.into()))
    );
    empty.clear_unreadable();
    assert_eq!(empty.unreadable(), None);
}
