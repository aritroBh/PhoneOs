//! The JSON schema of a simulated app, as Rust types.
//!
//! An app file is one JSON object:
//!
//! ```json
//! {
//!   "id": "settings",                      // short name used by the CLI and predicates
//!   "bundle_id": "com.apple.Preferences",
//!   "name": "Settings",
//!   "start": "root",                       // screen shown on first launch
//!   "state": { "wifi": true },             // initial state variables (any JSON)
//!   "url_prefixes": ["prefs:"],            // open_url targets that launch this app
//!   "screens": { "root": { "title": "Settings", "elements": [ ... ] } },
//!   "alerts":  { "confirm": { "title": "...", "message": "...", "buttons": [ ... ] } }
//! }
//! ```
//!
//! # Screens and elements
//!
//! A screen with a `title` gets a navigation bar (large title, a back button when the
//! navigation stack is deeper than one screen, plus its `nav_buttons`). Content starts at
//! y = 150 on a 393 x 852 point screen.
//!
//! Every element's `frame` is `[x, y, w, h]` **relative to its parent's origin**
//! (top-level elements: the screen). A parent with `"layout": "column"` stacks children
//! that have no `frame`: full parent width, height `h` (default 44), `gap` points apart.
//! `"scroll": true` makes a column scrollable: only rows intersecting the viewport exist in
//! the tree, as in a UIKit table. `"for_each": "<expr>"` repeats the element for every item
//! of a list, binding the item to `"item"` (default name `item`) and its position to
//! `index`.
//!
//! Fields of an element: `id`, `kind` (`"row"`: a table cell with `label`, `detail`,
//! `switch`), `role` (any runner type name, default `other`), `label`, `value`,
//! `placeholder`, `frame`, `h`, `when` (visible if the expression is true), `enabled`,
//! `selected`, `on_tap`, `on_submit`, `bind` (state variable edited by typing; makes the
//! element a text input that takes focus when tapped), `input` (how that input treats what is
//! typed: `format`, `max`, `on_full`, `shows`, `capitals`, see [`crate::input`]), `secure`, `layout`, `gap`, `scroll`,
//! `for_each`, `item`, `switch` (state variable shown as an on/off switch inside a row),
//! `opaque` (swallows taps that reach it), `on_hold` (what touching and holding does), `reveal`,
//! `actions` and `on_full_swipe` (a row's swipe actions, see [`ElementDef::reveal`]) and
//! `children`.
//!
//! All string fields are templates, see [`crate::expr`]: `{wifi ? '1' : '0'}`, `{total|money}`.
//!
//! # Effects
//!
//! `on_tap` and `on_submit` hold lists of effects, each an object with a `"do"` tag:
//!
//! | `do` | fields | meaning |
//! |---|---|---|
//! | `goto` | `screen`, `replace`, `reset` | push, replace or reset to a screen |
//! | `back` | | pop the navigation stack |
//! | `set` | `var`, `value` | assign a state path (`"thread.{current}"`) |
//! | `toggle` | `var` | flip a boolean |
//! | `add` | `var`, `by` | add a number |
//! | `append` | `to`, `value` | push onto a list |
//! | `remove` | `from`, `index` | remove a list item by position |
//! | `alert` | `id` | show an alert from `alerts` |
//! | `dismiss` | | close the alert |
//! | `launch` | `app`, `with`, `then` | bring another app to the front, then effects in that app |
//! | `focus` | `id` | the keyboard goes to the input with this id (code boxes) |
//! | `sheet` | `owner`, `confirmed`, `cancelled` | show a system process's sheet over the app |
//! | `if` | `cond`, `then`, `else` | conditional effects |
//! | `after` | `ms`, `then` | effects after a delay |
//! | `banner` | `ms` | a notification banner over the app |
//!
//! Effect values are templates evaluated when the tap happens, against the state and the
//! element's `for_each` scope.
//!
//! # The iOS 26 look
//!
//! `"look": "ios26"` draws the app's screens as the trees real iOS 26 apps report (nesting,
//! wrappers, identifiers, decorations, a real keyboard) on a 440 x 956 point phone; see
//! [`crate::ios26`] for the layout and the element kinds it adds. Everything else in this
//! file means the same in both looks. The fields only that look reads say so.
//!
//! Effects that take time: `after` runs its `then` once `ms` of simulated time passed (a
//! slow page, a list that loads more), `banner` shows a notification banner over the app for
//! `ms`.
//!
//! # Holding, and menus
//!
//! `on_hold` holds the effects of touching and holding an element (iOS 26 look), as a rule
//! `alert` of a menu: an alert with `"menu": true` is drawn as the menu iOS shows over a held
//! row or under a pressed button, and goes away at a touch anywhere else. A control without
//! `on_hold` does when held what it does when tapped: iOS acts when the finger leaves it.
//!
//! # What the system's search finds
//!
//! `"finds"` lists what the search of the Home Screen (Spotlight) shows of an app's contents:
//! see [`FindDef`].
//!
//! # What iOS offers above the keyboard
//!
//! `"offers"` lists the saved passwords, passkeys and codes iOS suggests while one of the
//! `fields` (element ids) has the cursor and `when` is true: a button in the bar above the
//! keyboard, built like the real one (`jarvis_safety::signin`). Tapping it shows the `sheet` of
//! the system process named there (Face ID), if any, and then sets the variables of `fills` and
//! runs `then`; a cancelled sheet does nothing. See [`OfferDef`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::input::InputDef;

