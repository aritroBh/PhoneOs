//! The compacted view of a screen: the flat, indexed element list the model chooses from.
//!
//! These are data types only. `jarvis-observe` builds them from a [`crate::Screen`];
//! `jarvis-safety`, `jarvis-memory` and `jarvis-agent` consume them.

use serde::{Deserialize, Serialize};

use crate::{Point, Rect, Role, Size};

/// One actionable or informative element of the current screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    /// Index the model refers to. Starts at 1, valid for this screen only.
    pub index: u32,
    /// Element type.
    pub role: Role,
    /// Human-readable label (may be merged from child text; empty when the element has none).
    pub label: String,
    /// Current value. Always `None` for secure fields.
    #[serde(default)]
    pub value: Option<String>,
    /// Placeholder text of an empty text input.
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Frame in screen points.
    pub frame: Rect,
    /// Whether the element accepts interaction.
    pub enabled: bool,
    /// Whether it has keyboard focus.
    #[serde(default)]
    pub focused: bool,
    /// Whether it is selected.
    #[serde(default)]
    pub selected: bool,
    /// Whether it is a secure (password) field.
    #[serde(default)]
    pub secure: bool,
    /// Identity of "the same control" across runs. Independent of frame and index.
    pub fingerprint: u64,
}

/// A screen reduced to its indexed elements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactScreen {
    /// Bundle id of the foreground app.
    pub app_bundle_id: String,
    /// Display name of the foreground app, when known.
    #[serde(default)]
    pub app_name: Option<String>,
    /// Screen size in points.
    pub size: Size,
    /// Whether the software keyboard is up.
    #[serde(default)]
    pub keyboard_visible: bool,
    /// Elements ordered top-to-bottom then left-to-right, indices ascending from 1.
    pub elements: Vec<Element>,
    /// What the tree says about content that is not listed (more to scroll to, the
    /// home-screen page). Numbers and flags only, never screen text. Omitted from JSON when
    /// empty; absent in older JSON.
    #[serde(default, skip_serializing_if = "ScreenCues::is_empty")]
    pub cues: ScreenCues,
}

/// Hints derived from the tree about content beyond what is listed.
///
/// `jarvis-observe` fills these only where the tree supports the inference (see
/// `jarvis_observe::compact`); a screen without the signals has none.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScreenCues {
    /// A scrollable list continues above what is visible.
    #[serde(default)]
    pub more_above: bool,
    /// A scrollable list continues below what is visible.
    #[serde(default)]
    pub more_below: bool,
    /// A page indicator: `(current, count)`, 1-based, e.g. the home screen's "Page 1 of 2".
    #[serde(default)]
    pub page: Option<(u32, u32)>,
    /// The label of the on-screen keyboard's Return key (`"send"`, `"go"`, `"search"`,
    /// `"return"`), when a keyboard is up. A fact about the screen, not an element: it has no
    /// index and is never tapped. Screen text: bounded by `jarvis-observe`, sanitised before
    /// it reaches a prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_key: Option<String>,
    /// Audit of real trees (C1): the Return key's **type**, read from the key's identifier,
    /// which iOS sets to the `UIReturnKeyType` name whatever the system language (`Button
    /// "go" id=Go`, `Button "search" id=Search`, `Button "return" id=Return` on iOS 26.5):
    /// the type word, lowercased (`"send"`, `"go"`, `"emergency call"`). `None` when the
    /// key's identifier names no type (a hand-built screen, an older tree): the rules then
    /// read [`Self::return_key`]'s label only. A fact about the screen, never screen text
    /// (only words of `jarvis_observe`'s fixed list are set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_key_type: Option<String>,
    /// Probe round 3 (run 139, F3): a `Keyboard` is up and its Return key's type is not
    /// identified — no key of the keyboard carries a `UIReturnKeyType` identifier (the real
    /// `.continue` key is `Button "continue"` with none; a German "Weiter" would have neither
    /// cue). What Return does there is unknown: pressing it asks (fail closed). The key's
    /// label, if one was found (by a known label, or by its place at the keyboard's
    /// bottom-right), stays in [`Self::return_key`] for the question; it never exempts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub return_key_unknown: bool,
    /// Listed controls a tap would be refused for because something covers them (no free
    /// tap spot: `jarvis_safety::tap_spot` returns `Err`), and every listed element its
    /// scroll view does not show ([`CoverKind::OutOfView`]), by ascending element index.
    /// Roles only, never screen text. The rendered line says so (`jarvis_observe::render`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covered: Vec<CoveredControl>,
    /// Listed elements of which their scroll view shows only a part ([`Element::frame`] is
    /// that part), by ascending element index. See [`CompactScreen::reaches`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut: Vec<CutElement>,
    /// Probe run 134 (iOS 26.5): listed elements whose frame is not known in screen
    /// coordinates — they sit inside another process's remote container (the share sheet's
    /// `ShareSheet.RemoteContainerView`, whose rows report frames local to it), by ascending
    /// element index. Listed so the model knows they are there; a tap, long press, typing,
    /// clear or drag naming one is refused (`jarvis_safety::unplaced_target`), and the
    /// rendered line says so (`jarvis_observe::UNPLACED_MARKER`): one decision.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unplaced: Vec<u32>,
    /// Listed controls that read the same as another one (a "Mark as completed" in every row
    /// of a list), each with the listed element that names its row, by ascending index of the
    /// control. Indices only: the words are that element's label. The rendered line says so
    /// (`jarvis_observe::render`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_by: Vec<NamedBy>,
    /// Review pass 30 (M1): the raw tree is deeper than the core reads
    /// ([`crate::MAX_TREE_DEPTH`]): part of the screen is not read, listed or seen by any
    /// rule. The screen is incomplete (`jarvis_safety::ScreenSource::Incomplete`): every
    /// action on it asks, phone only, and none runs while the owner denies a category.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    /// The navigation bar's back button, by element index, unless its label says "Back".
    /// iOS labels it with the previous page's title and names it only in its identifier
    /// (`Button "Settings" id=BackButton`): without this it reads like a link to that page.
    /// A fact, never screen text; no rule reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<u32>,
    /// Listed elements that are iOS's own suggestions in the bar above the keyboard — a saved
    /// password, a passkey, a one-time code — by ascending element index. Recognised by where
    /// the system draws them (`jarvis_safety::signin`), never by a label a page can write. The
    /// element's label is composed by the core and never holds a password or a code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<Offer>,
    /// Listed elements that may be such a suggestion although they are not where the system is
    /// known to draw them: whatever lies in a bar with the identifier of the one above the
    /// keyboard, and every control with iOS's key symbol for a saved password, by ascending
    /// element index. Pressing one is asked like everything that enters what a question cannot
    /// show (`jarvis_safety::insert_control`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub maybe_offers: Vec<u32>,
    /// Listed secure fields that hold something, by ascending element index: that they are
    /// filled, never with what or how much.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filled: Vec<u32>,
    /// Listed elements whose texts have a gap in them that is narrower than a space, as they
    /// stand on the screen, by ascending element index. The listed text has a space there. Only
    /// the safety gate reads this: a word with such a gap in it is one word to whoever looks at
    /// it (`De<U+200A>lete`). Screen text that is not masked: never shown, stored or sent, and
    /// so not part of any serialised form.
    #[serde(skip)]
    pub narrow: Vec<NarrowText>,
    /// What stands on the screen but is not listed, because it cannot be touched now
    /// ([`HiddenBy`]). Only the safety gate reads it: it says what a control does whose own
    /// words do not. Screen text that is not masked: never shown, stored or sent, as
    /// [`Self::narrow`].
    #[serde(skip)]
    pub hidden: Vec<HiddenText>,
}

/// Why something on the screen is not listed ([`ScreenCues::hidden`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiddenBy {
    /// It lies under the keyboard. It counts as what is listed does: the page is the same as
    /// without a keyboard.
    Keyboard,
    /// It is on the page behind a sheet that only asks something: texts and buttons, nothing to
    /// choose or fill in. It counts for a control whose own words say nothing ("Yes", "OK").
    Question,
    /// It is on the page behind another sheet: one with rows, switches, a field, a picker. It
    /// counts likewise, but not for the word that closes such a sheet ("Done", "Apply").
    Sheet,
}

/// What an element would say that is on the screen but not listed ([`ScreenCues::hidden`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenText {
    /// What it is hidden by.
    pub by: HiddenBy,
    /// The role it would be listed with.
    pub role: Role,
    /// Its label.
    pub label: String,
    /// Its value (never a secure field's).
    pub value: Option<String>,
}

/// What a listed element says with its narrow gaps in it ([`ScreenCues::narrow`]); `None` for a
/// text without one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NarrowText {
    /// The element's index in the screen.
    pub index: u32,
    /// [`Element::label`].
    pub label: Option<String>,
    /// [`Element::value`], but for a text field.
    pub value: Option<String>,
    /// [`Element::placeholder`].
    pub placeholder: Option<String>,
}