/// Whether an input has no manners of its own (then it is not written out).
fn is_plain(input: &InputDef) -> bool {
    *input == InputDef::default()
}

/// How an app's screens are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// One node per element on a 393 x 852 point screen (the first ten apps).
    #[default]
    Plain,
    /// The trees iOS 26 apps report, on a 440 x 956 point screen ([`crate::ios26`]).
    Ios26,
}

/// One simulated app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppDef {
    /// Short name (`settings`).
    pub id: String,
    /// Bundle id reported to the agent.
    pub bundle_id: String,
    /// Display name.
    pub name: String,
    /// How the screens are drawn.
    #[serde(default)]
    pub look: Look,
    /// Screen shown first.
    pub start: String,
    /// Initial state variables (a JSON object).
    #[serde(default)]
    pub state: Value,
    /// URL prefixes that `open_url` routes to this app.
    #[serde(default)]
    pub url_prefixes: Vec<String>,
    /// iOS 26 look: the tab bar's items (`label`, `icon`, `selected`, `on_tap`), shown on
    /// every screen with `tab_bar`.
    #[serde(default)]
    pub tabs: Vec<ElementDef>,
    /// Effects the first time the app comes to the front (a permission alert, a dialog).
    #[serde(default)]
    pub on_launch: Vec<Effect>,
    /// Screens by name.
    pub screens: BTreeMap<String, ScreenDef>,
    /// Alerts by name.
    #[serde(default)]
    pub alerts: BTreeMap<String, AlertDef>,
    /// What iOS offers to fill in above the keyboard.
    #[serde(default)]
    pub offers: Vec<OfferDef>,
    /// iOS 26 look: what of its contents the system's search finds.
    #[serde(default)]
    pub finds: Vec<FindDef>,
    /// A second app that shows the same data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twin: Option<TwinDef>,
}

/// An app that has everything of another one but its tab bar: Contacts beside Phone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwinDef {
    /// Short name, for icons and `launch`.
    pub id: String,
    /// Bundle id reported to the agent.
    pub bundle_id: String,
    /// Display name.
    pub name: String,
    /// Screen shown first.
    pub start: String,
}

/// Contents of an app the system's search shows, one row for every item of a list that
/// matches. The expressions and templates see `query` (what was typed), the item, then the
/// app's state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindDef {
    /// The title it stands under (default: the app's name).
    #[serde(default)]
    pub section: Option<String>,
    /// The items (expression).
    pub for_each: String,
    /// Name an item is bound to.
    pub item: String,
    /// Whether the search finds an item (expression).
    pub when: String,
    /// The row's title (template).
    pub label: String,
    /// The row's second line (template).
    #[serde(default)]
    pub subtitle: String,
    /// Effects in the app once a tap on the row has brought it to the front.
    #[serde(default)]
    pub then: Vec<Effect>,
}

/// One entry iOS offers in the bar above the keyboard (see the module docs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferDef {
    /// The button's label as iOS writes it (template): `alex@example.com for acme.example`.
    pub label: String,
    /// It carries the key symbol of saved passwords and passkeys.
    #[serde(default)]
    pub key: bool,
    /// Ids of the text inputs that show it while they have the cursor.
    pub fields: Vec<String>,
    /// Offered when this expression is true (default: always).
    #[serde(default)]
    pub when: Option<String>,
    /// The bundle id of the system process that asks the owner first (Face ID); none: the form
    /// is filled in at once.
    #[serde(default)]
    pub sheet: Option<String>,
    /// State variables set when the entry is used (values are templates).
    #[serde(default)]
    pub fills: BTreeMap<String, Value>,
    /// Effects after the form is filled in (a passkey signs in by itself).
    #[serde(default)]
    pub then: Vec<Effect>,
}