/// What iOS offers to fill in from the bar above the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferKind {
    /// A saved user name and password.
    Password,
    /// A passkey.
    Passkey,
    /// A one-time code (from a message, a mail, or a code generator set up on the phone).
    Code,
}

impl OfferKind {
    /// What it fills in, in Jarvis's words, without the account: what is shown where the
    /// account's name must not go.
    pub fn name(self) -> &'static str {
        match self {
            OfferKind::Password => "saved password",
            OfferKind::Passkey => "passkey",
            OfferKind::Code => "one-time code",
        }
    }
}

/// A listed suggestion of iOS's own ([`ScreenCues::offers`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    /// The element's index in the screen.
    pub index: u32,
    /// What it fills in.
    pub kind: OfferKind,
}

impl ScreenCues {
    /// True when there is nothing to say.
    pub fn is_empty(&self) -> bool {
        !self.more_above
            && !self.more_below
            && self.page.is_none()
            && self.return_key.is_none()
            && self.return_key_type.is_none()
            && !self.return_key_unknown
            && self.covered.is_empty()
            && self.cut.is_empty()
            && self.unplaced.is_empty()
            && self.named_by.is_empty()
            && !self.truncated
            && self.back.is_none()
            && self.offers.is_empty()
            && self.maybe_offers.is_empty()
            && self.filled.is_empty()
    }

    /// What element `index` fills in, if it is one of iOS's own suggestions
    /// ([`Self::offers`]).
    pub fn offer_of(&self, index: u32) -> Option<OfferKind> {
        self.offers
            .iter()
            .find(|o| o.index == index)
            .map(|o| o.kind)
    }

    /// Whether element `index` is a secure field that holds something ([`Self::filled`]).
    pub fn is_filled(&self, index: u32) -> bool {
        self.filled.binary_search(&index).is_ok()
    }

    /// The index of the element that names the row of control `index`, when another control
    /// reads the same ([`Self::named_by`]).
    pub fn row_name_of(&self, index: u32) -> Option<u32> {
        let at = self
            .named_by
            .binary_search_by_key(&index, |n| n.index)
            .ok()?;
        self.named_by.get(at).map(|n| n.by)
    }

    /// The words the rules read for the Return key (audit C1): its type by identifier
    /// ([`Self::return_key_type`]) first, then its label ([`Self::return_key`]), each
    /// trimmed and lowercased; empty when no keyboard Return key is known. A rule that
    /// reasons about what Return does reads every word (the type cannot be lost to a
    /// localized label, and a label naming more than the type still counts).
    pub fn return_key_words(&self) -> Vec<String> {
        self.return_key_type
            .iter()
            .chain(self.return_key.iter())
            .map(|k| k.trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .collect()
    }

    /// Whether element `index`'s position on screen is not known ([`Self::unplaced`]).
    pub fn is_unplaced(&self, index: u32) -> bool {
        self.unplaced.binary_search(&index).is_ok()
    }

    /// What covers element `index`, if a tap on it would be refused for cover.
    pub fn cover_of(&self, index: u32) -> Option<CoverKind> {
        let at = self
            .covered
            .binary_search_by_key(&index, |c| c.index)
            .ok()?;
        self.covered.get(at).map(|c| c.by)
    }
}

/// What takes the touch from a covered control, by role only (the cover's own label is
/// screen text and never travels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoverKind {
    /// A full-width navigation bar.
    NavigationBar,
    /// A full-width tab bar.
    TabBar,
    /// A full-width bottom toolbar.
    Toolbar,
    /// The on-screen keyboard.
    Keyboard,
    /// Another control or node (a sheet, a banner, a floating button, ...).
    Other,
    /// Nothing covers it: the list, page or other scroll view it is in does not show it
    /// (review of 2026-12-24, OBS-7). It is listed for its words; it comes into view by
    /// scrolling.
    OutOfView,
}

/// A listed element that its scroll view does not show whole (see [`ScreenCues::cut`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutElement {
    /// The element's index in the screen.
    pub index: u32,
    /// Where it begins on the screen by its own frame, in points from the top, rounded outwards.
    pub from: i32,
    /// Where it ends, likewise.
    pub to: i32,
}

/// A listed control and the element that names its row (see [`ScreenCues::named_by`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedBy {
    /// The control's index in the screen.
    pub index: u32,
    /// The index of the element whose label names its row.
    pub by: u32,
}

/// A listed element that a tap would be refused for (see [`ScreenCues::covered`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoveredControl {
    /// The element's index in the screen.
    pub index: u32,
    /// What covers it.
    pub by: CoverKind,
}

/// A raw navigation, tab or tool bar node of the tree a compact screen was built from: bars
/// are containers, never listed, but they are drawn above scrolling content, which decides
/// where a tap lands (`jarvis_safety::tap_spot`). `jarvis-observe` lists every shown
/// `NavigationBar`/`TabBar`/`Toolbar` node outside an alert and outside page content; `jarvis-safety` decides which of them
/// count (full width, typed tree only). Kept out of the FFI, beside the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarNode {
    /// The bar's raw node, in the digest's node order (`jarvis_observe::CompactView`).
    pub node: u32,
    /// Its role (`NavigationBar`, `TabBar` or `Toolbar`).
    pub role: Role,
    /// Its shown frame (clipped to the screen, as an element's frame is).
    pub frame: Rect,
    /// The raw node of the page it is drawn over, when the tree lists that page after the bar
    /// (REAL-2): UIKit lists a navigation bar first and then, right after it in the same
    /// container, the view of its page. `jarvis-observe` says which view that is; `None` when
    /// something else comes before the bar, or when nothing shows that there is a page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// A drawn raw node of the tree a compact screen was built from, for the tap-point rule
/// (`jarvis_safety::tap_spot`): any node whose frame contains a point may take a touch
/// there, whatever its role. `jarvis-observe` lists every drawn node with any part of its
/// frame on screen. Kept out of the FFI, beside the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawNode {
    /// The node, in the digest's node order (`jarvis_observe::CompactView`).
    pub node: u32,
    /// Its role.
    pub role: Role,
    /// The part of its frame on screen. Audit of real trees (C4): for the first shown
    /// `Keyboard` node, the keyboard's whole area instead (the input host `inputView` and
    /// the strip from the keys' top to the screen's bottom: real trees draw the Emoji and
    /// Dictate buttons below the `Keyboard` node's frame).
    pub frame: Rect,
    /// Its label, when it has one and its text is hashed (never inside the keyboard or the
    /// input assistant): how a refusal names it.
    pub label: Option<String>,
    /// It shows text: a non-empty label, or a value that is not a secure field's (always
    /// false inside the keyboard and the input assistant).
    pub text: bool,
    /// It is part of the keyboard: the `Keyboard` node or inside it, or inside the input
    /// assistant (prediction bar) next to it (see `jarvis_observe`'s layout docs). The
    /// keyboard window's other nodes are not, nor (ninth review) a node of those subtrees
    /// reaching outside the subtree root's frame: that is ordinary content.
    pub keyboard: bool,
    /// Probe run 134 (iOS 26.5): it is SpringBoard's notification banner, by the OS's
    /// identifier (`NotificationShortLookView`; its raw type has no core role and its role
    /// name says neither "banner" nor "notification").
    #[serde(default)]
    pub banner: bool,
    /// Probe runs 134 and 135 (iOS 26.5): it is a `Cell` whose identifier holds
    /// `Identifier:GridCell` — Spotlight's app result row (`com.apple.Spotlight`), which
    /// holds the app's `Icon` (a `Button` labelled with the app's display name). The OS's
    /// identifier; read only on a Spotlight screen (`jarvis_safety::spotlight_app_row`).
    #[serde(default)]
    pub grid_cell: bool,
    /// Review of 2026-12-24 (OBS-1, OBS-2, OBS-4): the raw node this one gives way to: it
    /// never takes a touch meant for that node or for anything inside it, wherever the tree
    /// lists the two (the region that closes a popover and the popover, a scroll indicator
    /// and what its scroll view shows). Everything else it covers as any node would.
    /// `jarvis-observe` says which nodes these are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yields_to: Option<u32>,
    /// Review of 2026-12-24 (OBS-6): it scrolls in a page, and this is one past the page's
    /// last node. The node never takes a touch meant for a control the tree lists after the
    /// page: a button that floats over a list, Safari's own buttons over a web page.
    /// `jarvis-observe` says what a page is; `None` for everything else, and inside a menu
    /// or a sheet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_end: Option<u32>,
    /// Audit of real trees (C2): the risk its **identifier** names as an SF Symbol
    /// (`jarvis_safety::identifier_symbol_risk`: `trash`, `paperplane.fill`,
    /// `creditcard`); real trees give a symbol its localizable description as the label and
    /// its name as the identifier (`Image "Share" id=square.and.arrow.up`). Only a risk
    /// (`None` for a symbol that names none): an app can set any identifier, so it never
    /// exempts anything. Kept inside the keyboard too (no text of it is listed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<crate::RiskCategory>,
    /// Review pass 29 (M3): a raw ancestor at any depth has the role `Cell`, drawn or not
    /// (its frame may be zero, off screen, negative or not a number): the node is on that
    /// list row (`jarvis_safety`'s row-swipe rule).
    #[serde(default)]
    pub in_cell: bool,
    /// Mac run 161 (iOS 26.5): for a `Cell`, `Table` or `CollectionView`, its whole frame
    /// when the part on screen ([`RawNode::frame`]) is less: a row whose swipe actions are
    /// showing is shifted sideways out of its list (`{-87.3, 226.3} 400 x 52` in a 440-pt
    /// list), which the clipped frame hides (`jarvis_safety`'s revealed-row rule). `None`
    /// for other roles, and when the whole frame is on screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<Rect>,
}