/// One screen of an app.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenDef {
    /// Navigation bar title; no title means no navigation bar.
    #[serde(default)]
    pub title: Option<String>,
    /// Buttons on the right of the navigation bar (frames relative to the bar).
    #[serde(default)]
    pub nav_buttons: Vec<ElementDef>,
    /// Content, top to bottom in paint order.
    #[serde(default)]
    pub elements: Vec<ElementDef>,
    /// iOS 26 look: a small title in the bar instead of a large one under it.
    #[serde(default)]
    pub inline_title: bool,
    /// iOS 26 look: the app's tab bar is on this screen.
    #[serde(default)]
    pub tab_bar: bool,
    /// iOS 26 look: the floating toolbar at the bottom (a search field, buttons).
    #[serde(default)]
    pub toolbar: Vec<ElementDef>,
    /// iOS 26 look: drawn over the content and not scrolled with it (a composer, a floating
    /// button, a cookie banner).
    #[serde(default)]
    pub overlays: Vec<ElementDef>,
    /// iOS 26 look: this screen is a web page in the browser; the template is the address
    /// the address bar shows. `title` is the page's title.
    #[serde(default)]
    pub web: Option<String>,
    /// Effects each time the screen is opened with `goto` (not on the way back).
    #[serde(default)]
    pub on_enter: Vec<Effect>,
}

/// One element of a screen.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ElementDef {
    /// Accessibility identifier and focus key.
    pub id: Option<String>,
    /// Preset: `"row"` builds a table cell from `label`, `detail` and `switch`.
    pub kind: Option<String>,
    /// Runner type name (`button`, `static_text`, `cell`, ...).
    pub role: Option<String>,
    /// Accessibility label (template).
    pub label: Option<String>,
    /// Trailing text of a row (template).
    pub detail: Option<String>,
    /// Value (template).
    pub value: Option<String>,
    /// Placeholder of a text input (template).
    pub placeholder: Option<String>,
    /// `[x, y, w, h]` relative to the parent.
    pub frame: Option<[f64; 4]>,
    /// Height when stacked in a column.
    pub h: Option<f64>,
    /// Visible when this expression is true.
    pub when: Option<String>,
    /// Enabled when this expression is true (default true).
    pub enabled: Option<String>,
    /// Selected when this expression is true.
    pub selected: Option<String>,
    /// Effects of a tap.
    pub on_tap: Vec<Effect>,
    /// iOS 26 look: effects of touching and holding it (see the module docs).
    pub on_hold: Vec<Effect>,
    /// Effects of the Return key while this input is focused.
    pub on_submit: Vec<Effect>,
    /// State variable edited by typing.
    pub bind: Option<String>,
    /// How the input edited so treats what is typed (its own way to write numbers, a length
    /// limit, what it tells about its text).
    #[serde(skip_serializing_if = "is_plain")]
    pub input: InputDef,
    /// A secure (password) input.
    pub secure: bool,
    /// `"column"` stacks frameless children.
    pub layout: Option<String>,
    /// Points between stacked children.
    pub gap: f64,
    /// A scrollable column.
    pub scroll: bool,
    /// Repeat for every item of this list expression.
    pub for_each: Option<String>,
    /// Name the item is bound to (default `item`).
    pub item: Option<String>,
    /// iOS 26 look, with `for_each`: what stands in the list while it shows no item (template;
    /// nothing when it renders empty): the "No Results" of a search.
    pub empty: Option<String>,
    /// Row only: a state variable shown as an on/off switch.
    pub switch: Option<String>,
    /// Swallows taps that reach it even without effects.
    pub opaque: bool,
    /// Row only (Mac run 161, a SwiftUI row with `.swipeActions`): a state variable
    /// (template) holding whether the row's trailing swipe actions are showing. A
    /// horizontal swipe starting on the row reveals, closes or full-swipes it
    /// (`SimPhone`'s swipe: a leftward drag of 40 pt up to under 0.60 of the row reveals,
    /// 0.60 or more is a full swipe; once revealed, 0.45 or more — 0.30 with two actions — is
    /// a full swipe, a rightward drag closes). While revealed the row's cell is drawn shifted
    /// left by 107 pt (one action; 205 with two) and the actions lie in a sibling `Other`
    /// at the row's rest frame, after the cell, as on iOS 26.5; a tap on the shifted row
    /// closes it.
    pub reveal: Option<String>,
    /// Row with `reveal` only: the trailing swipe actions shown while revealed (rightmost
    /// last); each is built like any element (its own `on_tap`).
    pub actions: Vec<ElementDef>,
    /// Row with `reveal` only: the effects of a full swipe (the row's state variable is
    /// reset first).
    pub on_full_swipe: Vec<Effect>,
    /// iOS 26 look: the name of an image drawn in the element (template).
    pub icon: Option<String>,
    /// iOS 26 look, rows and cells: a second line under the label (template).
    pub subtitle: Option<String>,
    /// iOS 26 look, text inputs: what the Return key reads (`send`, `search`, `go`).
    pub return_key: Option<String>,
    /// iOS 26 look, scrolling containers: effects when a scroll reaches the end (a list that
    /// loads more).
    pub on_end: Vec<Effect>,
    /// iOS 26 look, `list`: opened at its end (a chat).
    pub from_end: bool,
    /// iOS 26 look, containers: lay the children out in this many equal columns.
    pub columns: Option<usize>,
    /// iOS 26 look, `wheel`: the expression that gives the list of values the wheel turns
    /// through; `bind` holds the chosen one.
    pub options: Option<String>,
    /// iOS 26 look, overlays: `y` counts from the bottom edge of the free area (above the
    /// keyboard while it is up) instead of the top of the screen.
    pub from_bottom: bool,
    /// Child elements.
    pub children: Vec<ElementDef>,
}