/// A text input of the raw tree a compact screen was built from, listed or not (eighth
/// review): what a submit sends includes the form's fields that scrolled out of view
/// (`jarvis_safety`'s summaries). `jarvis-observe` lists every text input whose text is
/// hashed by the digest (not excluded, not inside the keyboard or the input assistant),
/// shown or not, so nothing here can change under an approval unnoticed. Kept out of the
/// FFI, beside the screen.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RawInput {
    /// The node, in the digest's node order (`jarvis_observe::CompactView`).
    pub node: u32,
    /// Its role (a text input).
    pub role: Role,
    /// Its label (whitespace collapsed; `None` when blank).
    pub label: Option<String>,
    /// Its identifier.
    pub identifier: Option<String>,
    /// Its placeholder.
    pub placeholder: Option<String>,
    /// Its value (whitespace collapsed); never a secure field's, nor one equal to the
    /// placeholder.
    pub value: Option<String>,
    /// It is a secure field.
    pub secure: bool,
    /// Some part of it is drawn on screen (no pruned ancestor, frame on screen).
    pub on_screen: bool,
    /// The fingerprint compaction gives it (the one a listed element of it has, the same
    /// whether or not it is listed now), when compaction reached it (ninth review: what
    /// Jarvis typed into a field is still known once the field scrolls away).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<u64>,
    /// For a secure field that holds something: [`crate::UiNode::filled`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled: Option<u32>,
    /// Its frame as the tree gives it (not clipped): how a field is told apart from the others
    /// of its form when neither identifier nor label does.
    #[serde(default)]
    pub frame: Rect,
    /// It is the address bar of the browser in front, outside every page: no control of a page
    /// sends what it holds. Never set on a tree a page can write (runner text).
    #[serde(default)]
    pub address_bar: bool,
}

impl std::fmt::Debug for RawInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawInput")
            .field("node", &self.node)
            .field("role", &self.role)
            .field(
                "value_chars",
                &self.value.as_ref().map(|v| v.chars().count()),
            )
            .field("secure", &self.secure)
            .field("filled", &self.filled.is_some())
            .field("on_screen", &self.on_screen)
            .field("address_bar", &self.address_bar)
            .finish()
    }
}

impl CompactScreen {
    /// The element with this index, if present. A compacted screen numbers its elements 1, 2, 3
    /// in order, so the element stands where its number says; any other screen is searched.
    pub fn get(&self, index: u32) -> Option<&Element> {
        let at = usize::try_from(index).ok().and_then(|i| i.checked_sub(1));
        at.and_then(|i| self.elements.get(i))
            .filter(|e| e.index == index)
            .or_else(|| self.elements.iter().find(|e| e.index == index))
    }

    /// Whether `e` is at `p` by its own frame: also where its scroll view does not show it
    /// ([`ScreenCues::cut`]). What a touch at `p` may do is judged by every such element,
    /// because an app can draw what a scroll view holds beyond its edges.
    pub fn reaches(&self, e: &Element, p: Point) -> bool {
        let whole = || {
            let cut = &self.cues.cut;
            let c = cut.get(cut.binary_search_by_key(&e.index, |c| c.index).ok()?)?;
            let (from, to) = (f64::from(c.from), f64::from(c.to));
            Some(Rect::new(e.frame.x, from, e.frame.width, to - from))
        };
        e.frame.contains(p) || whole().is_some_and(|f| f.contains(p))
    }

    /// The first element with this fingerprint, if present.
    pub fn find_by_fingerprint(&self, fingerprint: u64) -> Option<&Element> {
        self.elements.iter().find(|e| e.fingerprint == fingerprint)
    }
}