/// A modal alert.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlertDef {
    /// Title (template).
    pub title: String,
    /// Body text (template).
    #[serde(default)]
    pub message: String,
    /// Buttons, top to bottom.
    pub buttons: Vec<AlertButton>,
    /// iOS 26 look: the system shows it (a permission prompt): while it is up the screen is
    /// SpringBoard's tree, as on a real phone.
    #[serde(default)]
    pub system: bool,
    /// iOS 26 look: an action sheet instead of an alert.
    #[serde(default)]
    pub sheet: bool,
    /// iOS 26 look: a menu instead of an alert. With a `title` it is a held row's, and the
    /// title is what the preview of the row says; without, a pressed button's.
    #[serde(default)]
    pub menu: bool,
}

/// One alert button; tapping it closes the alert, then runs `then`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlertButton {
    /// Button label (template).
    pub label: String,
    /// Effects after the alert closes.
    #[serde(default)]
    pub then: Vec<Effect>,
    /// Shown when this expression is true (default: always).
    #[serde(default)]
    pub when: Option<String>,
    /// Menus: the symbol beside the label (template).
    #[serde(default)]
    pub icon: Option<String>,
}

/// A state change or navigation caused by a tap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    /// Push (or replace) a screen.
    Goto {
        /// Target screen name.
        screen: String,
        /// Replace the current screen instead of pushing.
        #[serde(default)]
        replace: bool,
        /// Make this the only screen on the stack (no back button).
        #[serde(default)]
        reset: bool,
    },
    /// Pop the navigation stack.
    Back,
    /// Assign a state path.
    Set {
        /// Path template (`name` or `thread.{current}`).
        var: String,
        /// Value template.
        value: Value,
    },
    /// Flip a boolean.
    Toggle {
        /// Path template.
        var: String,
    },
    /// Add a number.
    Add {
        /// Path template.
        var: String,
        /// Amount template.
        by: Value,
    },
    /// Push onto a list.
    Append {
        /// Path template of the list.
        to: String,
        /// Value template.
        value: Value,
        /// The field the list is in the order of (a calendar's `start`): the value goes before
        /// the first item that comes after it. None: to the end.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    /// Remove a list item by position.
    Remove {
        /// Path template of the list.
        from: String,
        /// Position template.
        index: Value,
    },
    /// Show an alert.
    Alert {
        /// Alert name.
        id: String,
    },
    /// Close the alert.
    Dismiss,
    /// Bring another app to the front.
    Launch {
        /// App id (template).
        app: String,
        /// Values of this app for `then` (templates), by the name they have there.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        with: BTreeMap<String, Value>,
        /// Effects in that app once it is there: the conversation a contact's card opens. The
        /// scope is the one of the element that was tapped, and `with`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        then: Vec<Effect>,
    },
    /// The keyboard goes to another input of the screen, or away.
    Focus {
        /// Its id (template); empty: the keyboard goes away.
        id: String,
    },
    /// Effects once this much simulated time has passed.
    After {
        /// Milliseconds from now.
        ms: u64,
        /// The effects.
        then: Vec<Effect>,
    },
    /// A notification banner over the app for a while.
    Banner {
        /// How long it stays, in milliseconds.
        ms: u64,
    },
    /// Show the sheet of a system process over the app (a purchase, Face ID): until the owner
    /// acts, that process is what the runner reports in front.
    Sheet {
        /// The process's bundle id.
        owner: String,
        /// Effects when the owner goes through with it.
        #[serde(default)]
        confirmed: Vec<Effect>,
        /// Effects when they close it.
        #[serde(default)]
        cancelled: Vec<Effect>,
    },
    /// Conditional effects.
    If {
        /// Condition expression.
        cond: String,
        /// Effects when true.
        then: Vec<Effect>,
        /// Effects when false.
        #[serde(default, rename = "else")]
        otherwise: Vec<Effect>,
    },
}
